//! Files and folders by name while somebody types in the Start panel. A thread that lives as long as the panel asks the
//! index of Windows Search, which answers in some 10 to 40 ms, always for what was typed last: questions that came in
//! between are dropped, and one being answered is given up for a newer one.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use super::icons::{ALONE, Icons, tidy_memory};
use super::index::{Index, own, scopes_of_others};
use super::start::{Entry, rank, words};
use super::tray::Image;

/// There are new results, or icons for them.
pub const WM_FOUND: u32 = WM_APP + 14;

/// So many pictures and other files are shown for one search,
pub const PICTURES: usize = 18;
pub const OTHERS: usize = 15;
/// chosen from so many of the latest,
const CHOICE: usize = 60;
/// after looking at no more than these.
const LOOK: usize = 400;

/// What was asked, and what there is.
#[derive(Clone, Default)]
pub struct Found {
    pub query: String,
    pub files: Vec<Arc<Entry>>,
}

/// By size and `kind`, kept: there are only so many, and the next search has them at once.
static KINDS: Mutex<BTreeMap<(i32, String), Option<Image>>> = Mutex::new(BTreeMap::new());

static FOUND: Mutex<Option<Found>> = Mutex::new(None);

/// The latest results. They can be those of an earlier question.
pub fn found() -> Found {
    FOUND.lock().unwrap().clone().unwrap_or_default()
}

/// The threads end with this.
pub struct Finder {
    names: Sender<String>,
    pictures: Sender<Vec<Arc<Entry>>>,
}

impl Finder {
    /// `px`: size of the icons. `picture`: of the pictures.
    pub fn new(bar: HWND, px: i32, picture: i32) -> Finder {
        *FOUND.lock().unwrap() = None;
        let (names, asked) = channel();
        let (pictures, wanted) = channel();
        let bar = bar.0 as isize;
        let tell = move || drop(unsafe { PostMessageW(Some(HWND(bar as _)), WM_FOUND, WPARAM(0), LPARAM(0)) });
        // Apart from the names: a single video can take seconds.
        std::thread::spawn(move || show(wanted, picture, tell));
        std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            work(asked, px, tell);
            CoUninitialize();
            tidy_memory();
        });
        Finder { names, pictures }
    }

    pub fn ask(&self, query: &str) {
        let _ = self.names.send(query.into());
    }

    /// These are in sight: get their pictures (a large icon, for those that are none), and no longer those asked for before.
    pub fn show(&self, files: Vec<Arc<Entry>>) {
        let _ = self.pictures.send(files);
    }
}

impl Drop for Finder {
    fn drop(&mut self) {
        // With all their pictures.
        *FOUND.lock().unwrap() = None;
    }
}

/// Files that are easier to tell by what is in them than by their name.
pub fn is_picture(path: &str) -> bool {
    let ext = path.rsplit('.').next().unwrap_or_default().to_lowercase();
    is_video(path) || ["png", "jpg", "jpeg", "jfif", "webp", "gif", "bmp", "tif", "tiff", "heic", "avif", "psd", "ai", "pdf"].contains(&ext.as_str())
}

pub fn is_video(path: &str) -> bool {
    let ext = path.rsplit('.').next().unwrap_or_default().to_lowercase();
    ["mp4", "mov", "m4v", "mkv", "avi", "webm", "wmv"].contains(&ext.as_str())
}

fn show(wanted: Receiver<Vec<Arc<Entry>>>, px: i32, tell: impl Fn()) {
    let mut icons = Icons::new(px, false);
    let mut next = None;
    loop {
        let files = match next.take().map_or_else(|| wanted.recv_timeout(Duration::from_secs(2)), Ok) {
            Ok(files) => files,
            // Nobody is typing now.
            Err(RecvTimeoutError::Timeout) => {
                icons.rest();
                match wanted.recv() {
                    Ok(files) => files,
                    Err(_) => return,
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let mut told = Instant::now();
        let mut news = false;
        for e in files.iter().filter(|e| e.picture.get().is_none()) {
            next = wanted.try_iter().last();
            if next.is_some() {
                break;
            }
            let _ = e.picture.set(if is_picture(&e.launch) { icons.picture(&e.launch) } else {
                // One of these comes alone: the shell needs much memory for a large icon, so not a moment longer than that.
                let _alone = ALONE.lock().unwrap();
                let icon = icons.read(&e.launch);
                icons.rest();
                icon
            });
            news = true;
            // Several at a time: each time the panel is drawn anew.
            if told.elapsed() > Duration::from_millis(40) {
                tell();
                (told, news) = (Instant::now(), false);
            }
        }
        if news {
            tell();
        }
    }
}

fn work(asked: Receiver<String>, px: i32, tell: impl Fn()) {
    // Without Windows Search nothing is found, as in Windows' own Start.
    let index = Index::open().ok();
    let mut icons = Icons::new(px, false);
    let home = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default());
    let not = scopes_of_others(&home);
    // Those found again keep their pictures.
    let mut last: Vec<Arc<Entry>> = vec![];
    let mut next = None;
    while let Some(mut query) = next.take().or_else(|| asked.recv().ok()) {
        let mut newer = || {
            next = asked.try_iter().last().or(next.take());
            next.is_some()
        };
        if newer() {
            continue;
        }
        let mut files: Vec<Arc<Entry>> = vec![];
        for sql in questions(&query, &not) {
            if newer() || files.len() >= PICTURES + OTHERS {
                break;
            }
            let mut more: Vec<Arc<Entry>> = vec![];
            let mut seen = 0;
            let _ = index.as_ref().map(|i| {
                i.paths(&sql, |path| {
                    seen += 1;
                    if let Some(e) = entry(&path, &home).filter(|e| rank(&e.name, &query).is_some() && !files.iter().any(|f| f.launch == e.launch)) {
                        more.push(last.iter().find(|l| l.launch == e.launch).cloned().unwrap_or_else(|| Arc::new(e)));
                    }
                    more.len() < CHOICE && seen < LOOK && !newer()
                })
            });
            // The latest come first among those that fit equally well.
            more.sort_by_cached_key(|e| rank(&e.name, &query));
            files.extend(more);
            let mut room = [OTHERS, PICTURES];
            files.retain(|e| {
                let left = &mut room[is_picture(&e.launch) as usize];
                let fits = *left > 0;
                *left -= fits as usize;
                fits
            });
            if !newer() {
                last = files.clone();
                *FOUND.lock().unwrap() = Some(Found { query: query.clone(), files: files.clone() });
                tell();
            }
        }
        if newer() {
            continue;
        }
        // Even for a question that made no sense to the index there is an answer.
        if files.is_empty() {
            *FOUND.lock().unwrap() = Some(Found { query: std::mem::take(&mut query), files });
            tell();
            continue;
        }
        for e in files.iter().filter(|e| e.icon.get().is_none()) {
            if newer() {
                break;
            }
            let _ = e.icon.set(match kind(Path::new(&e.launch)) {
                Some(kind) => KINDS.lock().unwrap().entry((px, kind)).or_insert_with(|| icons.read(&e.launch)).clone(),
                None => icons.read(&e.launch),
            });
        }
        tell();
        icons.rest();
    }
}

/// What to ask for `query`, the best first: words that begin so, which the index is made for and finds whatever the marks on
/// the letters; then such letters anywhere in the name.
fn questions(query: &str, not: &str) -> Vec<String> {
    let words = words(query);
    if words.is_empty() {
        return vec![];
    }
    let ask = |what: String| format!("SELECT System.ItemUrl FROM SystemIndex WHERE SCOPE='file:' AND {what}{not} ORDER BY System.DateModified DESC");
    let begin = words.iter().map(|w| format!("\"{w}*\"")).collect::<Vec<_>>().join(" AND ");
    let mut all = vec![ask(format!("CONTAINS(System.FileName, '{begin}')"))];
    // This one goes through all names: too slow for a letter or two, which would find nearly everything.
    if words.iter().all(|w| w.chars().count() >= 3) {
        all.push(ask(words.iter().map(|w| format!("System.FileName LIKE '%{w}%'")).collect::<Vec<_>>().join(" AND ")));
    }
    all
}

/// Unless nobody would look for it, or it is gone. Programs and shortcuts are found elsewhere.
fn entry(path: &Path, home: &Path) -> Option<Entry> {
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    if ["exe", "lnk", "dll", "ini", "tmp"].contains(&ext.as_str()) || !own(path, home) || !path.exists() {
        return None;
    }
    Some(Entry { name: path.file_name()?.to_str()?.into(), launch: path.to_str()?.into(), ..Default::default() })
}

/// Files with the same share one icon. `None`: it has its own.
fn kind(path: &Path) -> Option<String> {
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    match ext.as_str() {
        "ico" | "url" | "cur" | "scr" => None,
        _ if path.is_dir() => Some("\\".into()),
        _ => Some(ext),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_index_is_asked() {
        let q = questions("Báo cáo", " AND x");
        assert!(q[0].contains(r#"CONTAINS(System.FileName, '"Báo*" AND "cáo*"') AND x ORDER"#), "{}", q[0]);
        assert!(q[1].contains("LIKE '%Báo%' AND System.FileName LIKE '%cáo%'"));
        assert_eq!(questions("ab", "").len(), 1);
        assert!(questions(" '\"*", "").is_empty());
        assert!(!questions("a'b\"); DROP%", "")[0].contains("a'b"), "nothing typed can end the text");
    }

    #[test]
    fn what_is_shown_as_a_picture() {
        assert!(is_picture(r"C:\x\Logo.PNG") && is_picture(r"C:\x\a.b.mp4") && is_picture(r"C:\x\in.pdf"));
        assert!(!is_picture(r"C:\x\png") && !is_picture(r"C:\x.png\notes.txt") && !is_picture(r"C:\x\a.docx"));
    }

    #[test]
    fn same_icon_for_the_same_kind() {
        assert_eq!(kind(Path::new(r"C:\x\a.PDF")), kind(Path::new(r"C:\y\b.pdf")));
        assert_eq!(kind(Path::new(r"C:\x\a.ico")), None);
    }

    /// Run by hand, on a PC with Windows Search: `cargo test --release -- --ignored --nocapture finding`.
    #[test]
    #[ignore]
    fn finding_files_on_this_pc() {
        let finder = Finder::new(HWND::default(), 36, 100);
        std::thread::sleep(Duration::from_millis(300));
        let wait = |q: &str| {
            let t = Instant::now();
            while found().query != q {
                std::thread::sleep(Duration::from_micros(200));
                assert!(t.elapsed().as_secs() < 5);
            }
            t.elapsed()
        };
        for q in ["b", "ba", "bao", "bao cao", "duong", "dự án", "setup", "zzqx", "a", "png", "Báo cáo tik"] {
            finder.ask(q);
            let first = wait(q);
            std::thread::sleep(Duration::from_millis(250));
            println!("{q:12} {first:>10.1?}  {} files, {} with icons", found().files.len(), found().files.iter().filter(|f| matches!(f.icon.get(), Some(Some(_)))).count());
        }
        // Eleven keys 30 ms apart, faster than anybody types.
        let mut typed = String::new();
        for c in "bao cao tik".chars() {
            typed.push(c);
            finder.ask(&typed);
            std::thread::sleep(Duration::from_millis(30));
        }
        println!("after the last key {:?}", wait(&typed));
    }
}
