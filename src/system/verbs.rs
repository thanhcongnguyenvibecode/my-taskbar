//! What Windows offers for an app on a right click, asked of the shell itself: so it is the same as in Windows' own Start
//! menu, uninstalling included, and the shell carries it out too. Asking takes some 100 ms: not for the main thread.

use std::collections::{BTreeMap, VecDeque};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_Link_TargetParsingPath;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use super::apps::{APPS_FOLDER, item_name, shell_item};
use super::icons::{ALONE, end_with_us};

/// Posted to the bar when there is an `answer`.
pub const WM_VERBS: u32 = WM_APP + 11;
/// Recent files of an app.
const RECENT: usize = 5;

#[derive(Default, Clone)]
pub struct Options {
    pub launch: String,
    /// Empty for Store apps.
    pub exe: String,
    /// The shell's name for each, in lower case, and what to call it.
    pub verbs: Vec<(String, String)>,
    /// Name and path.
    pub recent: Vec<(String, String)>,
}

static ANSWERS: Mutex<VecDeque<Options>> = Mutex::new(VecDeque::new());

/// The next one, for each `WM_VERBS`.
pub fn answer() -> Option<Options> {
    ANSWERS.lock().unwrap().pop_front()
}

fn tell(bar: isize, o: Options) {
    ANSWERS.lock().unwrap().push_back(o);
    let _ = unsafe { PostMessageW(Some(HWND(bar as _)), WM_VERBS, WPARAM(0), LPARAM(0)) };
}

/// Answers to `ask_soon`, by `launch`, while the Start panel is open.
static KNOWN: Mutex<BTreeMap<String, Options>> = Mutex::new(BTreeMap::new());
/// Counts what `ask_soon` was asked.
static LATEST: AtomicUsize = AtomicUsize::new(0);

pub fn forget() {
    KNOWN.lock().unwrap().clear();
}

/// The same as `ask` for something that is only looked at, perhaps on the way to something else: not before that has lasted
/// a moment, and only the last one is answered. `app`: not a file, about which there is nothing to ask.
pub fn ask_soon(bar: HWND, launch: String, app: bool) {
    let (bar, turn) = (bar.0 as isize, LATEST.fetch_add(1, SeqCst) + 1);
    let known = KNOWN.lock().unwrap().get(&launch).cloned();
    if let Some(o) = known.or_else(|| (!app).then(|| Options { launch: launch.clone(), ..Default::default() })) {
        return tell(bar, o);
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(120));
        if LATEST.load(SeqCst) != turn {
            return;
        }
        let o = options(launch);
        KNOWN.lock().unwrap().insert(o.launch.clone(), o.clone());
        if LATEST.load(SeqCst) == turn {
            tell(bar, o);
        }
    });
}

/// What the helper is started with; after it the app.
pub const FLAG: &str = "--verbs";
/// Something in the shell hangs.
const ANSWER: Duration = Duration::from_secs(3);

/// The helper: what can be done with `launch` goes out, a line for each.
pub fn serve(launch: &str) {
    print!("{}", write(&look(launch.into())));
}

fn write(o: &Options) -> String {
    let plain = |t: &str| t.replace(['\t', '\n', '\r'], " ");
    let line = |kind: &str, (a, b): &(String, String)| format!("{kind}\t{}\t{}\n", plain(a), plain(b));
    let exe = format!("exe\t{}\t\n", o.exe);
    std::iter::once(exe).chain(o.verbs.iter().map(|v| line("verb", v))).chain(o.recent.iter().map(|r| line("recent", r))).collect()
}

fn read(launch: String, text: &str) -> Options {
    let mut o = Options { launch, ..Default::default() };
    for l in text.lines() {
        match l.split('\t').collect::<Vec<_>>()[..] {
            ["exe", exe, _] => o.exe = exe.into(),
            ["verb", a, b] => o.verbs.push((a.into(), b.into())),
            ["recent", a, b] => o.recent.push((a.into(), b.into())),
            _ => {}
        }
    }
    o
}

/// Asks in a process of its own: the shell loads the extensions of all kinds of programs for this, and keeps them.
fn options(launch: String) -> Options {
    let _alone = ALONE.lock().unwrap();
    // The tests are another program.
    let Some(exe) = std::env::current_exe().ok().filter(|_| !cfg!(test)) else { return look(launch) };
    let child = Command::new(exe).args([FLAG, &launch]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
    let Ok(mut child) = child else { return look(launch) };
    end_with_us(&child);
    let since = Instant::now();
    // What it writes is far less than a pipe holds.
    while matches!(child.try_wait(), Ok(None)) {
        if since.elapsed() > ANSWER {
            let _ = child.kill();
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut text = String::new();
    let _ = child.stdout.take().map(|mut o| o.read_to_string(&mut text));
    read(launch, &text)
}

fn look(launch: String) -> Options {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let exe = target(&launch).unwrap_or_default();
        let verbs = Shell::of(&launch).map(|s| s.verbs()).unwrap_or_default();
        let recent = recent(&launch).unwrap_or_default();
        CoUninitialize();
        Options { launch, exe, verbs, recent }
    }
}

/// Find out what can be done with the app `launch`.
pub fn ask(bar: HWND, launch: String) {
    let bar = bar.0 as isize;
    std::thread::spawn(move || tell(bar, options(launch)));
}

/// Only the files that an app on the bar has opened lately. The answer has `name` as its `launch`. `ids`: what the shell may
/// know the app by, the likeliest first.
pub fn ask_recent(bar: HWND, name: String, ids: Vec<String>) {
    let bar = bar.0 as isize;
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let recent = ids.iter().filter_map(|id| files_of(id)).find(|f| !f.is_empty()).unwrap_or_default();
        tell(bar, Options { launch: name, recent, ..Default::default() });
        CoUninitialize();
    });
}

/// What the shell calls a program that has not named itself: its path, with the folder all PCs have written as an id.
pub fn ids_of_exe(exe: &str) -> Vec<String> {
    let exe = exe.to_lowercase();
    let known = [("ProgramW6432", "{6D809377-6AF0-444B-8957-A3773F02200E}"), ("ProgramFiles(x86)", "{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}"), ("SystemRoot", "{F38BF404-1D43-42F2-9305-67DE0B28FC23}")];
    let system = std::env::var("SystemRoot").map(|r| (format!(r"{r}\System32"), "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}")).ok();
    let known = system.into_iter().chain(known.into_iter().filter_map(|(var, id)| Some((std::env::var(var).ok()?, id))));
    let within = known.filter_map(|(folder, id)| exe.strip_prefix(&format!(r"{}\", folder.to_lowercase())).map(|rest| format!(r"{id}\{rest}")));
    within.chain([exe.clone()]).filter(|id| !id.is_empty()).collect()
}

/// Do `verb` with the app `launch`.
pub fn run(launch: String, verb: String) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        // A refused question of Windows, such as the one for administrator rights, is an error too: nothing to report.
        let _ = Shell::of(&launch).and_then(|s| s.run(&verb));
        CoUninitialize();
    });
}

/// The shell's menu of one item, never shown.
struct Shell {
    menu: HMENU,
    of: IContextMenu,
}

impl Drop for Shell {
    fn drop(&mut self) {
        let _ = unsafe { DestroyMenu(self.menu) };
    }
}

impl Shell {
    const FIRST: u32 = 1;

    fn of(launch: &str) -> Result<Shell> {
        unsafe {
            let of = shell_item::<IShellItem>(launch)?.BindToHandler(None, &BHID_SFUIObject)?;
            let s = Shell { menu: CreatePopupMenu()?, of };
            s.of.QueryContextMenu(s.menu, 0, Self::FIRST, 0x7FFF, CMF_NORMAL).ok()?;
            Ok(s)
        }
    }

    /// Id, name for the shell and text of every plain row.
    fn rows(&self) -> Vec<(u32, String, String)> {
        let row = |i: i32| unsafe {
            let id = GetMenuItemID(self.menu, i);
            if !(Self::FIRST..0x8000).contains(&id) {
                return None; // a line, or a menu of its own
            }
            let (mut verb, mut text) = ([0u16; 128], [0u16; 256]);
            let _ = self.of.GetCommandString((id - Self::FIRST) as usize, GCS_VERBW, None, PSTR(verb.as_mut_ptr() as _), verb.len() as u32 - 1);
            GetMenuStringW(self.menu, i as u32, Some(&mut text), MF_BYPOSITION);
            let plain = |t: &[u16]| String::from_utf16_lossy(&t[..t.iter().position(|c| *c == 0).unwrap_or(t.len())]);
            let (verb, text) = (plain(&verb).to_lowercase(), plain(&text).replace('&', ""));
            (!verb.is_empty() && !text.is_empty()).then_some((id, verb, text))
        };
        (0..unsafe { GetMenuItemCount(Some(self.menu)) }).filter_map(row).collect()
    }

    fn verbs(&self) -> Vec<(String, String)> {
        self.rows().into_iter().map(|(_, verb, text)| (verb, text)).collect()
    }

    fn run(&self, verb: &str) -> Result<()> {
        let (id, ..) = self.rows().into_iter().find(|r| r.1 == verb).ok_or(Error::from(E_INVALIDARG))?;
        let how = CMINVOKECOMMANDINFO {
            cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
            fMask: SEE_MASK_NOASYNC, // this thread ends right after
            lpVerb: PCSTR((id - Self::FIRST) as usize as *const u8),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        unsafe { self.of.InvokeCommand(&how) }
    }
}

/// The program behind an app of the Start menu, if it is not from the Store.
pub fn target(launch: &str) -> Option<String> {
    unsafe {
        let p = shell_item::<IShellItem2>(launch).ok()?.GetString(&PKEY_Link_TargetParsingPath).ok()?;
        let path = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        path.filter(|p| Path::new(p).is_file())
    }
}

/// The files an app has opened lately, as in its jump list.
fn recent(launch: &str) -> Option<Vec<(String, String)>> {
    files_of(launch.strip_prefix(APPS_FOLDER)?)
}

fn files_of(id: &str) -> Option<Vec<(String, String)>> {
    unsafe {
        let lists: IApplicationDocumentLists = CoCreateInstance(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER).ok()?;
        lists.SetAppID(&HSTRING::from(id)).ok()?;
        let list: IObjectArray = lists.GetList(ADLT_RECENT, 4 * RECENT as u32).ok()?;
        let one = |i: u32| {
            let item: IShellItem = list.GetAt(i).ok()?;
            let path = item_name(&item, SIGDN_FILESYSPATH)?;
            // Asking for a file on a server that is gone takes very long.
            (!path.starts_with(r"\\") && Path::new(&path).exists()).then_some((item_name(&item, SIGDN_NORMALDISPLAY)?, path))
        };
        Some((0..list.GetCount().ok()?).filter_map(one).take(RECENT).collect())
    }
}

/// What to call the shell's `verb`, with its symbol. `None`: not for our menu, which has pins of its own.
pub fn label(verb: &str, text: &str) -> Option<(&'static str, String)> {
    let (glyph, ours) = match verb {
        "open" | "link" | "pintostartscreen" | "unpinfromstartscreen" | "taskbarpin" | "taskbarunpin" => return None,
        "opennewwindow" => ("\u{E78B}", "Mở cửa sổ mới"),
        "runas" => ("\u{E7EF}", "Chạy với quyền quản trị"),
        "openfilelocation" => ("\u{E838}", "Mở vị trí tệp"),
        "uninstall" => ("\u{E74D}", "Gỡ cài đặt"),
        "connectnetworkdrive" => ("\u{E8CE}", "Kết nối ổ đĩa mạng"),
        "disconnectnetworkdrive" => ("\u{E8CD}", "Ngắt ổ đĩa mạng"),
        "itemproperties" | "properties" => ("\u{E946}", "Thuộc tính"),
        "manage" => ("\u{E90F}", "Quản lý máy tính"),
        _ => ("", text), // in the language of Windows
    };
    Some((glyph, ours.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        assert_eq!(label("runas", "Run as administrator").unwrap().1, "Chạy với quyền quản trị");
        assert_eq!(label("something", "Something new").unwrap().1, "Something new");
        assert!(label("taskbarpin", "Pin to taskbar").is_none());
    }

    #[test]
    fn programs_have_the_ids_of_the_shell() {
        let root = std::env::var("SystemRoot").unwrap();
        assert_eq!(ids_of_exe(&format!(r"{root}\System32\mspaint.exe"))[0], r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\mspaint.exe");
        assert_eq!(ids_of_exe(r"X:\tools\a.exe"), [r"x:\tools\a.exe"]);
        assert!(ids_of_exe("").is_empty());
    }

    /// Of the real shell: every Windows has Explorer.
    #[test]
    fn the_shell_answers() {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let verbs = Shell::of(&format!("{APPS_FOLDER}Microsoft.Windows.Explorer")).unwrap().verbs();
        assert!(verbs.iter().any(|v| v.0 == "open"), "{verbs:?}");
        let shell = format!("{APPS_FOLDER}{{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}}\\WindowsPowerShell\\v1.0\\powershell.exe");
        let verbs = Shell::of(&shell).unwrap().verbs();
        assert!(["runas", "openfilelocation"].iter().all(|w| verbs.iter().any(|v| v.0 == *w)), "{verbs:?}");
        assert!(target(&shell).unwrap().to_lowercase().ends_with(r"\powershell.exe"));
        assert!(recent(&shell).is_some());
    }

    #[test]
    fn through_the_pipe() {
        let o = Options { launch: "x".into(), exe: r"C:\Thư mục\a.exe".into(), verbs: vec![("runas".into(), "Run\tas".into())], recent: vec![("Báo cáo".into(), r"D:\b.docx".into())] };
        let back = read("x".into(), &write(&o));
        assert_eq!((back.exe, back.verbs, back.recent), (o.exe, vec![("runas".into(), "Run as".into())], o.recent));
        assert!(read("x".into(), "").verbs.is_empty(), "it was ended");
    }
}
