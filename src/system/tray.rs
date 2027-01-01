//! Notification-area icons, live.
//!
//! Apps hand their tray icon to the window of class `Shell_TrayWnd` in a WM_COPYDATA message; Windows offers no way to
//! read it back later. So this thread owns an invisible window of that class above Explorer's, passes every message on
//! to Explorer and returns its answer, and notes the icons on the way. Explorer's own tray therefore stays exact and
//! takes over the moment this process ends. (Technique from Lucent, MIT.)

use std::ffi::c_void;
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// Posted to the bar when an icon it may show changed.
pub const WM_TRAY: u32 = WM_APP + 2;
const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const NIM_SETVERSION: u32 = 4;
const NIN_SELECT: u32 = WM_USER;

/// Premultiplied BGRA.
#[derive(Clone, PartialEq)]
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

#[derive(Clone, Default)]
pub struct Icon {
    hwnd: isize,
    uid: u32,
    guid: Option<[u8; 16]>,
    callback: u32,
    version: u32,
    exe: String,
    hidden: bool,
    pub tip: String,
    pub image: Option<Arc<Image>>,
    /// The user asked Windows to keep this one on the taskbar rather than behind the chevron.
    pub promoted: bool,
}

static ICONS: Mutex<Vec<Icon>> = Mutex::new(Vec::new());

/// One Shell_NotifyIcon call; `None` = field not touched.
#[derive(Debug, Default, PartialEq)]
struct Notify {
    message: u32,
    hwnd: u32,
    uid: u32,
    guid: Option<[u8; 16]>,
    callback: Option<u32>,
    icon: Option<u32>,
    tip: Option<String>,
    hidden: Option<bool>,
    version: u32,
}

/// Magic, NIM_* code, then NOTIFYICONDATAW with 32-bit handles. Any process can send one: every read is bounds-checked.
fn parse(b: &[u8]) -> Option<Notify> {
    let at = |o: usize| Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?));
    if at(0)? != 0x3475_3423 {
        return None;
    }
    let flags = at(20)?;
    let has = |f: u32| flags & f != 0;
    let text = |r: std::ops::Range<usize>| {
        let u: Vec<u16> = b.get(r)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
        Some(String::from_utf16_lossy(&u))
    };
    Some(Notify {
        message: at(4)?,
        hwnd: at(12)?,
        uid: at(16)?,
        callback: if has(0x01) { at(24) } else { None },
        icon: if has(0x02) { at(28) } else { None },
        tip: if has(0x04) { text(32..288) } else { None },
        hidden: if has(0x08) && at(292)? & 1 != 0 { Some(at(288)? & 1 != 0) } else { None },
        version: at(808).unwrap_or(0),
        guid: if has(0x20) { b.get(944..960).and_then(|g| g.try_into().ok()) } else { None },
    })
}

impl Icon {
    /// Nothing the bar would show or use differs.
    fn same(&self, o: &Icon) -> bool {
        (self.hwnd, self.callback, self.version, self.hidden, &self.tip) == (o.hwnd, o.callback, o.version, o.hidden, &o.tip) && self.image.as_ref().map(Arc::as_ptr) == o.image.as_ref().map(Arc::as_ptr)
    }

    fn is(&self, n: &Notify) -> bool {
        if n.guid.is_some() { self.guid == n.guid } else { self.hwnd == n.hwnd as isize && self.uid == n.uid }
    }

    /// Do what a click on the Windows tray does. `up` is the WM_*BUTTONUP message.
    pub fn click(&self, up: u32, double: bool) {
        let target = HWND(self.hwnd as _);
        let mut p = POINT::default();
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(target, Some(&mut pid));
            // The click was ours; without this the app's menu could not take the focus, and would never close.
            let _ = AllowSetForegroundWindow(pid);
            let _ = GetCursorPos(&mut p);
            for (w, l) in callbacks(self.version, self.uid, up, double, p) {
                let _ = PostMessageW(Some(target), self.callback, WPARAM(w), LPARAM(l));
            }
        }
    }
}

/// (wParam, lParam) of the callbacks Explorer sends for a click, by NOTIFYICON_VERSION.
fn callbacks(version: u32, uid: u32, up: u32, double: bool, p: POINT) -> Vec<(usize, isize)> {
    // For each button the messages are numbered down, up, double click.
    let mut all = vec![if double { up + 1 } else { up - 1 }, up];
    match up {
        WM_LBUTTONUP if version >= 3 && !double => all.push(NIN_SELECT),
        WM_RBUTTONUP if version >= 3 => all.push(WM_CONTEXTMENU),
        _ => {}
    }
    let word = |hi: u32, lo: u32| (hi << 16 | lo & 0xFFFF) as usize;
    all.into_iter().map(|m| if version >= 4 { (word(p.y as u32, p.x as u32), word(uid, m) as isize) } else { (uid as usize, m as isize) }).collect()
}

/// Icons to draw, in the order they arrived.
fn icons() -> Vec<Icon> {
    ICONS.lock().unwrap().iter().filter(|i| !i.hidden && i.callback != 0 && i.image.is_some()).cloned().collect()
}

/// Vietnamese input methods: their icon tells the language that is being typed.
const TYPING: [&str; 4] = ["unikey", "evkey", "openkey", "gotiengviet"];

/// The one of `icons` that stays on the bar while the others are in a panel of their own: of those the user keeps on the taskbar
/// the input method, or else the first. Only one, since some never hold still, and each change draws the bar.
fn kept(icons: &[Icon]) -> Option<usize> {
    let typing = |i: &Icon| i.exe.rsplit('\\').next().is_some_and(|name| TYPING.iter().any(|t| name.starts_with(t)));
    icons.iter().position(|i| i.promoted && typing(i)).or_else(|| icons.iter().position(|i| i.promoted))
}

/// The icon that stays on the bar, and the others.
pub fn split() -> (Option<Icon>, Vec<Icon>) {
    let mut all = icons();
    (kept(&all).map(|k| all.remove(k)), all)
}

/// Read again which icons the user keeps visible (Settings > Taskbar > Other system tray icons).
pub fn reload_promoted() {
    let kept = promoted_exes();
    for i in ICONS.lock().unwrap().iter_mut() {
        i.promoted = is_promoted(&i.exe, &kept);
    }
}

fn is_promoted(exe: &str, kept: &[String]) -> bool {
    kept.iter().any(|k| {
        // Paths may start with a known folder's GUID instead of the folder.
        let tail = if k.starts_with('{') { k.split_once('}').map_or("", |t| t.1) } else { k };
        !tail.is_empty() && exe.ends_with(tail)
    })
}

fn promoted_exes() -> Vec<String> {
    let mut out = vec![];
    unsafe {
        let mut root = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!(r"Control Panel\NotifyIconSettings"), None, KEY_READ, &mut root).is_err() {
            return out;
        }
        for i in 0.. {
            let mut name = [0u16; 128];
            let mut n = name.len() as u32;
            if RegEnumKeyExW(root, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                break;
            }
            let sub = PCWSTR(name.as_ptr());
            let (mut on, mut size) = (0u32, 4u32);
            let _ = RegGetValueW(root, sub, w!("IsPromoted"), RRF_RT_REG_DWORD, None, Some(&mut on as *mut _ as _), Some(&mut size));
            let mut path = [0u16; 1024];
            let mut size = size_of_val(&path) as u32;
            if on != 0 && RegGetValueW(root, sub, w!("ExecutablePath"), RRF_RT_REG_SZ, None, Some(path.as_mut_ptr() as _), Some(&mut size)).is_ok() {
                out.push(String::from_utf16_lossy(&path[..(size as usize / 2).saturating_sub(1)]).to_lowercase());
            }
        }
        let _ = RegCloseKey(root);
    }
    out
}

/// Explorer's own taskbar, never our stand-in.
pub fn explorer_tray() -> HWND {
    let pid = |h| {
        let mut p = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut p)) };
        p
    };
    unsafe {
        let shell = pid(GetShellWindow());
        let mut after = None;
        while let Ok(h) = FindWindowExW(None, after, w!("Shell_TrayWnd"), None) {
            if shell != 0 && pid(h) == shell {
                return h;
            }
            after = Some(h);
        }
    }
    HWND::default()
}

/// Give a message to Explorer and return its answer, without ever hanging on it.
fn forward(m: u32, w: WPARAM, l: LPARAM) -> isize {
    let mut answer = 0;
    unsafe { SendMessageTimeoutW(explorer_tray(), m, w, l, SMTO_ABORTIFHUNG, 3000, Some(&mut answer)) };
    answer as isize
}

fn on_copy_data(w: WPARAM, l: LPARAM) -> isize {
    let mut answer = forward(WM_COPYDATA, w, l);
    let Some(data) = (unsafe { (l.0 as *const COPYDATASTRUCT).as_ref() }) else { return answer };
    // 1 = Shell_NotifyIcon; the others (app bars, icon position) concern only Explorer.
    if data.dwData != 1 || data.lpData.is_null() {
        return answer;
    }
    let blob = unsafe { std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize) };
    let Some(n) = parse(blob) else { return answer };
    if n.message == NIM_ADD && answer == 0 {
        // Added again because we asked: Explorer still has it, so update it there, or the app would see a failure.
        let mut again = blob.to_vec();
        again[4..8].copy_from_slice(&NIM_MODIFY.to_le_bytes());
        let copy = COPYDATASTRUCT { dwData: 1, cbData: again.len() as u32, lpData: again.as_mut_ptr() as _ };
        answer = forward(WM_COPYDATA, w, LPARAM(&copy as *const _ as isize));
    }
    record(n);
    answer
}

fn record(n: Notify) {
    let mut icons = ICONS.lock().unwrap();
    let known = icons.iter().position(|i| i.is(&n));
    let before = known.map(|k| icons[k].clone());
    let mut now = None;
    match (n.message, known) {
        (NIM_DELETE, Some(k)) => drop(icons.remove(k)),
        (NIM_ADD | NIM_MODIFY | NIM_SETVERSION, _) => {
            let k = known.unwrap_or_else(|| {
                let exe = super::apps::exe_of(HWND(n.hwnd as usize as _)).to_lowercase();
                let promoted = is_promoted(&exe, &promoted_exes());
                icons.push(Icon { uid: n.uid, guid: n.guid, exe, promoted, ..Default::default() });
                icons.len() - 1
            });
            let i = &mut icons[k];
            if n.hwnd != 0 {
                i.hwnd = n.hwnd as isize;
            }
            i.callback = n.callback.unwrap_or(i.callback);
            i.hidden = n.hidden.unwrap_or(i.hidden);
            if n.message == NIM_SETVERSION {
                i.version = n.version;
            }
            if let Some(t) = n.tip {
                i.tip = t.split_whitespace().collect::<Vec<_>>().join(" ");
            }
            // The sender is still waiting for our answer, so its icon handle is valid here.
            if let Some(new) = n.icon.and_then(|h| WIC.with(|w| pixels(w.as_ref()?, HICON(h as usize as _)).ok()))
                && i.image.as_deref() != Some(&new)
            {
                i.image = Some(Arc::new(new));
            }
            now = Some(i.clone());
        }
        _ => return,
    }
    drop(icons);
    // Many apps repeat themselves every few seconds.
    if !matches!((&before, &now), (Some(a), Some(b)) if a.same(b)) {
        changed();
    }
}

thread_local! {
    static WIC: Option<IWICImagingFactory> = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.ok();
}

fn pixels(wic: &IWICImagingFactory, icon: HICON) -> Result<Image> {
    unsafe {
        let src = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &wic.CreateBitmapFromHICON(icon)?)?;
        let (mut w, mut h) = (0, 0);
        src.GetSize(&mut w, &mut h)?;
        let mut px = vec![0; (w * h * 4) as usize];
        src.CopyPixels(std::ptr::null(), w * 4, &mut px)?;
        Ok(Image { w, h, px })
    }
}

fn changed() {
    let _ = unsafe { PostMessageW(Some(HWND(*BAR.lock().unwrap() as _)), WM_TRAY, WPARAM(0), LPARAM(0)) };
}

static BAR: Mutex<isize> = Mutex::new(0);

extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_COPYDATA => LRESULT(on_copy_data(w, l)),
        WM_CLOSE => LRESULT(0),
        // Commands programs send to "the taskbar", such as Show desktop.
        WM_COMMAND | WM_SYSCOMMAND | WM_USER..0xC000 => unsafe {
            if InSendMessage().as_bool() {
                return LRESULT(forward(m, w, l));
            }
            let _ = PostMessageW(Some(explorer_tray()), m, w, l);
            LRESULT(0)
        },
        _ => unsafe { DefWindowProcW(h, m, w, l) },
    }
}

/// Ask running apps for their icon again, the way Explorer does when it restarts.
fn ask(real: HWND) {
    unsafe extern "system" fn each(h: HWND, skip: LPARAM) -> BOOL {
        unsafe {
            let (msg, skip) = *(skip.0 as *const (u32, [u32; 2]));
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if !skip.contains(&pid) {
                let _ = SendNotifyMessageW(h, msg, WPARAM(0), LPARAM(0));
            }
        }
        true.into()
    }
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(real, Some(&mut pid));
        let ctx = (RegisterWindowMessageW(w!("TaskbarCreated")), [std::process::id(), pid]);
        let _ = EnumWindows(Some(each), LPARAM(&ctx as *const _ as isize));
    }
}

/// Once a second: stay in front of Explorer's taskbar, follow its restarts, drop icons of apps that died.
fn tick(host: &mut Option<HWND>, inst: HINSTANCE) {
    unsafe {
        let real = explorer_tray();
        if real.is_invalid() {
            // A starting Explorer must not meet a taskbar that is not its own.
            if let Some(h) = host.take() {
                let _ = DestroyWindow(h);
                ICONS.lock().unwrap().clear();
                changed();
            }
            return;
        }
        let new = host.is_none();
        if new {
            *host = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, w!("Shell_TrayWnd"), None, WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None).ok();
        }
        let Some(h) = *host else { return };
        if new || FindWindowW(w!("Shell_TrayWnd"), None).ok() != Some(h) {
            // At the real one's place: apps line their pop-ups up with "the taskbar".
            let mut r = RECT::default();
            let _ = GetWindowRect(real, &mut r);
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE);
        }
        if new {
            // Store apps run at a lower integrity level; Explorer's window hears them too.
            let _ = ChangeWindowMessageFilterEx(h, WM_COPYDATA, MSGFLT_ALLOW, None);
            ask(real);
        }
        let mut icons = ICONS.lock().unwrap();
        let before = icons.len();
        icons.retain(|i| IsWindow(Some(HWND(i.hwnd as *mut c_void))).as_bool());
        let gone = icons.len() != before;
        drop(icons);
        if gone {
            changed();
        }
    }
}

/// Its own thread: apps wait for the answer, so nothing else may keep it busy.
pub fn start(bar: HWND) {
    *BAR.lock().unwrap() = bar.0 as isize;
    std::thread::spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(inst) = GetModuleHandleW(None).map(HINSTANCE::from) else { return };
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst, lpszClassName: w!("Shell_TrayWnd"), ..Default::default() });
        let mut host = None;
        tick(&mut host, inst);
        SetTimer(None, 0, 1000, None);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            if m.message == WM_TIMER && m.hwnd.is_invalid() {
                tick(&mut host, inst);
            }
            DispatchMessageW(&m);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blob(flags: u32) -> Vec<u8> {
        let mut b = vec![0u8; 968];
        for (o, v) in [(0, 0x3475_3423), (4, NIM_MODIFY), (12, 0x1234), (16, 7), (20, flags), (24, 0x8001), (28, 0x99), (288, 1), (292, 1), (808, 4)] {
            b[o..o + 4].copy_from_slice(&u32::to_le_bytes(v));
        }
        b[32..36].copy_from_slice(&[b'V', 0, b'N', 0]);
        b[944] = 5;
        b
    }

    #[test]
    fn parses_only_flagged_fields() {
        let n = parse(&blob(0x2F)).unwrap();
        assert_eq!((n.hwnd, n.uid, n.callback, n.icon, n.tip.as_deref(), n.hidden, n.version), (0x1234, 7, Some(0x8001), Some(0x99), Some("VN"), Some(true), 4));
        assert_eq!(n.guid.unwrap()[0], 5);
        let n = parse(&blob(0)).unwrap();
        assert_eq!((n.callback, n.icon, n.tip, n.hidden, n.guid), (None, None, None, None, None));
    }

    #[test]
    fn hostile_messages_do_not_panic() {
        let b = blob(0x2F);
        for n in 0..b.len() {
            let _ = parse(&b[..n]);
        }
        assert_eq!(parse(&[0; 968]), None);
    }

    #[test]
    fn click_messages_follow_the_version() {
        let p = POINT { x: 10, y: 20 };
        assert_eq!(callbacks(0, 7, WM_RBUTTONUP, false, p), [(7, WM_RBUTTONDOWN as isize), (7, WM_RBUTTONUP as isize)]);
        let v4 = callbacks(4, 7, WM_RBUTTONUP, false, p);
        assert_eq!(v4[2], (20 << 16 | 10, (7 << 16 | WM_CONTEXTMENU) as isize));
        assert_eq!(callbacks(3, 7, WM_LBUTTONUP, true, p), [(7, WM_LBUTTONDBLCLK as isize), (7, WM_LBUTTONUP as isize)]);
    }

    #[test]
    fn one_icon_is_kept() {
        let icon = |exe: &str, promoted| Icon { exe: exe.into(), promoted, ..Default::default() };
        let (cal, other, key) = (icon(r"c:\unikey\displaycal.exe", true), icon(r"c:\a\b.exe", false), icon(r"c:\x\unikeynt.exe", true));
        assert_eq!(kept(&[other.clone(), cal.clone(), key]), Some(2));
        assert_eq!(kept(&[other.clone(), cal, icon(r"c:\x\unikeynt.exe", false)]), Some(1), "hidden by the user");
        assert_eq!(kept(&[other]), None);
    }

    #[test]
    fn promoted_matches_known_folders() {
        let kept = vec![r"{6d809377-6af0-444b-8957-a3773f02200e}\unikey\unikeynt.exe".to_string()];
        assert!(is_promoted(r"c:\program files\unikey\unikeynt.exe", &kept));
        assert!(!is_promoted(r"c:\other\unikeynt.exe", &kept));
        assert!(!is_promoted("", &kept));
    }
}
