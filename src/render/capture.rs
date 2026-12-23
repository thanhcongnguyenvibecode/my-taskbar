//! The live desktop behind our windows, through DXGI output duplication. Runs on its own thread, asleep while the
//! desktop does not change.
//!
//! It has a Direct3D device of its own: waiting for the next frame and reading back lock the device they run on, for up
//! to half a second, and the drawing must never wait for that. Pictures go over in a shared texture.

use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::*;

use super::gpu::release_unused;
use crate::system::screenshot;

/// Posted to the bar when the backdrop changed.
pub const WM_BACKDROP: u32 = WM_APP + 1;
/// Backdrop refresh cap: ~60 fps whatever the monitor's rate.
const FRAME: Duration = Duration::from_millis(16);
/// Mip level read back to tell whether the backdrop really changed: 1/64 of the pixels, a few KB.
const SIG_MIP: u32 = 3;

#[derive(Clone)]
pub struct Bg {
    /// Half size, openable by other devices: the glass blurs it anyway, and it is a quarter of the memory and work.
    pub tex: ID3D11Texture2D,
    pub rect: RECT,
    /// Counts the different pictures copied into `tex`.
    pub version: u64,
    /// The full one with a mip chain, whose level `SIG_MIP` is read back through `sig`.
    mips: ID3D11Texture2D,
    srv: ID3D11ShaderResourceView,
    sig: ID3D11Texture2D,
}

#[derive(Default)]
pub struct Wanted {
    pub rect: RECT,
    pub paused: bool,
    pub stop: bool,
    /// Look even if nothing changed.
    pub again: bool,
}

/// State shared with the capture thread.
#[derive(Default)]
pub struct Shared {
    pub wanted: Mutex<Wanted>,
    pub wake: Condvar,
    pub bg: Mutex<Option<Bg>>,
    pub posted: AtomicBool,
    /// Where the picture changed since somebody asked, on the screen.
    pub changed: Mutex<RECT>,
}

pub struct Capture {
    pub dev: ID3D11Device,
    pub ctx: ID3D11DeviceContext,
    pub output: IDXGIOutput1,
    pub shared: Arc<Shared>,
    pub notify: isize,
    pub still: bool,
}

impl Capture {
    pub fn run(self) {
        let mut dup: Option<IDXGIOutputDuplication> = None;
        let mut rect = RECT::default();
        let mut meta = Vec::new();
        let mut held = false;
        let mut fresh = false; // a frame of the current rect was copied
        let mut sig = Vec::new();
        loop {
            {
                let mut w = self.shared.wanted.lock().unwrap();
                while !w.stop && (w.paused || w.rect == RECT::default()) {
                    dup = None;
                    w = self.shared.wake.wait(w).unwrap();
                }
                if w.stop {
                    return;
                }
                let again = std::mem::take(&mut w.again);
                (rect, fresh) = (w.rect, fresh && w.rect == rect && !again);
            }
            let Some(d) = &dup else {
                held = false;
                fresh = false;
                dup = unsafe { self.output.DuplicateOutput(&self.dev) }.ok();
                if dup.is_none() {
                    // Secure desktop, mode change or no duplication here: the glass keeps its last image.
                    std::thread::sleep(Duration::from_secs(1));
                }
                continue;
            };
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut res = None;
            // Hold each frame until just before the next: DWM then batches updates instead of copying each one.
            let got = unsafe {
                if std::mem::take(&mut held) {
                    let _ = d.ReleaseFrame();
                }
                d.AcquireNextFrame(500, &mut info, &mut res)
            };
            match got {
                Ok(()) => held = true,
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                    if !fresh {
                        // Only a new duplication hands out an image while the desktop does not change.
                        dup = None;
                    }
                    continue;
                }
                Err(_) => {
                    dup = None;
                    std::thread::sleep(Duration::from_millis(250));
                    continue;
                }
            }
            // Something else may have been asked for while waiting. Every frame holds the whole screen, so this one will do.
            let now = self.shared.wanted.lock().unwrap().rect;
            (rect, fresh) = (now, fresh && now == rect);
            // The first frame of a duplication can be an empty one, with no present time.
            if info.LastPresentTime != 0 && !screenshot::seen() && (!fresh || touches(d, &info, &mut meta, &rect)) {
                // Our own Present marks the bar's area dirty too, even though the bar is not in the picture:
                // without comparing, every frame drawn would ask for the next one, forever.
                if let Ok((new, bg)) = self.copy(res.unwrap(), rect) {
                    let changed = if fresh { difference(&sig, &new, &rect) } else { Some(rect) };
                    sig = new;
                    fresh = true;
                    if let Some(r) = changed {
                        self.publish(bg, r);
                    }
                    if self.still {
                        return;
                    }
                }
            }
            // A new wish cuts the pause short.
            let w = self.shared.wanted.lock().unwrap();
            drop(self.shared.wake.wait_timeout_while(w, FRAME, |w| w.rect == rect && !w.paused && !w.stop));
        }
    }

    fn publish(&self, bg: Bg, changed: RECT) {
        let new = bg.version == 1;
        let old = self.shared.bg.lock().unwrap().replace(bg);
        if new && old.is_some() {
            drop(old);
            release_unused(&self.dev, &self.ctx);
        }
        {
            let mut all = self.shared.changed.lock().unwrap();
            *all = if *all == RECT::default() { changed } else { union(*all, changed) };
        }
        if !self.shared.posted.swap(true, SeqCst) {
            let _ = unsafe { PostMessageW(Some(HWND(self.notify as _)), WM_BACKDROP, WPARAM(0), LPARAM(0)) };
        }
    }

    /// Copy `rect` into the backdrop texture; returns its small signature image, and what to publish if that is new.
    fn copy(&self, res: IDXGIResource, rect: RECT) -> Result<(Vec<u8>, Bg)> {
        unsafe {
            let src: ID3D11Texture2D = res.cast()?;
            let current = self.shared.bg.lock().unwrap().clone().filter(|b| b.rect == rect);
            let bg = match current {
                Some(b) => Bg { version: b.version + 1, ..b },
                None => {
                    let (mut tex, mut mips, mut srv, mut sig) = (None, None, None, None);
                    let desc = D3D11_TEXTURE2D_DESC {
                        Width: (rect.right - rect.left) as u32,
                        Height: (rect.bottom - rect.top) as u32,
                        MipLevels: SIG_MIP + 1,
                        ArraySize: 1,
                        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                        BindFlags: (D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET).0 as u32,
                        MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
                        ..Default::default()
                    };
                    let small = D3D11_TEXTURE2D_DESC {
                        Width: (desc.Width >> SIG_MIP).max(1),
                        Height: (desc.Height >> SIG_MIP).max(1),
                        MipLevels: 1,
                        Usage: D3D11_USAGE_STAGING,
                        BindFlags: 0,
                        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                        MiscFlags: 0,
                        ..desc
                    };
                    let shared = D3D11_TEXTURE2D_DESC { Width: (desc.Width / 2).max(1), Height: (desc.Height / 2).max(1), MipLevels: 1, MiscFlags: D3D11_RESOURCE_MISC_SHARED.0 as u32, ..desc };
                    self.dev.CreateTexture2D(&desc, None, Some(&mut mips))?;
                    self.dev.CreateTexture2D(&shared, None, Some(&mut tex))?;
                    self.dev.CreateTexture2D(&small, None, Some(&mut sig))?;
                    let mips = mips.unwrap();
                    self.dev.CreateShaderResourceView(&mips, None, Some(&mut srv))?;
                    Bg { tex: tex.unwrap(), rect, version: 1, mips, srv: srv.unwrap(), sig: sig.unwrap() }
                }
            };
            let o = self.output.GetDesc()?.DesktopCoordinates;
            let b = D3D11_BOX { left: (rect.left - o.left) as u32, top: (rect.top - o.top) as u32, right: (rect.right - o.left) as u32, bottom: (rect.bottom - o.top) as u32, front: 0, back: 1 };
            self.ctx.CopySubresourceRegion(&bg.mips, 0, 0, 0, 0, &src, 0, Some(&b));
            self.ctx.GenerateMips(&bg.srv);
            self.ctx.CopySubresourceRegion(&bg.tex, 0, 0, 0, 0, &bg.mips, 1, None);
            self.ctx.CopySubresourceRegion(&bg.sig, 0, 0, 0, 0, &bg.mips, SIG_MIP, None);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            // Waits for the GPU, so `tex` is complete too before anyone is told about it.
            self.ctx.Map(&bg.sig, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            let (w, h) = (((rect.right - rect.left) >> SIG_MIP).max(1) as usize, ((rect.bottom - rect.top) >> SIG_MIP).max(1) as usize);
            let sig = (0..h).flat_map(|y| std::slice::from_raw_parts((map.pData as *const u8).add(y * map.RowPitch as usize), w * 4)).copied().collect();
            self.ctx.Unmap(&bg.sig, 0);
            Ok((sig, bg))
        }
    }
}

pub fn union(a: RECT, b: RECT) -> RECT {
    RECT { left: a.left.min(b.left), top: a.top.min(b.top), right: a.right.max(b.right), bottom: a.bottom.max(b.bottom) }
}

/// The part of the screen in which two signature images of `rect` differ.
fn difference(a: &[u8], b: &[u8], rect: &RECT) -> Option<RECT> {
    let row = ((rect.right - rect.left) >> SIG_MIP).max(1) as usize * 4;
    let mut out: Option<RECT> = None;
    for (y, (a, b)) in a.chunks(row).zip(b.chunks(row)).enumerate().filter(|(_, (a, b))| a != b) {
        let first = a.iter().zip(b).position(|(a, b)| a != b).unwrap_or(0);
        let last = a.iter().zip(b).rposition(|(a, b)| a != b).unwrap_or(0);
        let px = |cell: usize| (cell as i32) << SIG_MIP;
        let r = RECT { left: rect.left + px(first / 4), top: rect.top + px(y), right: rect.left + px(last / 4 + 1), bottom: rect.top + px(y + 1) };
        out = Some(out.map_or(r, |o| union(o, r)));
    }
    out
}

/// Did this frame change anything inside `rect`? (Rects are relative to the output; ours starts at 0,0.)
fn touches(d: &IDXGIOutputDuplication, info: &DXGI_OUTDUPL_FRAME_INFO, buf: &mut Vec<RECT>, rect: &RECT) -> bool {
    let hit = |r: &RECT| r.left < rect.right && r.right > rect.left && r.top < rect.bottom && r.bottom > rect.top;
    let bytes = info.TotalMetadataBufferSize;
    if bytes == 0 {
        return false;
    }
    buf.resize(bytes as usize / size_of::<RECT>() + 1, RECT::default());
    let mut used = 0;
    unsafe {
        if d.GetFrameDirtyRects(bytes, buf.as_mut_ptr(), &mut used).is_err() || buf[..used as usize / size_of::<RECT>()].iter().any(hit) {
            return true;
        }
        let moves = buf.as_mut_ptr() as *mut DXGI_OUTDUPL_MOVE_RECT;
        d.GetFrameMoveRects(bytes, moves, &mut used).is_err()
            || std::slice::from_raw_parts(moves, used as usize / size_of::<DXGI_OUTDUPL_MOVE_RECT>()).iter().any(|m| hit(&m.DestinationRect))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn difference_is_placed_on_the_screen() {
        // 4 x 3 cells of 8 px.
        let rect = RECT { left: 100, top: 50, right: 132, bottom: 74 };
        let a = vec![0u8; 4 * 3 * 4];
        assert_eq!(difference(&a, &a, &rect), None);
        let mut b = a.clone();
        b[4 + 2] = 1; // row 0, cell 1
        b[2 * 16 + 8] = 1; // row 2, cell 2
        assert_eq!(difference(&a, &b, &rect), Some(RECT { left: 108, top: 50, right: 124, bottom: 74 }));
    }
}
