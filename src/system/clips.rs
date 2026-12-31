//! What was copied lately: the clipboard history Windows keeps, the same as its own Windows+V shows. Read by a thread when
//! the panel opens and forgotten when it closes: there can be anything in it.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use windows::ApplicationModel::DataTransfer::{Clipboard, ClipboardHistoryItem, ClipboardHistoryItemsResultStatus, DataPackageView, StandardDataFormats};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::WinRT::CreateStreamOverRandomAccessStream;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::*;

use super::apps::pixels;
use super::icons::tidy_memory;
use super::tray::Image;

/// Posted to the bar when `board` changed.
pub const WM_CLIPS: u32 = WM_APP + 17;
/// No more of a text than this is kept: enough to show, and to search in.
const LETTERS: usize = 2000;

pub enum Kind {
    Text(String),
    /// Unset: not read yet. `None`: not a picture we can read.
    Picture(OnceLock<Option<Image>>),
    Files(String),
}

pub struct Clip {
    pub item: ClipboardHistoryItem,
    pub kind: Kind,
    pub at: Option<SystemTime>,
}

#[derive(Clone, Default)]
pub struct Board {
    pub clips: Vec<Arc<Clip>>,
    /// Has been read.
    pub known: bool,
    /// The user has Windows keep a history.
    pub on: bool,
}

static BOARD: Mutex<Option<Board>> = Mutex::new(None);
/// Counts openings, so that what a thread still reads for an earlier one is dropped.
static OPENED: AtomicU32 = AtomicU32::new(0);
static POSTED: AtomicBool = AtomicBool::new(false);

pub fn board() -> Board {
    POSTED.store(false, SeqCst);
    BOARD.lock().unwrap().clone().unwrap_or_default()
}

/// All is forgotten with this.
pub struct Reader;

impl Drop for Reader {
    fn drop(&mut self) {
        OPENED.fetch_add(1, SeqCst);
        *BOARD.lock().unwrap() = None;
    }
}

impl Reader {
    /// `room`: the most a picture may measure.
    pub fn start(bar: HWND, room: (u32, u32)) -> Reader {
        let turn = OPENED.fetch_add(1, SeqCst) + 1;
        *BOARD.lock().unwrap() = None;
        let bar = bar.0 as isize;
        std::thread::spawn(move || {
            let current = || OPENED.load(SeqCst) == turn;
            let tell = || {
                if !POSTED.swap(true, SeqCst) {
                    let _ = unsafe { PostMessageW(Some(HWND(bar as _)), WM_CLIPS, WPARAM(0), LPARAM(0)) };
                }
            };
            unsafe {
                // The clipboard is not to be had from another kind of thread.
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let on = Clipboard::IsHistoryEnabled().unwrap_or(false);
                let clips = if on { read().unwrap_or_default() } else { vec![] };
                {
                    let mut board = BOARD.lock().unwrap();
                    if current() {
                        *board = Some(Board { clips: clips.clone(), known: true, on });
                    }
                }
                POSTED.store(false, SeqCst);
                tell();
                for c in &clips {
                    if !current() {
                        break;
                    }
                    if let Kind::Picture(p) = &c.kind {
                        let _ = p.set(c.item.Content().and_then(|v| picture(&v, room)).ok());
                        tell();
                    }
                }
                drop(clips);
                CoUninitialize();
            }
            tidy_memory();
        });
        Reader
    }
}

fn read() -> Result<Vec<Arc<Clip>>> {
    let r = Clipboard::GetHistoryItemsAsync()?.join()?;
    if r.Status()? != ClipboardHistoryItemsResultStatus::Success {
        return Ok(vec![]);
    }
    Ok(r.Items()?.into_iter().filter_map(|item| {
        let v = item.Content().ok()?;
        let has = |f: Result<HSTRING>| f.and_then(|f| v.Contains(&f)).unwrap_or(false);
        let kind = if has(StandardDataFormats::Text()) {
            let t = v.GetTextAsync().and_then(|t| t.join()).ok()?;
            Kind::Text(t.to_string().trim().chars().take(LETTERS).collect())
        } else if has(StandardDataFormats::Bitmap()) {
            Kind::Picture(OnceLock::new())
        } else if has(StandardDataFormats::StorageItems()) {
            let names: Vec<String> = v.GetStorageItemsAsync().and_then(|s| s.join()).map(|s| s.into_iter().filter_map(|i| Some(i.Name().ok()?.to_string())).collect()).unwrap_or_default();
            Kind::Files(names.join(", "))
        } else {
            return None;
        };
        if matches!(&kind, Kind::Text(t) if t.is_empty()) {
            return None;
        }
        // Since 1601, in tenths of a microsecond.
        let at = item.Timestamp().ok().and_then(|t| SystemTime::UNIX_EPOCH.checked_add(Duration::from_micros((t.UniversalTime / 10 - 11_644_473_600_000_000).max(0) as u64)));
        Some(Arc::new(Clip { item, kind, at }))
    }).collect())
}

/// Made smaller while it is read: a screenshot is some 15 MB otherwise.
fn picture(v: &DataPackageView, (w, h): (u32, u32)) -> Result<Image> {
    let stream = v.GetBitmapAsync()?.join()?.OpenReadAsync()?.join()?;
    unsafe {
        let stream: IStream = CreateStreamOverRandomAccessStream(&stream)?;
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let frame = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut fw, mut fh) = (0, 0);
        frame.GetSize(&mut fw, &mut fh)?;
        let k = (w as f32 / fw.max(1) as f32).min(h as f32 / fh.max(1) as f32).min(1.0);
        let px = |v: u32| ((v as f32 * k) as u32).max(1);
        let small = wic.CreateBitmapScaler()?;
        small.Initialize(&frame, px(fw), px(fh), WICBitmapInterpolationModeFant)?;
        let c = wic.CreateFormatConverter()?;
        c.Initialize(&small, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        pixels(&c.cast()?).ok_or_else(Error::empty)
    }
}

/// Do `f` on a thread the clipboard can be used from.
pub fn aside(f: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        f();
        CoUninitialize();
    });
}

/// Take `c` out of the history, for good.
pub fn remove(c: &Arc<Clip>) {
    if let Some(b) = &mut *BOARD.lock().unwrap() {
        b.clips.retain(|o| !Arc::ptr_eq(o, c));
    }
    let item = c.item.clone();
    aside(move || drop(Clipboard::DeleteItemFromHistory(&item)));
}

/// All but what is pinned in the panel of Windows.
pub fn clear() {
    if let Some(b) = &mut *BOARD.lock().unwrap() {
        b.clips.clear();
    }
    aside(|| drop(Clipboard::ClearHistory()));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `cargo test memory_of_clips -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn memory_of_clips() {
        use crate::render::gpu::Bench;
        println!("before {:.1} MB", Bench::memory());
        for turn in 0..3 {
            let r = Reader::start(HWND::default(), (300, 90));
            std::thread::sleep(Duration::from_millis(1500));
            println!("{turn}: open {:.1}", Bench::memory());
            drop(r);
            println!("{turn}: closed {:.1}", Bench::memory());
        }
    }

    /// Prints no contents, only how much there is.
    #[test]
    #[ignore]
    fn clips_here() {
        let t = std::time::Instant::now();
        let _r = Reader::start(HWND::default(), (300, 90));
        while !board().known {
            std::thread::sleep(Duration::from_millis(1));
        }
        let b = board();
        println!("on {}, {} clips in {:?}", b.on, b.clips.len(), t.elapsed());
        std::thread::sleep(Duration::from_millis(1500));
        for c in &b.clips {
            let what = match &c.kind {
                Kind::Text(t) => format!("text, {} letters", t.chars().count()),
                Kind::Picture(p) => format!("picture {:?}", p.get().map(|p| p.as_ref().map(|p| (p.w, p.h)))),
                Kind::Files(_) => "files".into(),
            };
            println!("{what}, {:?} ago", c.at.and_then(|a| a.elapsed().ok()));
        }
    }
}
