//! What the Start panel lists: the apps in Windows' own Start menu with their icons, which of them are pinned, what was
//! used lately, and the user. Read on a thread soon after the bar starts and again at each opening, and kept, so that the
//! panel has everything to show at once.

use std::collections::HashSet;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use windows::Data::Json::JsonObject;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::StrCmpLogicalW;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::*;

use super::index;
use super::apps::{display_name, installed_apps, link_target, pixels};
use super::icons::{Icons, tidy_memory};
use super::tray::Image;

/// The lists or some icon in them changed.
pub const WM_ENTRIES: u32 = WM_APP + 8;

#[derive(Default)]
pub struct Entry {
    pub name: String,
    /// What the shell opens.
    pub launch: String,
    /// Place in `GROUPS`.
    pub group: usize,
    /// Unset: not looked for yet. `None`: there is none.
    pub icon: OnceLock<Option<Image>>,
    /// The same for what is in the file, or a large icon. Only looked for when it is to be seen.
    pub picture: OnceLock<Option<Image>>,
}

#[derive(Clone)]
pub struct Lists {
    px: i32,
    pub all: Vec<Arc<Entry>>,
    /// By `launch`. `None`: not read yet.
    pub pins: Option<Vec<String>>,
    /// Newest first, with when a file was used, or `None` for an app just installed.
    pub recent: Vec<(Arc<Entry>, Option<SystemTime>)>,
    pub user: Option<Arc<Entry>>,
    /// Programs that are not in the Start menu. Only for searching.
    pub others: Vec<Arc<Entry>>,
}

static KNOWN: Mutex<Lists> = Mutex::new(Lists { px: 0, all: vec![], pins: None, recent: vec![], user: None, others: vec![] });

/// A `WM_ENTRIES` is on its way: icons come in faster than they could be shown one by one.
static POSTED: AtomicBool = AtomicBool::new(false);

pub fn lists() -> Lists {
    POSTED.store(false, SeqCst);
    KNOWN.lock().unwrap().clone()
}

/// Read everything again, with icons of `px`, and tell `bar` as it comes in.
pub fn refresh(bar: HWND, px: i32) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, SeqCst) {
        return;
    }
    // Bars on screens of different scales share them: the largest does for all.
    let px = px.max(lists().px);
    let bar = bar.0 as isize;
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            read(px, || {
                if !POSTED.swap(true, SeqCst) {
                    let _ = PostMessageW(Some(HWND(bar as _)), WM_ENTRIES, WPARAM(0), LPARAM(0));
                }
            });
            CoUninitialize();
        }
        tidy_memory();
        BUSY.store(false, SeqCst);
    });
}

fn read(px: i32, changed: impl Fn()) {
    let old = lists();
    let mut had: Vec<Arc<Entry>> = vec![];
    if old.px == px {
        had.extend(old.all.iter().chain(old.recent.iter().map(|r| &r.0)).chain(&old.user).chain(&old.others).cloned());
    }
    // Entries that stay keep their icon.
    let entry = |name: String, launch: String| {
        had.iter().find(|e| e.launch == launch && e.name == name).cloned().unwrap_or_else(|| Arc::new(Entry { group: group(&name, &launch), name, launch, ..Default::default() }))
    };
    let mut all: Vec<_> = installed_apps().filter(|(_, launch)| !is_document(launch)).map(|(name, launch)| entry(name, launch)).collect();
    if all.is_empty() {
        return; // Explorer is not answering: keep what was known
    }
    all.sort_by_cached_key(|e| Logical(HSTRING::from(&e.name)));
    let recent: Vec<_> = new_apps(&all).into_iter().map(|e| (e, None)).chain(recent_files().into_iter().map(|(name, path, at)| (entry(name, path), Some(at)))).collect();
    let user = display_name("shell:::{59031a47-3f72-44a7-89c5-5595fe6b30ee}").map(|name| entry(name, "ms-settings:yourinfo".into()));
    {
        let mut known = KNOWN.lock().unwrap();
        (known.px, known.all, known.recent, known.user) = (px, all.clone(), recent.clone(), user.clone());
    }
    changed();
    if old.pins.is_none() {
        let pins = std::fs::read_to_string(pins_file()).map(|t| t.lines().map(str::to_owned).collect()).unwrap_or_else(|_| windows_pins(&all));
        KNOWN.lock().unwrap().pins.get_or_insert(pins);
        changed();
    }
    // Without Windows Search there are none, as in Windows' own Start.
    let others = other_programs(index::programs().unwrap_or_default(), &all).into_iter().map(|(name, path)| entry(name, path)).collect::<Vec<_>>();
    KNOWN.lock().unwrap().others = others.clone();
    changed();

    if let Some(u) = user {
        u.icon.get_or_init(|| avatar(px));
    }
    let mut icons = Icons::new(px, false);
    // What is in sight at first comes first.
    let pins = lists().pins.unwrap_or_default();
    let pinned = all.iter().filter(|e| pins.contains(&e.launch));
    for e in pinned.chain(recent.iter().map(|r| &r.0)).chain(&all).chain(&others).filter(|e| e.icon.get().is_none()) {
        let _ = e.icon.set(icons.read(&e.launch));
        changed();
    }
}

/// Name and path of those `programs` that are not among the apps already.
fn other_programs(programs: Vec<PathBuf>, all: &[Arc<Entry>]) -> Vec<(String, String)> {
    let known: HashSet<String> = all.iter().map(|e| e.name.to_lowercase()).collect();
    let named = programs.into_iter().filter_map(|p| Some((p.file_stem()?.to_str()?.to_owned(), p.to_str()?.to_owned())));
    named.filter(|(name, _)| !known.contains(&name.to_lowercase())).collect()
}

/// Manuals and web links, which installers like to add to the Start menu.
fn is_document(launch: &str) -> bool {
    let l = launch.to_lowercase();
    l.contains("://") || [".url", ".htm", ".html", ".txt", ".chm", ".pdf", ".rtf"].iter().any(|e| l.ends_with(e))
}

pub const GROUPS: [&str; 9] = ["Năng suất", "Công cụ lập trình", "Tiện ích", "Sáng tạo", "Giải trí", "Trò chơi", "Liên lạc", "Tin tức và đọc", "Khác"];
const OTHER: usize = GROUPS.len() - 1;

/// Windows keeps its own categories to itself, so apps are told apart by words in their name and path. First match wins.
fn group(name: &str, launch: &str) -> usize {
    const WORDS: [(usize, &[&str]); 11] = [
        (OTHER, &["uninst", "gỡ cài đặt", "卸载"]),
        (5, &["solitaire", "xbox", "riot", "steam", "epic games", "game", "gaming", "arena", "aoe-hd", "age of empires", "pro evolution", "minecraft", "roblox", "garena"]),
        (0, &["chatgpt", "claude", "copilot", "officehub"]),
        (1, &["visual studio", "visualstudio", " vs 20", "python", "git bash", "git cmd", "git gui", "github", "node.js", "powershell", "cmd.exe", "windowsterminal", "sdk", "debug", "cert kit", "appverif", "odbc", "antigravity", "docker", "jetbrains", "postman", "android studio"]),
        (3, &["adobe", "capcut", "jianying", "clipchamp", "paint", "photos", "framer", "figma", "canva", "blender", "obs studio", "subtitle edit", "video frame", "davinci", "elgato", "stream deck"]),
        (4, &["vlc", "zunemusic", "zunevideo", "mediaplayer", "spotify", "music", "netflix", "youtube", "fpt play", "dolby"]),
        (6, &["zalo", "viber", "discord", "telegram", "whatsapp", "messenger", "teams", "skype", "zoom", "yourphone", "windowslive.mail"]),
        (7, &["calibre", "kindle", "bingnews", "bingweather", "windowsmaps", "e-book"]),
        (0, &["msedge", "chrome", "opera", "firefox", "brave", "browser", "windows.explorer", "notepad", "winword", "excel", "powerpnt", "powerpoint", "onenote", "wps office", "pdf", "todos", "calendar", "outlook", "onedrive", "skydrive", "stickynotes", "powerautomate", "notion", "obsidian"]),
        // The Windows folders, and what else comes with Windows or the PC.
        (2, &["{1ac14e77", "{d65231b0", "{f38bf404", "microsoft", "immersivecontrolpanel", "winrar", "7-zip", "ultraviewer", "teamviewer", "crystaldisk", "nvidia", "intel", "realtek", "asus", "cloudflare"]),
        (2, &["download", "converter", "nearbyshare"]),
    ];
    let text = format!("{name} {launch}").to_lowercase();
    WORDS.iter().find(|(_, words)| words.iter().any(|w| text.contains(w))).map_or(OTHER, |g| g.0)
}

fn pins_file() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"my-taskbar\start-pins.txt")
}

pub fn toggle_pin(launch: &str) -> std::io::Result<()> {
    change_pins(|pins| match pins.iter().position(|p| p == launch) {
        Some(i) => drop(pins.remove(i)),
        None => pins.push(launch.into()),
    })
}

/// Move a pin before all others.
pub fn pin_first(launch: &str) -> std::io::Result<()> {
    change_pins(|pins| {
        if let Some(i) = pins.iter().position(|p| p == launch) {
            pins[..=i].rotate_right(1);
        }
    })
}

fn change_pins(how: impl FnOnce(&mut Vec<String>)) -> std::io::Result<()> {
    let mut known = KNOWN.lock().unwrap();
    let Some(pins) = &mut known.pins else { return Ok(()) };
    how(pins);
    std::fs::create_dir_all(pins_file().parent().unwrap())?;
    std::fs::write(pins_file(), pins.join("\n"))
}

/// What is pinned in Windows' own Start (Windows 11), until the user changes a pin here.
fn windows_pins(all: &[Arc<Entry>]) -> Vec<String> {
    let out = std::env::temp_dir().join("my-taskbar-start.json");
    let ran = Command::new("powershell.exe").args(["-NoProfile", "-Command", "Export-StartLayout -Path $env:LAYOUT"]).env("LAYOUT", &out).creation_flags(CREATE_NO_WINDOW.0).status();
    let text = ran.and_then(|_| std::fs::read_to_string(&out)).unwrap_or_default();
    let _ = std::fs::remove_file(&out);
    parse_layout(&text).unwrap_or_default().iter().filter_map(|p| find_pin(all, p)).collect()
}

/// The pins in an exported layout: an app id, or the path of a shortcut.
fn parse_layout(json: &str) -> Result<Vec<String>> {
    let list = JsonObject::Parse(&HSTRING::from(json.trim_start_matches('\u{feff}')))?.GetNamedArray(h!("pinnedList"))?;
    let one = |o: JsonObject| [h!("packagedAppId"), h!("desktopAppId"), h!("desktopAppLink")].iter().find_map(|k| o.GetNamedString(k).ok());
    Ok((0..list.Size()?).filter_map(|i| Some(one(list.GetObjectAt(i).ok()?)?.to_string())).collect())
}

fn find_pin(all: &[Arc<Entry>], pin: &str) -> Option<String> {
    let link = pin.to_lowercase().ends_with(".lnk").then(|| Path::new(pin).file_stem()?.to_str()).flatten();
    let same = |e: &&Arc<Entry>| match link {
        Some(name) => e.name.eq_ignore_ascii_case(name),
        None => e.launch.rsplit('\\').next().is_some_and(|id| id.eq_ignore_ascii_case(pin)),
    };
    all.iter().find(same).map(|e| e.launch.clone())
}

/// The latest documents Windows remembers, unless the user turned that off: then it keeps none.
fn recent_files() -> Vec<(String, String, SystemTime)> {
    let dir = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"Microsoft\Windows\Recent");
    let mut links: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    links.sort_by(|a, b| b.cmp(a));
    let file = |(at, link): (SystemTime, PathBuf)| {
        let target = link_target(&link)?;
        // Asking for a file on a server that is gone takes very long.
        (!target.starts_with(r"\\") && Path::new(&target).is_file()).then(|| Some((Path::new(&target).file_stem()?.to_string_lossy().into(), target.clone(), at)))?
    };
    links.into_iter().take(150).filter_map(file).take(18).collect()
}

/// Up to two apps whose shortcut appeared within a week.
fn new_apps(all: &[Arc<Entry>]) -> Vec<Arc<Entry>> {
    fn walk(dir: &Path, out: &mut Vec<(SystemTime, PathBuf)>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                walk(&e.path(), out);
            } else if let Ok(at) = m.created() {
                out.push((at, e.path()));
            }
        }
    }
    let mut links = vec![];
    for root in ["APPDATA", "ProgramData"].iter().filter_map(std::env::var_os) {
        walk(&PathBuf::from(root).join(r"Microsoft\Windows\Start Menu\Programs"), &mut links);
    }
    links.retain(|l| l.0.elapsed().is_ok_and(|t| t < Duration::from_secs(7 * 86400)));
    links.sort_by(|a, b| b.cmp(a));
    let app = |l: &(SystemTime, PathBuf)| all.iter().find(|e| l.1.file_stem().is_some_and(|s| s.to_string_lossy() == e.name) && !e.name.to_lowercase().contains("uninst")).cloned();
    links.iter().filter_map(app).take(2).collect()
}

/// How long ago, in words.
pub fn ago(t: Duration) -> String {
    match t.as_secs() / 60 {
        0 => "Vừa xong".into(),
        m if m < 60 => format!("{m} phút trước"),
        m if m < 24 * 60 => format!("{} giờ trước", m / 60),
        m => format!("{} ngày trước", m / (24 * 60)),
    }
}

/// The picture of the user's account.
fn avatar(px: i32) -> Option<Image> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let mut user = [0u64; 32]; // TOKEN_USER and the SID it points to
        let read = GetTokenInformation(token, TokenUser, Some(user.as_mut_ptr() as _), size_of_val(&user) as u32, &mut 0);
        let _ = CloseHandle(token);
        read.ok()?;
        let mut sid = PWSTR::null();
        ConvertSidToStringSidW((*(user.as_ptr() as *const TOKEN_USER)).User.Sid, &mut sid).ok()?;
        let key = sid.to_string().map(|s| format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\AccountPicture\Users\{s}"));
        let _ = LocalFree(Some(HLOCAL(sid.0 as _)));

        let mut file = [0u16; 512];
        let mut size = size_of_val(&file) as u32;
        RegGetValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(key.ok()?), w!("Image192"), RRF_RT_REG_SZ, None, Some(file.as_mut_ptr() as _), Some(&mut size)).ok().ok()?;
        let frame = wic.CreateDecoderFromFilename(PCWSTR(file.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?.GetFrame(0).ok()?;
        let small = wic.CreateBitmapScaler().ok()?;
        small.Initialize(&frame, px as u32, px as u32, WICBitmapInterpolationModeFant).ok()?;
        pixels(&WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &small).ok()?)
    }
}

/// Text in the order Explorer sorts it.
#[derive(PartialEq, Eq)]
struct Logical(HSTRING);

impl Ord for Logical {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        unsafe { StrCmpLogicalW(&self.0, &o.0) }.cmp(&0)
    }
}

impl PartialOrd for Logical {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

/// The words in what was typed, without anything between them.
pub fn words(query: &str) -> Vec<&str> {
    // Marks can come as characters of their own.
    query.split(|c: char| !c.is_alphanumeric() && !('\u{300}'..='\u{36f}').contains(&c)).filter(|w| !w.is_empty()).collect()
}

/// How well `name` answers `query`, 0 being best; `None` if it does not. Case and Vietnamese marks do not matter.
pub fn rank(name: &str, query: &str) -> Option<u8> {
    let words = words(query);
    // Several words can also be in another order, or apart.
    rank_of(name, query).or_else(|| (words.len() > 1 && words.iter().all(|w| rank_of(name, w).is_some())).then_some(3))
}

/// The same for a program, which also answers to the first letters of its words: "vsc" is Visual Studio Code.
pub fn rank_app(name: &str, query: &str) -> Option<u8> {
    let short = || {
        let query = query.trim();
        // One letter alone is found anyway.
        (query.chars().nth(1).is_some() && query.chars().all(char::is_alphanumeric)).then(|| rank_of(&initials(name), query)).flatten()
    };
    match rank(name, query) {
        Some(at @ 0..=1) => Some(at),
        other => short().map(|_| 1).or(other),
    }
}

/// Of the words in `name`, and of those written together as in "PowerPoint".
fn initials(name: &str) -> String {
    let mut before = ' ';
    name.chars().filter(|c| {
        let first = c.is_alphanumeric() && !before.is_alphanumeric() || c.is_uppercase() && before.is_lowercase();
        before = *c;
        first
    }).collect()
}

fn rank_of(name: &str, query: &str) -> Option<u8> {
    // To Windows this one is a letter of its own, not a marked d.
    let wide = |t: &str| t.replace(['đ', 'Đ'], "d").encode_utf16().collect::<Vec<_>>();
    let (name, query) = (wide(name), wide(query));
    let at = unsafe { FindNLSStringEx(LOCALE_NAME_INVARIANT, FIND_FROMSTART | NORM_IGNORECASE.0 | NORM_IGNORENONSPACE.0, &name, &query, None, None, None, LPARAM(0)) };
    let inside_word = |at: usize| char::from_u32(name[at - 1] as u32).is_some_and(char::is_alphanumeric);
    match usize::try_from(at).ok()? {
        0 => Some(0),
        at => Some(1 + inside_word(at) as u8),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_ignores_case_and_marks() {
        assert_eq!(rank("Đường dẫn", "duong"), Some(0));
        assert_eq!(rank("Máy tính", "TINH"), Some(1));
        assert_eq!(rank("Lịch", "lich"), Some(0));
        assert_eq!(rank("Lịch", "lịc"), Some(0));
        assert_eq!(rank("Ứng dụng", "ung"), Some(0));
        assert_eq!(rank("Notepad", "pad"), Some(2));
        assert_eq!(rank("Notepad", "word"), None);
        assert_eq!(rank("BÁO CÁO TIKTOK NĂM 2025.xlsx", "tiktok bao"), Some(3));
        assert_eq!(rank("BÁO CÁO TIKTOK NĂM 2025.xlsx", "tiktok thang"), None);
        assert_eq!(rank("Calculator", "c++"), None);
    }

    #[test]
    fn programs_by_their_first_letters() {
        assert_eq!(rank_app("Visual Studio Code", "vsc"), Some(1));
        assert_eq!(rank_app("Adobe After Effects 2024", "ae"), Some(1));
        assert_eq!(rank_app("PowerPoint", "PP"), Some(1));
        assert_eq!(rank_app("Máy tính", "mt"), Some(1));
        assert_eq!(rank_app("Ổ Đĩa", "od"), Some(1));
        // The name itself comes first.
        assert_eq!(rank_app("Notepad", "no"), Some(0));
        assert_eq!(rank_app("Notepad", "pad"), Some(2));
        assert_eq!((rank_app("Visual Studio Code", "vc"), rank_app("Zalo", "x")), (None, None));
    }

    #[test]
    fn documents_are_not_apps() {
        assert!(is_document(r"shell:AppsFolder\https://nodejs.org/"));
        assert!(is_document(r"shell:AppsFolder\{6D80}\WinRAR\Rar.TXT"));
        assert!(!is_document(r"shell:AppsFolder\{6D80}\WinRAR\WinRAR.exe"));
    }

    #[test]
    fn apps_are_not_listed_twice() {
        let all = [Arc::new(Entry { name: "Zalo".into(), ..Default::default() })];
        let left = other_programs(vec![r"C:\D\zalo.lnk".into(), r"C:\D\LK magic.exe".into()], &all);
        assert_eq!(left, [("LK magic".into(), r"C:\D\LK magic.exe".into())]);
    }

    #[test]
    fn groups() {
        let of = |name, launch| GROUPS[group(name, launch)];
        assert_eq!(of("Windows PowerShell", r"{1AC14E77}\powershell.exe"), "Công cụ lập trình", "not just part of Windows");
        assert_eq!(of("Máy tính", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"), "Tiện ích");
        assert_eq!(of("Solitaire", "Microsoft.MicrosoftSolitaireCollection!App"), "Trò chơi");
        assert_eq!(of("Uninstall Node.js", ""), "Khác");
        assert_eq!(of("My Island", "MyTask.MyIsland"), "Khác");
    }

    #[test]
    fn pins_of_windows() {
        let app = |name: &str, launch: &str| Arc::new(Entry { name: name.into(), launch: launch.into(), ..Default::default() });
        let all = [app("Paint", r"shell:AppsFolder\Microsoft.Paint_8wekyb3d8bbwe!App"), app("Microsoft Edge", r"shell:AppsFolder\MSEdge")];
        let json = r#"{"pinnedList":[{"desktopAppLink":"%ALLUSERSPROFILE%\\Microsoft Edge.lnk"},{"packagedAppId":"microsoft.paint_8wekyb3d8bbwe!App"},{"packagedAppId":"Gone!App"}]}"#;
        let pins: Vec<_> = parse_layout(json).unwrap().iter().filter_map(|p| find_pin(&all, p)).collect();
        assert_eq!(pins, [all[1].launch.clone(), all[0].launch.clone()]);
        assert!(parse_layout("<LayoutModificationTemplate/>").is_err(), "Windows 10");
    }

    #[test]
    fn times() {
        assert_eq!(ago(Duration::from_secs(59)), "Vừa xong");
        assert_eq!(ago(Duration::from_secs(3 * 3600 + 5)), "3 giờ trước");
        assert_eq!(ago(Duration::from_secs(49 * 3600)), "2 ngày trước");
    }
}
