//! Notifications of other apps, to be shown in our own style.
//!
//! The original stays in charge: it is only made invisible, read through UI Automation (what screen readers use), and
//! pressed when ours is pressed, so a click still opens the right chat. When it goes, ours goes. Two kinds exist:
//! Windows' own notifications, and little windows some apps draw themselves (`SELF_DRAWN`). Whatever cannot be read
//! is made visible again at once: a notification in the wrong style is better than none.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use super::apps::{class, exe_of, installed};

/// Posted to the bar when `current` changed.
pub const WM_TOASTS: u32 = WM_APP + 6;

const WINDOWS_CLASS: &str = "Windows.UI.Core.CoreWindow";
const WINDOWS_EXE: &str = r"\shellexperiencehost.exe";
const BROWSER_CLASS: &str = "Chrome_WidgetWin_1";
/// Apps with a notification window of their own: end of the exe path, name.
const SELF_DRAWN: [(&str, &str); 1] = [(r"\zalo.exe", "Zalo")];

#[derive(Clone)]
pub struct Toast {
    pub app: String,
    pub title: String,
    pub body: String,
    pub verbs: Vec<String>,
    /// The app's Start menu entry, if it has one: for its icon.
    pub launch: Option<String>,
    index: usize,
    press: Sender<(usize, Press)>,
}

#[derive(Clone, Copy)]
pub enum Press {
    Open,
    Verb(usize),
    Dismiss,
}

impl Toast {
    pub fn press(&self, p: Press) {
        // The app may come to the front: the right to do so is ours now, from the click.
        let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        let _ = self.press.send((self.index, p));
    }

    fn same(&self, o: &Toast) -> bool {
        (&self.app, &self.title, &self.body, &self.verbs) == (&o.app, &o.title, &o.body, &o.verbs)
    }
}

static BAR: AtomicIsize = AtomicIsize::new(0);
static ENABLED: AtomicBool = AtomicBool::new(false);
static WATCHED: LazyLock<Mutex<HashSet<isize>>> = LazyLock::new(Default::default);
static SHOWN: Mutex<Vec<(isize, Vec<Toast>)>> = Mutex::new(Vec::new());

/// Newest last.
pub fn current() -> Vec<Toast> {
    SHOWN.lock().unwrap().iter().flat_map(|s| s.1.clone()).collect()
}

fn publish(h: HWND, toasts: Vec<Toast>) {
    let mut all = SHOWN.lock().unwrap();
    let old = all.iter().position(|s| s.0 == h.0 as isize);
    let before = old.map(|i| all.remove(i).1).unwrap_or_default();
    let changed = before.len() != toasts.len() || !before.iter().zip(&toasts).all(|(a, b)| a.same(b));
    if !toasts.is_empty() {
        all.push((h.0 as isize, toasts));
    }
    if changed {
        let _ = unsafe { PostMessageW(Some(HWND(BAR.load(SeqCst) as _)), WM_TOASTS, WPARAM(0), LPARAM(0)) };
    }
}

/// Watch for notifications. Needs a message loop on this thread.
pub fn start(bar: HWND) {
    BAR.store(bar.0 as isize, SeqCst);
    ENABLED.store(true, SeqCst);
    // Apps show their window; Windows' own always is, and only gets uncloaked.
    for e in [EVENT_OBJECT_SHOW, EVENT_OBJECT_UNCLOAKED] {
        unsafe { SetWinEventHook(e, e, None, Some(on_show), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) };
    }
}

/// Off while the bar is hidden: the originals then show as usual.
pub fn enable(on: bool) {
    if ENABLED.swap(on, SeqCst) && !on {
        reveal_all();
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Windows,
    SelfDrawn(&'static str),
}

/// Is `h` a window that notifications appear in?
fn kind_of(h: HWND) -> Option<Kind> {
    let c = class(h);
    if c != WINDOWS_CLASS && c != BROWSER_CLASS {
        return None;
    }
    let exe = exe_of(h).to_lowercase();
    if c == WINDOWS_CLASS {
        return exe.ends_with(WINDOWS_EXE).then_some(Kind::Windows);
    }
    // The app's main window is neither small nor always on top.
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut r);
        let s = windows::Win32::UI::HiDpi::GetDpiForWindow(h).max(96) as i32;
        let (w, h2) = ((r.right - r.left) * 96 / s, (r.bottom - r.top) * 96 / s);
        if GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0 || !(200..=460).contains(&w) || !(50..=240).contains(&h2) {
            return None;
        }
    }
    SELF_DRAWN.iter().find(|s| exe.ends_with(s.0)).map(|s| Kind::SelfDrawn(s.1))
}

extern "system" fn on_show(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object != 0 || !ENABLED.load(SeqCst) {
        return;
    }
    let Some(kind) = kind_of(h) else { return };
    if WATCHED.lock().unwrap().insert(h.0 as isize) {
        let raw = h.0 as isize;
        std::thread::spawn(move || {
            let h = HWND(raw as _);
            if watch(h, kind).is_err() {
                reveal(h);
            }
            publish(h, vec![]);
            WATCHED.lock().unwrap().remove(&raw);
        });
    }
}

/// On screen, as far as its app is concerned.
fn up(h: HWND) -> bool {
    let mut cloaked = 0u32;
    unsafe {
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
        IsWindowVisible(h).as_bool() && cloaked == 0
    }
}

/// Invisible, and clicks go through.
const HIDDEN: u32 = WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0;

fn conceal(h: HWND) {
    unsafe {
        SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE) | HIDDEN as isize);
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA);
    }
}

fn reveal(h: HWND) {
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let mut alpha = 255;
        if ex as u32 & HIDDEN == HIDDEN && GetLayeredWindowAttributes(h, None, Some(&mut alpha), None).is_ok() && alpha == 0 {
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
            SetWindowLongPtrW(h, GWL_EXSTYLE, ex & !(HIDDEN as isize));
        }
    }
}

/// Undo every `conceal`, also those of a bar that ended without doing so.
pub fn reveal_all() {
    for class in [WINDOWS_CLASS, BROWSER_CLASS] {
        let (class, mut after) = (HSTRING::from(class), None);
        // Windows' notification window is not among those EnumWindows lists.
        while let Ok(h) = unsafe { FindWindowExW(None, after, &class, None) } {
            reveal(h);
            after = Some(h);
        }
    }
}

/// What was read, and the elements to press.
struct Read {
    toast: Toast,
    open: IUIAutomationElement,
    verbs: Vec<IUIAutomationElement>,
    dismiss: Option<IUIAutomationElement>,
}

/// Follow one window until it hides. An error means: show the original.
fn watch(h: HWND, kind: Kind) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        // Other things appear in windows like Windows' one; only a known one is hidden before it was looked into.
        let known = matches!(kind, Kind::SelfDrawn(_)) || matches!(super::apps::title(h).as_str(), "New notification" | "Thông báo mới");
        if known {
            conceal(h);
        }
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let cache = uia.CreateCacheRequest()?;
        for p in [UIA_NamePropertyId, UIA_AutomationIdPropertyId, UIA_ClassNamePropertyId, UIA_ControlTypePropertyId] {
            cache.AddProperty(p)?;
        }
        cache.SetTreeFilter(&uia.RawViewCondition()?)?;
        let all = uia.CreateTrueCondition()?;
        let (send, receive) = channel();
        let started = Instant::now();
        let mut seen = false;
        let mut have: Vec<Read> = vec![];
        while up(h) && ENABLED.load(SeqCst) {
            // Its parts can vanish while they are read: then the next round gets it right.
            let below = |e: &IUIAutomationElement| -> Result<Vec<IUIAutomationElement>> {
                let list = e.FindAllBuildCache(TreeScope_Subtree, &all, &cache)?;
                Ok((0..list.Length()?).filter_map(|i| list.GetElement(i).ok()).collect())
            };
            if let Ok(items) = uia.ElementFromHandle(h).and_then(|e| below(&e)) {
                have = match kind {
                    Kind::Windows => read_windows(&items, &send),
                    Kind::SelfDrawn(name) => {
                        // Only the page itself, not the frame around it.
                        let page = items.iter().find(|e| e.CachedAutomationId().is_ok_and(|id| id == "RootWebArea"));
                        read_self_drawn(&page.and_then(|p| below(p).ok()).unwrap_or_default(), name, &send)
                    }
                };
            }
            if !have.is_empty() {
                if !seen {
                    seen = true;
                    conceal(h);
                }
                publish(h, have.iter().map(|r| r.toast.clone()).collect());
            } else if !seen && started.elapsed() > Duration::from_millis(1200) {
                return Err(E_FAIL.into());
            }
            if act(h, &have, &receive, if seen { 300 } else { 60 }) {
                publish(h, vec![]);
                // Until the original is gone too, or it would come right back.
                let since = Instant::now();
                while up(h) && since.elapsed() < Duration::from_secs(if matches!(kind, Kind::Windows) { 1 } else { 10 }) {
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
        Ok(())
    }
}

/// Wait a moment for a press and pass it on. Returns whether there was one.
fn act(h: HWND, have: &[Read], receive: &Receiver<(usize, Press)>, ms: u64) -> bool {
    let (i, press) = match receive.recv_timeout(Duration::from_millis(ms)) {
        Ok(p) => p,
        Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return false,
    };
    let Some(r) = have.get(i) else { return false };
    let element = match press {
        Press::Open => Some(&r.open),
        Press::Verb(n) => r.verbs.get(n),
        Press::Dismiss => r.dismiss.as_ref(),
    };
    let Some(element) = element else { return true };
    unsafe {
        let pressed = element.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).and_then(|p| p.Invoke());
        if pressed.is_err()
            && let Ok(b) = element.CurrentBoundingRectangle()
        {
            // Web pages listen for the mouse.
            let mut p = POINT { x: (b.left + b.right) / 2, y: (b.top + b.bottom) / 2 };
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut p);
            let at = LPARAM((p.x as u16 as isize) | ((p.y as u16 as isize) << 16));
            for (msg, w) in [(WM_MOUSEMOVE, 0), (WM_LBUTTONDOWN, 1), (WM_LBUTTONUP, 0)] {
                let _ = PostMessageW(Some(h), msg, WPARAM(w), at);
            }
        }
    }
    true
}

/// Elements in reading order; each notification is a "...ToastView" followed by its parts, which carry fixed ids.
fn read_windows(items: &[IUIAutomationElement], send: &Sender<(usize, Press)>) -> Vec<Read> {
    let mut out: Vec<Read> = vec![];
    let mut inputs = HashSet::new();
    for e in items {
        let (id, name) = unsafe { (e.CachedAutomationId().unwrap_or_default().to_string(), e.CachedName().unwrap_or_default().to_string()) };
        if id.ends_with("ToastView") {
            let toast = Toast { app: String::new(), title: String::new(), body: String::new(), verbs: vec![], launch: None, index: out.len(), press: send.clone() };
            out.push(Read { toast, open: e.clone(), verbs: vec![], dismiss: None });
            continue;
        }
        let n = out.len();
        let Some(r) = out.last_mut() else { continue };
        match id.as_str() {
            "SenderName" => r.toast.app = name,
            "Title" => r.toast.title = name,
            "MessageText" => r.toast.body = join(&r.toast.body, &name),
            "DismissButton" => r.dismiss = Some(e.clone()),
            "VerbButton" if !name.is_empty() => {
                r.toast.verbs.push(name);
                r.verbs.push(e.clone());
            }
            _ if unsafe { e.CachedControlType() }.is_ok_and(|t| t == UIA_EditControlTypeId || t == UIA_ComboBoxControlTypeId) => drop(inputs.insert(n)),
            _ => {}
        }
    }
    for r in &mut out {
        // shortcut: no text boxes here yet, so buttons that send their text are left out; a click still opens the app.
        if inputs.contains(&(r.toast.index + 1)) {
            r.toast.verbs.clear();
        }
        r.toast.launch = installed(&r.toast.app);
    }
    out.retain(|r| !r.toast.title.is_empty() || !r.toast.body.is_empty());
    out
}

/// A web page: its first text is who, the others are what.
fn read_self_drawn(items: &[IUIAutomationElement], app: &str, send: &Sender<(usize, Press)>) -> Vec<Read> {
    let texts: Vec<(String, &IUIAutomationElement)> = items
        .iter()
        .filter(|e| unsafe { e.CachedControlType() } == Ok(UIA_TextControlTypeId))
        .map(|e| (unsafe { e.CachedName() }.unwrap_or_default().to_string().trim().to_owned(), e))
        .filter(|t| !t.0.is_empty())
        .collect();
    // Its own name says nothing new.
    let texts = if texts.len() > 1 && texts[0].0.eq_ignore_ascii_case(app) { &texts[1..] } else { &texts[..] };
    let Some((title, open)) = texts.first() else { return vec![] };
    let body = texts[1..].iter().fold(String::new(), |b, t| join(&b, &t.0));
    let toast = Toast { app: app.into(), title: title.clone(), body, verbs: vec![], launch: installed(app), index: 0, press: send.clone() };
    vec![Read { toast, open: (*open).clone(), verbs: vec![], dismiss: None }]
}

fn join(a: &str, b: &str) -> String {
    if a.is_empty() || b.is_empty() { format!("{a}{b}") } else { format!("{a} {b}") }
}
