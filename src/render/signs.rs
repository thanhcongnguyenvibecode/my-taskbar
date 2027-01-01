//! The emoji as pictures, side by side in one. Direct2D needs over 100 MB to draw them all and keeps that for good, so a
//! helper process (`--signs <px>`) does it once and leaves them in
//! `%APPDATA%\my-taskbar`: some 2 MB, read when the panel opens.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::*;

use super::ui::rect;
use crate::system::apps::pixels;
use crate::system::icons::end_with_us;
use crate::system::tray::Image;

/// Posted to the bar when the pictures are made, or cannot be.
pub const WM_SIGNS: u32 = WM_APP + 18;
pub const FLAG: &str = "--signs";
/// So many in a row.
const ACROSS: usize = 32;

fn folder() -> PathBuf {
    if cfg!(test) { "target/test".into() } else { PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("my-taskbar") }
}

/// Another list, or another font after an update of Windows, needs new pictures.
fn file(signs: &[&str], px: u32) -> PathBuf {
    let mut h = DefaultHasher::new();
    signs.hash(&mut h);
    let font = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default()).join(r"Fonts\seguiemj.ttf");
    font.metadata().map(|m| (m.len(), m.modified().ok())).ok().hash(&mut h);
    folder().join(format!("emoji-{px}-{:016x}.bin", h.finish()))
}

/// The pictures of `signs`, each `px` wide and high, if they were made.
pub fn load(signs: &[&str], px: u32) -> Option<Image> {
    let (w, h) = size(signs.len(), px);
    let px = std::fs::read(file(signs, px)).ok()?;
    (px.len() == (w * h * 4) as usize).then_some(Image { w, h, px })
}

/// Have the pictures made, unless there are some. Takes two seconds, once.
pub fn prepare(bar: HWND, signs: &[&str], px: u32) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if cfg!(test) || file(signs, px).exists() || BUSY.swap(true, SeqCst) {
        return;
    }
    let bar = bar.0 as isize;
    std::thread::spawn(move || {
        let child = std::env::current_exe().and_then(|exe| Command::new(exe).args([FLAG, &px.to_string()]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn());
        if let Ok(mut child) = child {
            end_with_us(&child);
            let _ = child.wait();
        }
        BUSY.store(false, SeqCst);
        let _ = unsafe { PostMessageW(Some(HWND(bar as _)), WM_SIGNS, WPARAM(0), LPARAM(0)) };
    });
}

/// What the helper does.
pub fn make(signs: &[&str], px: u32) -> std::io::Result<()> {
    let image = draw(signs, px).map_err(std::io::Error::other)?;
    let file = file(signs, px);
    std::fs::create_dir_all(folder())?;
    // Those of the same size are of no use any more.
    for old in std::fs::read_dir(folder())?.flatten().filter(|f| f.file_name().to_string_lossy().starts_with(&format!("emoji-{px}-"))) {
        let _ = std::fs::remove_file(old.path());
    }
    // Never half of it under its name.
    let part = file.with_extension("part");
    std::fs::write(&part, image.px)?;
    std::fs::rename(part, file)
}

/// Where picture `i` is in the sheet.
pub fn place(i: usize, px: u32) -> D2D_RECT_F {
    let px = px as f32;
    rect((i % ACROSS) as f32 * px, (i / ACROSS) as f32 * px, px, px)
}

fn size(count: usize, px: u32) -> (u32, u32) {
    (ACROSS as u32 * px, count.div_ceil(ACROSS) as u32 * px)
}

/// Without a graphics card, which would need its driver. A few at a time: what Direct2D takes for them goes with its target.
fn draw(signs: &[&str], px: u32) -> Result<Image> {
    const FEW: usize = 24;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let (w, h) = size(signs.len(), px);
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let bitmap = wic.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnDemand)?;
        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        // Leaves a little room around each.
        let font = dw.CreateTextFormat(w!("Segoe UI Emoji"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, px as f32 * 0.68, w!("vi-vn"))?;
        font.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
        font.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        font.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        for (n, few) in signs.chunks(FEW).enumerate() {
            let f: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let c = f.CreateWicBitmapRenderTarget(&bitmap, &D2D1_RENDER_TARGET_PROPERTIES { dpiX: 96.0, dpiY: 96.0, ..Default::default() })?;
            let ink = c.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.5, g: 0.5, b: 0.5, a: 1.0 }, None)?;
            c.BeginDraw();
            for (i, s) in few.iter().enumerate() {
                let t: Vec<u16> = s.encode_utf16().collect();
                c.DrawText(&t, &font, &place(n * FEW + i, px), &ink, D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, DWRITE_MEASURING_MODE_NATURAL);
            }
            c.EndDraw(None, None)?;
        }
        pixels(&bitmap.cast()?).ok_or_else(Error::empty)
    }
}
