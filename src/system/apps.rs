//! Which apps the bar shows: pinned ones plus every window Windows itself would put on the taskbar.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap, ID2D1DeviceContext};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{DeleteObject, HMONITOR, HPALETTE, MONITOR_DEFAULTTONULL, MonitorFromWindow};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use super::icons::Icons;
use super::tray::Image;

/// Posted to the bar when `loaded` has something.
pub const WM_ICONS: u32 = WM_APP + 10;

/// What identifies an app: its AppUserModelID and/or its executable (both lowercase, empty = unknown).
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Ident {
    pub aumid: String,
    pub exe: String,
}

impl Ident {
    fn new(aumid: &str, exe: &str) -> Ident {
        Ident { aumid: aumid.to_lowercase(), exe: exe.to_lowercase() }
    }

    pub fn same(&self, o: &Ident) -> bool {
        if !self.aumid.is_empty() && self.aumid == o.aumid {
            return true;
        }
        // Installed web apps share the browser's exe, and every UWP window belongs to one host exe.
        let shared = |i: &Ident| i.aumid.contains("_crx_") || i.exe.ends_with("applicationframehost.exe");
        !self.exe.is_empty() && self.exe == o.exe && !shared(self) && !shared(o)
    }
}

#[derive(Clone)]
pub enum Icon {
    Unknown,
    /// Being read, at this size.
    Asked(i32),
    Known(Option<ID2D1Bitmap>),
}

pub struct App {
    pub id: Ident,
    pub name: String,
    /// What ShellExecute opens: a .lnk, an .exe or shell:AppsFolder\<aumid>.
    pub launch: String,
    pub pinned: bool,
    /// Front-most first.
    pub windows: Vec<HWND>,
    pub icon: Icon,
    pub bounce: Option<std::time::Instant>,
    /// How far it is still drawn from its place, px: it slides there after a change of order.
    pub shift: f32,
}

pub fn is_app_window(h: HWND) -> bool {
    unsafe {
        let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32);
        if !IsWindowVisible(h).as_bool() || ex.contains(WS_EX_TOOLWINDOW) {
            return false;
        }
        if !ex.contains(WS_EX_APPWINDOW) && (ex.contains(WS_EX_NOACTIVATE) || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid())) {
            return false;
        }
        !cloaked(h) && !matches!(class(h).as_str(), "Progman" | "WorkerW")
    }
}

/// If windows reach down to `bottom` along the whole width of `m` (one maximized window, or some side by side), the
/// rearmost one needed for that.
pub fn cover_bottom(m: &RECT, bottom: i32) -> Option<HWND> {
    struct Search {
        spans: Vec<(i32, i32)>,
        m: RECT,
        bottom: i32,
        last: Option<HWND>,
    }
    extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        unsafe {
            let s = &mut *(l.0 as *mut Search);
            let mut r = RECT::default();
            if is_app_window(h)
                && !IsIconic(h).as_bool()
                && DwmGetWindowAttribute(h, windows::Win32::Graphics::Dwm::DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32).is_ok()
                && (r.bottom - s.bottom).abs() <= if IsZoomed(h).as_bool() { 16 } else { 3 }
            {
                s.spans.push((r.left, r.right));
                if spans_cover(&mut s.spans, s.m.left, s.m.right) {
                    s.last = Some(h);
                }
            }
            s.last.is_none().into()
        }
    }
    let mut s = Search { spans: vec![], m: *m, bottom, last: None };
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut s as *mut _ as isize)) };
    s.last
}

/// Gaps of a few pixels do not count.
fn spans_cover(spans: &mut [(i32, i32)], left: i32, right: i32) -> bool {
    spans.sort();
    let reached = spans.iter().fold(left, |x, s| if s.0 <= x + 4 { x.max(s.1) } else { x });
    reached + 4 >= right
}

/// The front-most app window on the screen `mon`.
pub fn front_on(mon: HMONITOR) -> Option<HWND> {
    let on = |h: &HWND| is_app_window(*h) && unsafe { !IsIconic(*h).as_bool() && MonitorFromWindow(*h, MONITOR_DEFAULTTONULL) == mon };
    let first = unsafe { GetTopWindow(None) }.ok();
    std::iter::successors(first, |h| unsafe { GetWindow(*h, GW_HWNDNEXT) }.ok()).take(5000).find(on)
}

/// Does Windows+Down minimize `h`, on the screen `m`? A maximized window only gets smaller, and one snapped to a side or
/// the top another place.
pub fn drops(h: HWND, m: &RECT) -> bool {
    // In no header, as its documentation says.
    static ARRANGED: LazyLock<Option<unsafe extern "system" fn(HWND) -> BOOL>> =
        LazyLock::new(|| unsafe { GetProcAddress(GetModuleHandleW(w!("user32.dll")).ok()?, s!("IsWindowArranged")).map(|f| std::mem::transmute(f)) });
    let mut r = RECT::default();
    unsafe {
        let small = WINDOW_STYLE(GetWindowLongPtrW(h, GWL_STYLE) as u32).contains(WS_MINIMIZEBOX) && !IsZoomed(h).as_bool() && !IsIconic(h).as_bool();
        let snapped = ARRANGED.is_some_and(|f| f(h).as_bool());
        small && GetWindowRect(h, &mut r).is_ok() && (!snapped || r.top > (m.top + m.bottom) / 2 - 20)
    }
}

/// Width by height of `h`, also while it is minimized.
pub fn shape(h: HWND) -> f32 {
    let mut r = RECT::default();
    unsafe {
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        if IsIconic(h).as_bool() && GetWindowPlacement(h, &mut p).is_ok() {
            r = p.rcNormalPosition;
            if p.flags.contains(WPF_RESTORETOMAXIMIZED) {
                let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut _ as _), Default::default());
            }
        } else {
            let _ = GetWindowRect(h, &mut r);
        }
    }
    (r.right - r.left).max(1) as f32 / (r.bottom - r.top).max(1) as f32
}

/// Hidden by Windows although it counts as visible, such as on another desktop?
pub fn cloaked(h: HWND) -> bool {
    let mut cloaked = 0u32;
    let _ = unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4) };
    cloaked != 0
}

pub fn class(h: HWND) -> String {
    let mut b = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n as usize])
}

pub fn title(h: HWND) -> String {
    let mut b = [0u16; 256];
    let n = unsafe { GetWindowTextW(h, &mut b) };
    String::from_utf16_lossy(&b[..n as usize])
}

fn aumid_of(store: &IPropertyStore) -> String {
    unsafe { store.GetValue(&PKEY_AppUserModel_ID) }.map(|v| v.to_string()).unwrap_or_default()
}

/// What `ask` says about the process `pid`: it writes text and its length, and returns whether there is any.
fn of_process(pid: u32, ask: impl Fn(HANDLE, PWSTR, &mut u32) -> bool) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        let ok = ask(p, PWSTR(b.as_mut_ptr()), &mut n);
        let _ = CloseHandle(p);
        ok.then(|| String::from_utf16_lossy(&b[..n as usize]))
    }
}

fn pid_of(h: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}

pub fn exe_of_process(pid: u32) -> Option<String> {
    of_process(pid, |p, b, n| unsafe { QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, b, n) }.is_ok())
}

/// What Start calls the Store app of a process.
pub fn store_name(pid: u32) -> Option<String> {
    display_name(&apps_folder(&package_aumid(pid)?))
}

pub fn exe_of(h: HWND) -> String {
    exe_of_process(pid_of(h)).unwrap_or_default()
}

/// The id of a Store app whose window does not tell it, such as Photos: its exe has no icon of its own.
fn package_aumid(pid: u32) -> Option<String> {
    let id = of_process(pid, |p, b, n| unsafe { GetApplicationUserModelId(p, n, Some(b)) } == ERROR_SUCCESS)?;
    Some(id.trim_end_matches('\0').into())
}

pub fn shell_item<T: Interface>(path: &str) -> Result<T> {
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None) }
}

/// Goes before the id of an app.
pub const APPS_FOLDER: &str = "shell:AppsFolder\\";

fn apps_folder(aumid: &str) -> String {
    format!("{APPS_FOLDER}{aumid}")
}

fn pins_file() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("my-taskbar").join("pins.txt")
}

/// The app `launch` of the Start menu, whose program is `exe`, as a pin of the bar.
pub fn pin_of(name: &str, launch: &str, exe: &str) -> App {
    pin(name.into(), Ident::new(launch.strip_prefix(APPS_FOLDER).unwrap_or_default(), exe), launch.into())
}

fn pin(name: String, id: Ident, launch: String) -> App {
    App { id, name, launch, pinned: true, windows: vec![], icon: Icon::Unknown, bounce: None, shift: 0.0 }
}

/// One pin per line: name, aumid, exe, launch, separated by tabs.
fn parse_pins(text: &str) -> Vec<App> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() == 4 && !f[3].is_empty()).then(|| pin(f[0].into(), Ident::new(f[1], f[2]), f[3].into()))
        })
        .collect()
}

fn format_pins(apps: &[App]) -> String {
    apps.iter().filter(|a| a.pinned).map(|a| format!("{}\t{}\t{}\t{}\n", a.name.replace(['\t', '\n', '\r'], " "), a.id.aumid, a.id.exe, a.launch)).collect()
}

pub fn save_pins(apps: &[App]) -> std::io::Result<()> {
    let f = pins_file();
    std::fs::create_dir_all(f.parent().unwrap())?;
    std::fs::write(f, format_pins(apps))
}

/// Our own list once the user changed a pin, otherwise the shortcuts pinned to the Windows taskbar.
pub fn load_pins() -> Vec<App> {
    if let Ok(t) = std::fs::read_to_string(pins_file()) {
        return parse_pins(&t);
    }
    let dir = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
    let mut out: Vec<App> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| read_link(&e.path())).collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// A shortcut, and the file it names (or nothing).
fn load_link(path: &std::path::Path) -> Option<(IShellLinkW, String)> {
    if !path.extension()?.eq_ignore_ascii_case("lnk") {
        return None;
    }
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(path), STGM_READ).ok()?;
        let mut b = [0u16; 1024];
        let _ = link.GetPath(&mut b, std::ptr::null_mut(), 0);
        Some((link, String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)])))
    }
}

pub fn link_target(path: &std::path::Path) -> Option<String> {
    load_link(path).map(|l| l.1)
}

fn read_link(path: &std::path::Path) -> Option<App> {
    let (link, mut exe) = load_link(path)?;
    let aumid = link.cast::<IPropertyStore>().map(|s| aumid_of(&s)).unwrap_or_default();
    // File Explorer's own shortcut names no exe, and its windows carry no AUMID.
    if exe.is_empty() && aumid.eq_ignore_ascii_case("Microsoft.Windows.Explorer") {
        exe = format!(r"{}\explorer.exe", std::env::var("SystemRoot").unwrap_or_default());
    }
    Some(pin(path.file_stem()?.to_string_lossy().into(), Ident::new(&aumid, &exe), path.to_str()?.into()))
}

/// Window identities, looked up once per window.
#[derive(Default)]
pub struct Idents(HashMap<isize, Ident>);

impl Idents {
    fn get(&mut self, h: HWND) -> Ident {
        if let Some(i) = self.0.get(&(h.0 as isize)) {
            return i.clone();
        }
        let aumid = unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(h) }.map(|s| aumid_of(&s)).unwrap_or_default();
        let aumid = if aumid.is_empty() { package_aumid(pid_of(h)).unwrap_or_default() } else { aumid };
        let id = Ident::new(&aumid, &exe_of(h));
        // A UWP frame gets its AUMID a moment after it appears: ask again next time.
        if !(id.aumid.is_empty() && id.exe.ends_with("applicationframehost.exe")) {
            self.0.insert(h.0 as isize, id.clone());
        }
        id
    }
}

/// Re-read the open windows into `apps`, keeping order and icons.
pub fn refresh(apps: &mut Vec<App>, idents: &mut Idents) {
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
        // Apps may ask the taskbar to leave a window out: Explorer marks it with this.
        let unwanted = || !unsafe { GetPropW(h, w!("ITaskList_Deleted")) }.is_invalid();
        if is_app_window(h) && !unwanted() {
            unsafe { (*(out.0 as *mut Vec<HWND>)).push(h) };
        }
        true.into()
    }
    let mut open: Vec<HWND> = vec![];
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut open as *mut _ as isize)) };
    idents.0.retain(|h, _| open.iter().any(|o| o.0 as isize == *h));

    let before: Vec<usize> = apps.iter().map(|a| a.windows.len()).collect();
    apps.iter_mut().for_each(|a| a.windows.clear());
    for h in open {
        let id = idents.get(h);
        if let Some(a) = apps.iter_mut().find(|a| a.id.same(&id)) {
            a.windows.push(h);
            continue;
        }
        let folder = apps_folder(&id.aumid);
        let known = !id.aumid.is_empty() && shell_item::<IShellItem>(&folder).is_ok();
        let launch = if known { folder } else { id.exe.clone() };
        let name = title(h);
        apps.push(App { pinned: false, windows: vec![h], ..pin(name, id, launch) });
    }
    for (a, n) in apps.iter_mut().zip(before) {
        if a.windows.len() > n {
            a.bounce = None;
        }
    }
    apps.retain(|a| a.pinned || !a.windows.is_empty());
}

type Loaded = (Ident, i32, Option<Image>);
static LOADED: Mutex<Vec<(isize, Loaded)>> = Mutex::new(vec![]);

/// Icons read for `bar` since the last call.
pub fn loaded(bar: HWND) -> Vec<Loaded> {
    LOADED.lock().unwrap().extract_if(.., |l| l.0 == bar.0 as isize).map(|l| l.1).collect()
}

/// Read the shell icons of the `apps` that have none yet, at `px`, and tell `bar` about each. One can take 80 ms, so not
/// on this thread: a new app shows up while things are moving.
pub fn load_icons(bar: HWND, apps: &mut [App], px: i32) {
    let mut all = vec![];
    for a in apps.iter_mut().filter(|a| matches!(a.icon, Icon::Unknown)) {
        a.icon = Icon::Asked(px);
        let folder = if a.id.aumid.is_empty() { String::new() } else { apps_folder(&a.id.aumid) };
        all.push((a.id.clone(), [folder, a.id.exe.clone(), a.launch.clone()]));
    }
    if all.is_empty() {
        return;
    }
    let bar = bar.0 as isize;
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut icons = Icons::new(px, true);
        for (id, sources) in all {
            let image = sources.iter().filter(|s| !s.is_empty()).find_map(|s| icons.read(s));
            LOADED.lock().unwrap().push((bar, (id, px, image)));
            let _ = PostMessageW(Some(HWND(bar as _)), WM_ICONS, WPARAM(0), LPARAM(0));
        }
        CoUninitialize();
    });
}

pub fn pixels(p: &IWICBitmapSource) -> Option<Image> {
    let (mut w, mut h) = (0, 0);
    unsafe {
        p.GetSize(&mut w, &mut h).ok()?;
        let mut px = vec![0; (w * h * 4) as usize];
        p.CopyPixels(std::ptr::null(), w * 4, &mut px).ok()?;
        Some(Image { w, h, px })
    }
}

/// Icon of anything the shell can name.
pub fn shell_icon(d2d: &ID2D1DeviceContext, wic: &IWICImagingFactory, name: &str, px: i32) -> Option<ID2D1Bitmap> {
    let bmp = shell_picture(wic, name, px, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK)?;
    unsafe { d2d.CreateBitmapFromWicBitmap(&bmp, None) }.ok().and_then(|b| b.cast().ok())
}

pub fn shell_picture(wic: &IWICImagingFactory, name: &str, px: i32, how: SIIGBF) -> Option<IWICBitmapSource> {
    unsafe {
        let hbm = shell_item::<IShellItemImageFactory>(name).ok()?.GetImage(SIZE { cx: px, cy: px }, how).ok()?;
        // The shell hands out straight alpha; Direct2D wants it premultiplied, or curved edges come out jagged.
        let bmp = wic.CreateBitmapFromHBITMAP(hbm, HPALETTE::default(), WICBitmapUseAlpha);
        let _ = DeleteObject(hbm.into());
        WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &bmp.ok()?).ok()
    }
}

pub fn item_name(i: &IShellItem, form: SIGDN) -> Option<String> {
    unsafe {
        let p = i.GetDisplayName(form).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

/// What Explorer calls something the shell can name.
pub fn display_name(path: &str) -> Option<String> {
    item_name(&shell_item(path).ok()?, SIGDN_NORMALDISPLAY)
}

/// Every Start menu entry: what it is called, and its name for the shell. Looking takes a while: not for the main thread.
pub fn installed_apps() -> impl Iterator<Item = (String, String)> {
    let all = unsafe { shell_item::<IShellItem>("shell:AppsFolder").and_then(|f| f.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems)) }.ok();
    std::iter::from_fn(move || {
        let mut one = [None];
        unsafe { all.as_ref()?.Next(&mut one, None) }.ok()?;
        one[0].take()
    })
    .filter_map(|i| Some((item_name(&i, SIGDN_NORMALDISPLAY)?, apps_folder(&item_name(&i, SIGDN_PARENTRELATIVEPARSING)?))))
}

/// The Start menu entry called `name`, as a name for the shell. Not for the main thread either.
pub fn installed(name: &str) -> Option<String> {
    static KNOWN: std::sync::Mutex<Option<HashMap<String, Option<String>>>> = std::sync::Mutex::new(None);
    let find = || installed_apps().find(|a| a.0.eq_ignore_ascii_case(name)).map(|a| a.1);
    KNOWN.lock().unwrap().get_or_insert_default().entry(name.to_owned()).or_insert_with(find).clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_side_by_side_cover_the_width() {
        assert!(spans_cover(&mut [(-8, 1008)], 0, 1000));
        assert!(spans_cover(&mut [(500, 1000), (0, 500)], 0, 1000));
        assert!(!spans_cover(&mut [(0, 400), (500, 1000)], 0, 1000));
        assert!(!spans_cover(&mut [(0, 800), (100, 700)], 0, 1000));
        assert!(!spans_cover(&mut [], 0, 1000));
    }

    #[test]
    fn identity() {
        let edge = Ident::new("MSEdge", r"C:\Edge\msedge.exe");
        assert!(edge.same(&Ident::new("", r"c:\edge\MSEDGE.exe")));
        assert!(edge.same(&Ident::new("msedge", "")));
        assert!(!edge.same(&Ident::new("msedge._crx_abc", r"C:\Edge\msedge.exe")), "a web app is its own app");
        let host = r"C:\Windows\System32\ApplicationFrameHost.exe";
        assert!(!Ident::new("Calc!App", host).same(&Ident::new("Settings!App", host)));
        assert!(!Ident::default().same(&Ident::default()), "unknown windows are never grouped");
    }

    #[test]
    fn pins_round_trip() {
        let text = "File Explorer\tmicrosoft.windows.explorer\t\tC:\\x y\\File Explorer.lnk\nbroken line\nNo launch\ta\tb\t\n";
        let pins = parse_pins(text);
        assert_eq!(pins.len(), 1);
        assert_eq!(format_pins(&pins), text.lines().next().unwrap().to_owned() + "\n");
    }
}
