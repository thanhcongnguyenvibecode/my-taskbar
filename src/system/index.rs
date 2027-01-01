//! The index of Windows Search: asking it, and the programs in it that are in no Start menu, such as those only unpacked into
//! a folder. Those are read all at once, so that searching them while typing needs no waiting. For files see `find`.

use std::path::{Path, PathBuf};

use windows::Win32::System::Com::*;
use windows::Win32::System::Search::*;
use windows::core::*;

/// Windows Search as an OLE DB source, "Search.CollatorDSO".
const COLLATOR: GUID = GUID::from_u128(0x9e175b8b_f52a_11d8_b9a5_505054503030);
const DBGUID_DEFAULT: GUID = GUID::from_u128(0xc8b521fb_5cf3_11ce_ade5_00aa0044773d);

/// Each has its icon in memory: this many at most.
const MOST: usize = 400;

/// Path of every program worth finding. An error when Windows Search is off. Takes about 0.1 s: not for the main thread.
pub fn programs() -> Result<Vec<PathBuf>> {
    let home = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default());
    let mut found = choose(indexed()?, &home);
    found.retain(|p| p.is_file()); // the index can be behind
    found.truncate(MOST);
    Ok(found)
}

/// All programs and shortcuts in the index.
fn indexed() -> Result<Vec<PathBuf>> {
    let mut all = vec![];
    Index::open()?.paths("SELECT System.ItemUrl FROM SystemIndex WHERE SCOPE='file:' AND (System.FileExtension='.exe' OR System.FileExtension='.lnk')", |p| {
        all.push(p);
        true
    })?;
    Ok(all)
}

/// A connection to the index, to be used on the thread that opened it.
pub struct Index {
    session: IDBCreateCommand,
    _source: IDBInitialize,
}

impl Index {
    pub fn open() -> Result<Index> {
        unsafe {
            let source: IDBInitialize = CoCreateInstance(&COLLATOR, None, CLSCTX_INPROC_SERVER)?;
            source.Initialize()?;
            let session = source.cast::<IDBCreateSession>()?.CreateSession(None, &IDBCreateCommand::IID)?.cast()?;
            Ok(Index { session, _source: source })
        }
    }

    /// Hands `each` the answers to `sql` until it returns false. Its only column has to be `System.ItemUrl`, not
    /// `System.ItemPathDisplay`: that can have translated folder names in it.
    pub fn paths(&self, sql: &str, mut each: impl FnMut(PathBuf) -> bool) -> Result<()> {
        #[repr(C)]
        struct Row {
            status: u32,
            url: [u16; 1024],
        }
        unsafe {
            let command: ICommandText = self.session.CreateCommand(None, &ICommandText::IID)?.cast()?;
            command.SetCommandText(&DBGUID_DEFAULT, &HSTRING::from(sql))?;
            let mut rows = None;
            command.Execute(None, &IRowset::IID, None, None, Some(&mut rows))?;
            let rows: IRowset = rows.ok_or_else(Error::empty)?.cast()?;

            let accessor: IAccessor = rows.cast()?;
            let column = DBBINDING {
                iOrdinal: 1,
                obValue: std::mem::offset_of!(Row, url),
                obStatus: std::mem::offset_of!(Row, status),
                dwPart: (DBPART_VALUE.0 | DBPART_STATUS.0) as u32,
                cbMaxLen: size_of::<[u16; 1024]>(),
                wType: DBTYPE_WSTR.0 as u16,
                ..Default::default()
            };
            let mut how = HACCESSOR::default();
            accessor.CreateAccessor(DBACCESSOR_ROWDATA.0 as u32, 1, &column, size_of::<Row>(), &mut how, None)?;

            let mut row = Row { status: 0, url: [0; 1024] };
            loop {
                let (mut handle, mut got) = (0usize, 0);
                rows.GetNextRows(0, 0, &mut got, &mut [&mut handle])?;
                if got == 0 {
                    break;
                }
                let read = rows.GetData(handle, how, &mut row as *mut Row as _);
                rows.ReleaseRows(1, &handle, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut())?;
                if read.is_ok() && row.status == DBSTATUS_S_OK.0 as u32 {
                    let end = row.url.iter().position(|c| *c == 0).unwrap_or(row.url.len());
                    if local_path(&String::from_utf16_lossy(&row.url[..end])).is_some_and(|p| !each(p)) {
                        break;
                    }
                }
            }
            let _ = accessor.ReleaseAccessor(how, None);
            Ok(())
        }
    }
}

/// Not something of another user, nor what programs keep for themselves.
pub fn own(path: &Path, home: &Path) -> bool {
    let users = home.parent().unwrap_or(home);
    let mine = !path.starts_with(users) || path.starts_with(home) || path.starts_with(users.join("Public"));
    mine && !path.components().any(|c| {
        let c = c.as_os_str().to_string_lossy().to_lowercase();
        c.starts_with('.') || ["appdata", "node_modules", "start menu", "$recycle.bin"].contains(&c.as_str())
    })
}

/// Most of what is not `own`, as conditions: the index leaves it out faster than we can.
pub fn scopes_of_others(home: &Path) -> String {
    let folders = |of: &Path| std::fs::read_dir(of).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    let all = home.parent().map(folders).unwrap_or_default().into_iter().chain(folders(home)).filter(|p| p != home && !own(p, home) && p.is_dir());
    all.map(|p| format!(" AND NOT SCOPE='file:{}'", p.to_string_lossy().replace('\\', "/").replace('\'', "''"))).collect()
}

/// `file:C:/Folder/a.exe`, as the index has it. Nothing on a server: asking for a file there can take very long.
fn local_path(url: &str) -> Option<PathBuf> {
    let path = url.strip_prefix("file:")?.trim_start_matches('/');
    (path.as_bytes().get(1) == Some(&b':')).then(|| path.replace('/', "\\").into())
}

/// Leaves out what nobody looks for: parts of other programs, and what belongs to other users. The least deep come first.
fn choose(mut all: Vec<PathBuf>, home: &Path) -> Vec<PathBuf> {
    let lower = |p: &Path| p.to_string_lossy().to_lowercase();
    let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let folder = |p: &Path| p.parent().and_then(Path::file_name).map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    all.retain(|p| {
        // Shortcuts elsewhere are Windows' own, or lead to documents.
        let place = !lower(p).ends_with(".lnk") || folder(p) == "desktop";
        let helper = ["uninst", "crash", "elevate", "helper"].iter().any(|w| stem(p).contains(w));
        own(p, home) && place && !helper
    });
    // "LK magic.exe" in the folder "LK Magic-WIN" is the program, all others in there are parts of it.
    let main = |p: &&PathBuf| !lower(p).ends_with(".lnk") && folder(p).strip_prefix(&stem(p)).is_some_and(|rest| !rest.starts_with(char::is_alphabetic));
    let mains: Vec<PathBuf> = all.iter().filter(main).cloned().collect();
    all.retain(|p| mains.contains(p) || !mains.iter().any(|m| p.starts_with(m.parent().unwrap())));
    all.sort_by_cached_key(|p| (p.components().count(), lower(p)));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_in_the_index() {
        assert_eq!(local_path("file:C:/Users/Me/LK Magic/LK magic.exe"), Some(r"C:\Users\Me\LK Magic\LK magic.exe".into()));
        assert_eq!(local_path("file:///D:/Đồ/100%.exe"), Some(r"D:\Đồ\100%.exe".into()));
        assert_eq!(local_path("file://server/share/a.exe"), None);
        assert_eq!(local_path("mapi://x"), None);
    }

    #[test]
    fn only_programs_worth_finding() {
        let chosen = |all: &[&str]| choose(all.iter().map(PathBuf::from).collect(), Path::new(r"C:\Users\Me")).iter().map(|p| p.to_str().unwrap().to_owned()).collect::<Vec<_>>();
        let lk = r"C:\Users\Me\Downloads\LK Magic-WIN\LK Magic-WIN\LK magic.exe";
        assert_eq!(chosen(&[r"C:\Users\Me\Downloads\LK Magic-WIN\LK Magic-WIN\runtime\lkmagic-core.exe", r"C:\Users\Me\Downloads\LK Magic-WIN\LK Magic-WIN\magick.exe", lk]), [lk]);
        let kept = [r"C:\Users\Me\Desktop\Zalo.lnk", r"C:\Users\Me\Downloads\down.exe", r"C:\Users\Me\Downloads\Setup.exe", r"C:\Users\Public\Desktop\CPU-Z.lnk", r"D:\Tools\bin\tool.exe"];
        assert_eq!(chosen(&kept).len(), kept.len(), "a folder that only starts alike is not the program's own");
        let none = [r"C:\Users\Other\a.exe", r"C:\Users\Me\AppData\Local\a.exe", r"C:\Users\Me\.cargo\a.exe", r"C:\Users\Me\Links\Desktop.lnk", r"D:\App\Uninstall.exe"];
        assert!(chosen(&none).is_empty());
    }

    /// Run by hand, on a PC with Windows Search: `cargo test --release -- --ignored --nocapture index`.
    #[test]
    #[ignore]
    fn index_of_this_pc() {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        for _ in 0..3 {
            let t = std::time::Instant::now();
            let found = programs().unwrap();
            println!("{} programs in {:?}", found.len(), t.elapsed());
        }
        programs().unwrap().iter().for_each(|p| println!("{}", p.display()));
        let names: Vec<_> = programs().unwrap().iter().map(|p| p.file_stem().unwrap().to_string_lossy().into_owned()).cycle().take(1000).collect();
        let t = std::time::Instant::now();
        let hits = names.iter().filter(|n| crate::system::start::rank(n, "magic").is_some()).count();
        println!("1000 names searched in {:?}, {hits} hits", t.elapsed());
    }
}
