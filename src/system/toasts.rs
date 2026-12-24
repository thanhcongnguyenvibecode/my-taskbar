//! Notifications of other apps, to be shown in our own style.
//!
//! The original stays in charge: it is only made invisible, read through UI Automation (what screen readers use), and
//! pressed when ours is pressed, so a click still opens the right chat. When it goes, ours goes. Two kinds exist:
//! Windows' own notifications, and little windows some apps draw themselves (`SELF_DRAWN`). Whatever cannot be read
//! is made visible again at once: a notification in the wrong style is better than none.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use super::apps::{class, exe_of, installed};
use super::tray::Image;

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
    /// The large picture above the text, such as the screenshot just taken.
    pub picture: Option<Arc<Image>>,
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
        (&self.app, &self.title, &self.body, &self.verbs) == (&o.app, &o.title, &o.body, &o.verbs) && self.picture.as_ref().map(Arc::as_ptr) == o.picture.as_ref().map(Arc::as_ptr)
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
    /// Where its large picture is on the screen. Without a size: there is none, or not yet.
    hero: Option<RECT>,
}

/// How long a notification waits for its picture: text alone first would make it appear twice.
const PATIENCE: Duration = Duration::from_millis(800);
/// The same while it is not known whether there is one: its place gets a size a little after the text is there.
const UNSURE: Duration = Duration::from_millis(250);

/// The picture of one notification. It loads and slides in, so it counts once it looks the same twice in a row.
struct Preview {
    text: (String, String),
    since: Instant,
    last: Vec<u8>,
    shown: Option<Arc<Image>>,
}

/// Give everything in `have` its picture. Returns whether none is still to come.
fn look(h: HWND, have: &mut [Read], previews: &mut Vec<Preview>) -> bool {
    previews.truncate(have.len());
    let window = if have.iter().any(|r| r.hero.is_some_and(sized)) { picture_of(h) } else { None };
    let mut ready = true;
    for (i, r) in have.iter_mut().enumerate() {
        let text = (r.toast.title.clone(), r.toast.body.clone());
        if previews.get(i).is_none_or(|p| p.text != text) {
            previews.truncate(i);
            previews.push(Preview { text, since: Instant::now(), last: vec![], shown: None });
        }
        let p = &mut previews[i];
        let late = p.since.elapsed() > PATIENCE;
        ready &= r.hero.is_none_or(sized) || p.since.elapsed() > UNSURE;
        if let Some(new) = r.hero.filter(|at| sized(*at)).and_then(|at| crop(window.as_ref()?, &at)) {
            // Of one colour: most likely not loaded yet.
            let empty = new.px.chunks_exact(4).all(|c| c == &new.px[..4]);
            if new.px == p.last && (!empty || late) && p.shown.as_ref().is_none_or(|s| s.px != new.px) {
                p.shown = Some(Arc::new(new));
            } else {
                p.last = new.px;
            }
            ready &= late || p.shown.is_some();
        }
        r.toast.picture = p.shown.clone();
    }
    ready
}

fn sized(r: RECT) -> bool {
    r.right > r.left && r.bottom > r.top
}

/// What `h` shows, and where it is. Works while it is invisible: Windows goes on drawing it.
fn picture_of(h: HWND) -> Option<(Image, RECT)> {
    unsafe {
        let mut r = RECT::default();
        GetWindowRect(h, &mut r).ok()?;
        let (w, d) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || d <= 0 {
            return None;
        }
        let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -d, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let dc = CreateCompatibleDC(None);
        let old = SelectObject(dc, bitmap.into());
        const RENDER_FULL_CONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);
        let done = PrintWindow(h, dc, RENDER_FULL_CONTENT).as_bool();
        let _ = GdiFlush();
        let px = std::slice::from_raw_parts(bits as *const u8, (w * d * 4) as usize).to_vec();
        SelectObject(dc, old);
        let _ = DeleteDC(dc);
        let _ = DeleteObject(bitmap.into());
        done.then_some((Image { w: w as u32, h: d as u32, px }, r))
    }
}

/// The part `at` of the screen out of the picture of a window, opaque.
fn crop((from, place): &(Image, RECT), at: &RECT) -> Option<Image> {
    let (l, t) = ((at.left - place.left).max(0) as usize, (at.top - place.top).max(0) as usize);
    let (r, b) = ((at.right - place.left).clamp(0, from.w as i32) as usize, (at.bottom - place.top).clamp(0, from.h as i32) as usize);
    if r <= l || b <= t {
        return None;
    }
    let row = from.w as usize * 4;
    let mut px: Vec<u8> = (t..b).flat_map(|y| &from.px[y * row + l * 4..y * row + r * 4]).copied().collect();
    px.chunks_exact_mut(4).for_each(|c| c[3] = 255);
    Some(Image { w: (r - l) as u32, h: (b - t) as u32, px })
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
        for p in [UIA_NamePropertyId, UIA_AutomationIdPropertyId, UIA_ClassNamePropertyId, UIA_ControlTypePropertyId, UIA_BoundingRectanglePropertyId] {
            cache.AddProperty(p)?;
        }
        cache.SetTreeFilter(&uia.RawViewCondition()?)?;
        let all = uia.CreateTrueCondition()?;
        let (send, receive) = channel();
        let started = Instant::now();
        let mut seen = false;
        let mut have: Vec<Read> = vec![];
        let mut previews = vec![];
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
            let ready = look(h, &mut have, &mut previews);
            if !have.is_empty() {
                if !seen {
                    seen = true;
                    conceal(h);
                }
                if ready {
                    publish(h, have.iter().map(|r| r.toast.clone()).collect());
                }
            } else if !seen && started.elapsed() > Duration::from_millis(1200) {
                return Err(E_FAIL.into());
            }
            if act(h, &have, &receive, if seen && ready { 300 } else { 60 }) {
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
        // Some versions of Windows number the parts: "Title2".
        let id = id.trim_end_matches(|c: char| c.is_ascii_digit());
        if id.ends_with("ToastView") {
            let toast = Toast { app: String::new(), title: String::new(), body: String::new(), verbs: vec![], launch: None, picture: None, index: out.len(), press: send.clone() };
            out.push(Read { toast, open: e.clone(), verbs: vec![], dismiss: None, hero: None });
            continue;
        }
        let n = out.len();
        let Some(r) = out.last_mut() else { continue };
        match id {
            "SenderName" => r.toast.app = name,
            "Title" => r.toast.title = name,
            "MessageText" => r.toast.body = join(&r.toast.body, &name),
            _ if id.ends_with("HeroImage") => r.hero = unsafe { e.CachedBoundingRectangle() }.ok(),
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

/// A web page: its first text is who, the others are what. Zalo's close button comes last, and its cross is the letter
/// "b" of an icon font.
fn read_self_drawn(items: &[IUIAutomationElement], app: &str, send: &Sender<(usize, Press)>) -> Vec<Read> {
    let texts: Vec<(String, &IUIAutomationElement)> = items
        .iter()
        .take_while(|e| unsafe { e.CachedAutomationId() }.is_ok_and(|id| id != "closebtn"))
        .filter(|e| unsafe { e.CachedControlType() } == Ok(UIA_TextControlTypeId))
        .map(|e| (unsafe { e.CachedName() }.unwrap_or_default().to_string().trim().to_owned(), e))
        .filter(|t| !t.0.is_empty())
        .collect();
    // Its own name says nothing new.
    let texts = if texts.len() > 1 && texts[0].0.eq_ignore_ascii_case(app) { &texts[1..] } else { &texts[..] };
    let Some((title, open)) = texts.first() else { return vec![] };
    let body = texts[1..].iter().fold(String::new(), |b, t| join(&b, &t.0));
    let toast = Toast { app: app.into(), title: title.clone(), body, verbs: vec![], launch: installed(app), picture: None, index: 0, press: send.clone() };
    vec![Read { toast, open: (*open).clone(), verbs: vec![], dismiss: None, hero: None }]
}

fn join(a: &str, b: &str) -> String {
    if a.is_empty() || b.is_empty() { format!("{a}{b}") } else { format!("{a} {b}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crops_what_is_inside() {
        let px = (0..12u8).flat_map(|i| [i, i, i, 0]).collect();
        let all = (Image { w: 4, h: 3, px }, RECT { left: 10, top: 20, right: 14, bottom: 23 });
        let c = crop(&all, &RECT { left: 12, top: 21, right: 99, bottom: 99 }).unwrap();
        assert_eq!((c.w, c.h, c.px.chunks(4).map(|p| (p[0], p[3])).collect::<Vec<_>>()), (2, 2, vec![(6, 255), (7, 255), (10, 255), (11, 255)]));
        assert!(crop(&all, &RECT { left: 50, top: 0, right: 60, bottom: 9 }).is_none());
    }
}
