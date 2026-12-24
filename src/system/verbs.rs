//! What Windows offers for an app on a right click, asked of the shell itself: so it is the same as in Windows' own Start
//! menu, uninstalling included, and the shell carries it out too. Asking takes some 100 ms: not for the main thread.

use std::path::Path;
use std::sync::Mutex;

use windows::Win32::Foundation::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_Link_TargetParsingPath;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use super::apps::{APPS_FOLDER, item_name, shell_item};

/// Posted to the bar when there is an `answer`.
pub const WM_VERBS: u32 = WM_APP + 11;
/// Recent files of an app.
const RECENT: usize = 5;

#[derive(Default)]
pub struct Options {
    pub launch: String,
    /// Empty for Store apps.
    pub exe: String,
    /// The shell's name for each, in lower case, and what to call it.
    pub verbs: Vec<(String, String)>,
    /// Name and path.
    pub recent: Vec<(String, String)>,
}

static ANSWER: Mutex<Option<Options>> = Mutex::new(None);

pub fn answer() -> Option<Options> {
    ANSWER.lock().unwrap().take()
}

/// Find out what can be done with the app `launch`.
pub fn ask(bar: HWND, launch: String) {
    let bar = bar.0 as isize;
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let exe = target(&launch).unwrap_or_default();
        let verbs = Shell::of(&launch).map(|s| s.verbs()).unwrap_or_default();
        let recent = recent(&launch).unwrap_or_default();
        *ANSWER.lock().unwrap() = Some(Options { launch, exe, verbs, recent });
        let _ = PostMessageW(Some(HWND(bar as _)), WM_VERBS, WPARAM(0), LPARAM(0));
        CoUninitialize();
    });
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

fn target(launch: &str) -> Option<String> {
    unsafe {
        let p = shell_item::<IShellItem2>(launch).ok()?.GetString(&PKEY_Link_TargetParsingPath).ok()?;
        let path = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        path.filter(|p| Path::new(p).is_file())
    }
}

/// The files an app has opened lately, as in its jump list.
fn recent(launch: &str) -> Option<Vec<(String, String)>> {
    let id = launch.strip_prefix(APPS_FOLDER)?;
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
}
