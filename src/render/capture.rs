//! The live desktop behind our windows, through DXGI output duplication. Runs on its own thread, asleep while the
//! desktop does not change.
//!
//! It shares the Direct3D device with the drawing: one of its own costs 13 to 20 MB. Waiting for the next frame or for a
//! read-back would lock the device, for up to half a second, and the drawing must never wait for that. So it never waits in
//! there: it asks for a frame that is ready now, and sleeps outside, see `WAIT` and `settle`. Nor may it touch the state of
//! the context: copies and mip chains only.

use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::*;

use crate::system::screenshot;

/// Posted to the bar when the backdrop changed.
pub const WM_BACKDROP: u32 = WM_APP + 1;
/// Backdrop refresh cap: ~60 fps whatever the monitor's rate.
const FRAME: Duration = Duration::from_millis(16);
/// The same while nothing on screen shows the picture, see `Wanted::slow`.
const SLOW: Duration = Duration::from_millis(100);
/// And while things move elsewhere on the screen only, for `CALM` already.
const ELSEWHERE: Duration = Duration::from_millis(50);
const CALM: Duration = Duration::from_secs(1);
/// Without a new frame for so long, only a new duplication hands one out.
const WAIT: Duration = Duration::from_millis(500);
/// Mip level read back to tell whether the backdrop really changed: 1/64 of the pixels, a few KB.
const SIG_MIP: u32 = 3;
/// How far above their lower edge windows are asked for their colour: clear of their border line.
const ABOVE_EDGE: i32 = 4;

#[derive(Clone)]
pub struct Bg {
    /// Half size: the glass blurs it anyway, and it is a quarter of the memory and work.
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
    /// Screen row at which large windows end: their colour just above it goes to `Shared::tone`.
    pub edge: Option<i32>,
    /// Nothing shows the picture: leave it as it is, and look at `edge` only, now and then.
    pub slow: bool,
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
    /// The colour most of the row above `Wanted::edge` has, RGB.
    pub tone: Mutex<Option<[u8; 3]>>,
}

pub struct Capture {
    pub dev: ID3D11Device,
    pub ctx: ID3D11DeviceContext,
    pub output: IDXGIOutput1,
    pub shared: Arc<Shared>,
    pub notify: isize,
    pub still: bool,
    /// An event for `settle`, closed by `run`.
    pub ready: isize,
}

/// Sleeps 2 ms. An ordinary sleep that short takes 15 ms, and the glass would see something new half as often.
struct Nap(HANDLE);

impl Nap {
    fn new() -> Option<Nap> {
        unsafe { CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0) }.ok().map(Nap)
    }

    /// Returns whether it did.
    fn sleep(&self) -> bool {
        // In units of 100 ns, negative: from now.
        unsafe { SetWaitableTimer(self.0, &-20_000, 0, None, None, false).is_ok() && WaitForSingleObject(self.0, 100) == WAIT_OBJECT_0 }
    }
}

impl Drop for Nap {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

impl Capture {
    pub fn run(self) {
        let nap = Nap::new();
        let mut dup: Option<IDXGIOutputDuplication> = None;
        let mut rect = RECT::default();
        let mut meta = Vec::new();
        let mut held = false;
        let mut fresh = false; // a frame of the current rect was copied
        let mut sig = Vec::new();
        let mut edge = None;
        let mut row = None;
        let mut done = false; // the one picture of `still` is taken: from then on only the edge matters
        let mut slow = false;
        let mut moved = Instant::now(); // when the picture last changed
        let mut since = Instant::now(); // when the last frame came
        let at = unsafe { self.output.GetDesc() }.map(|d| d.DesktopCoordinates).unwrap_or_default();
        loop {
            {
                let mut w = self.shared.wanted.lock().unwrap();
                while !w.stop && (w.paused || w.rect == RECT::default() || done && w.edge.is_none()) {
                    dup = None;
                    w = self.shared.wake.wait(w).unwrap();
                }
                if w.stop {
                    let _ = unsafe { CloseHandle(HANDLE(self.ready as _)) };
                    return;
                }
                let again = std::mem::take(&mut w.again);
                (rect, edge, fresh) = (w.rect, w.edge, fresh && w.rect == rect && w.edge == edge && !again && (w.slow || !slow));
                slow = w.slow;
            }
            let Some(d) = &dup else {
                held = false;
                fresh = false;
                // On a screen that stands upright the picture comes lying down: there the glass does without.
                let upright = |d: &IDXGIOutputDuplication| unsafe { d.GetDesc() }.Rotation.0 <= DXGI_MODE_ROTATION_IDENTITY.0;
                dup = unsafe { self.output.DuplicateOutput(&self.dev) }.ok().filter(upright);
                since = Instant::now();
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
                d.AcquireNextFrame(0, &mut info, &mut res)
            };
            match got {
                Ok(()) => (held, since) = (true, Instant::now()),
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                    if !fresh && since.elapsed() > WAIT {
                        dup = None;
                    }
                    // While things move the next picture is a few milliseconds away.
                    let soon = !fresh || !slow && moved.elapsed() <= CALM;
                    if !soon || !nap.as_ref().is_some_and(Nap::sleep) {
                        self.rest(pause(slow, moved), rect, edge, slow);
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
            {
                let w = self.shared.wanted.lock().unwrap();
                (rect, edge, fresh) = (w.rect, w.edge, fresh && w.rect == rect && w.edge == edge && (w.slow || !slow));
                slow = w.slow;
            }
            let o = at;
            let line = edge.map_or(RECT::default(), |y| RECT { left: 0, top: y - o.top - ABOVE_EDGE, right: i32::MAX, bottom: y - o.top - ABOVE_EDGE + 1 });
            let blind = done || slow;
            let here = RECT { left: rect.left - o.left, top: rect.top - o.top, right: rect.right - o.left, bottom: rect.bottom - o.top };
            let areas = [if blind { line } else { here }, line];
            // The first frame of a duplication can be an empty one, with no present time.
            if info.LastPresentTime != 0 && !screenshot::seen() && (!fresh || touches(d, &info, &mut meta, &areas)) {
                let Some(frame) = res.and_then(|r| r.cast::<ID3D11Texture2D>().ok()) else { continue };
                if let Some(tone) = edge.and_then(|y| self.tone(&frame, &mut row, y).ok())
                    && self.shared.tone.lock().unwrap().replace(tone) != Some(tone)
                {
                    self.post();
                }
                if blind {
                    fresh = true;
                } else
                // Our own Present marks the bar's area dirty too, even though the bar is not in the picture:
                // without comparing, every frame drawn would ask for the next one, forever.
                if let Ok((new, bg)) = self.copy(&frame, rect) {
                    let changed = if fresh { difference(&sig, &new, &rect) } else { Some(rect) };
                    sig = new;
                    fresh = true;
                    if let Some(r) = changed {
                        moved = Instant::now();
                        self.publish(bg, r);
                    }
                    done = self.still;
                }
            }
            self.rest(pause(slow, moved), rect, edge, slow);
        }
    }

    /// Sleep for `time`, or until something other than this is wanted.
    fn rest(&self, time: Duration, rect: RECT, edge: Option<i32>, slow: bool) {
        let w = self.shared.wanted.lock().unwrap();
        drop(self.shared.wake.wait_timeout_while(w, time, |w| w.rect == rect && w.edge == edge && w.slow == slow && !w.again && !w.paused && !w.stop));
    }

    fn publish(&self, bg: Bg, changed: RECT) {
        *self.shared.bg.lock().unwrap() = Some(bg);
        {
            let mut all = self.shared.changed.lock().unwrap();
            *all = if *all == RECT::default() { changed } else { union(*all, changed) };
        }
        self.post();
    }

    fn post(&self) {
        if !self.shared.posted.swap(true, SeqCst) {
            let _ = unsafe { PostMessageW(Some(HWND(self.notify as _)), WM_BACKDROP, WPARAM(0), LPARAM(0)) };
        }
    }

    /// Sleep until the GPU has done what it was told. `Map` waits for that too, but some drivers do so by spinning: on an
    /// RTX 3060 6 ms of a whole core for every frame.
    fn settle(&self) {
        unsafe {
            let ready = HANDLE(self.ready as _);
            if self.dev.cast::<IDXGIDevice2>().is_ok_and(|d| d.EnqueueSetEvent(ready).is_ok()) {
                WaitForSingleObject(ready, 100);
            }
        }
    }

    /// The colour of the picture `src` just above screen row `y`. `row`: kept from call to call.
    fn tone(&self, src: &ID3D11Texture2D, row: &mut Option<ID3D11Texture2D>, y: i32) -> Result<[u8; 3]> {
        unsafe {
            let o = self.output.GetDesc()?.DesktopCoordinates;
            let (width, at) = ((o.right - o.left) as u32, (y - ABOVE_EDGE - o.top).max(0) as u32);
            if row.is_none() {
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: width,
                    Height: 1,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_STAGING,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    ..Default::default()
                };
                self.dev.CreateTexture2D(&desc, None, Some(row))?;
            }
            let Some(row) = row else { return Err(E_FAIL.into()) };
            self.ctx.CopySubresourceRegion(&*row, 0, 0, 0, 0, src, 0, Some(&D3D11_BOX { left: 0, top: at, right: width, bottom: at + 1, front: 0, back: 1 }));
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.settle();
            self.ctx.Map(&*row, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            let tone = most(std::slice::from_raw_parts(map.pData as *const u8, width as usize * 4));
            self.ctx.Unmap(&*row, 0);
            Ok(tone)
        }
    }

    /// Copy `rect` into the backdrop texture; returns its small signature image, and what to publish if that is new.
    fn copy(&self, src: &ID3D11Texture2D, rect: RECT) -> Result<(Vec<u8>, Bg)> {
        unsafe {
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
                    let shared = D3D11_TEXTURE2D_DESC { Width: (desc.Width / 2).max(1), Height: (desc.Height / 2).max(1), MipLevels: 1, MiscFlags: 0, ..desc };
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
            self.ctx.CopySubresourceRegion(&bg.mips, 0, 0, 0, 0, src, 0, Some(&b));
            self.ctx.GenerateMips(&bg.srv);
            self.ctx.CopySubresourceRegion(&bg.tex, 0, 0, 0, 0, &bg.mips, 1, None);
            self.ctx.CopySubresourceRegion(&bg.sig, 0, 0, 0, 0, &bg.mips, SIG_MIP, None);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.settle();
            // Only once the GPU is done, so `tex` is complete too before anyone is told about it.
            self.ctx.Map(&bg.sig, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            let (w, h) = (((rect.right - rect.left) >> SIG_MIP).max(1) as usize, ((rect.bottom - rect.top) >> SIG_MIP).max(1) as usize);
            let sig = (0..h).flat_map(|y| std::slice::from_raw_parts((map.pData as *const u8).add(y * map.RowPitch as usize), w * 4)).copied().collect();
            self.ctx.Unmap(&bg.sig, 0);
            Ok((sig, bg))
        }
    }
}

/// How long to sleep between two looks, `moved` being when the picture last changed.
fn pause(slow: bool, moved: Instant) -> Duration {
    match slow {
        true => SLOW,
        false if moved.elapsed() > CALM => ELSEWHERE,
        false => FRAME,
    }
}

/// The most frequent colour of BGRA pixels, as RGB. Not the average: under a dark page with a bright picture in it, that
/// would be a grey found nowhere.
fn most(px: &[u8]) -> [u8; 3] {
    // Similar colours count as one: 16 steps per channel. Each has its count, then the sums of its channels.
    let mut all = vec![[0u32; 4]; 1 << 12];
    for p in px.chunks_exact(4) {
        let c = &mut all[(p[2] as usize >> 4) << 8 | (p[1] as usize >> 4) << 4 | p[0] as usize >> 4];
        *c = [c[0] + 1, c[1] + p[2] as u32, c[2] + p[1] as u32, c[3] + p[0] as u32];
    }
    let [n, r, g, b] = all.into_iter().max_by_key(|c| c[0]).unwrap_or_default();
    [r, g, b].map(|v| (v / n.max(1)) as u8)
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

/// Did this frame change anything inside `areas`? (All of them relative to the output.)
fn touches(d: &IDXGIOutputDuplication, info: &DXGI_OUTDUPL_FRAME_INFO, buf: &mut Vec<RECT>, areas: &[RECT]) -> bool {
    let hit = |r: &RECT| areas.iter().any(|a| r.left < a.right && r.right > a.left && r.top < a.bottom && r.bottom > a.top);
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
    fn the_page_gives_the_tone_not_the_picture_in_it() {
        let row: Vec<u8> = (0..100).flat_map(|x| if (30..70).contains(&x) { [255, 255, 255 - x, 255] } else { [38, 37, 36, 255] }).collect();
        assert_eq!(most(&row), [36, 37, 38]);
        assert_eq!(most(&[]), [0; 3]);
    }

    #[test]
    fn naps_are_short() {
        let nap = Nap::new().unwrap();
        let t = Instant::now();
        assert!((0..20).all(|_| nap.sleep()));
        assert!(t.elapsed() < Duration::from_millis(200), "{:?} for 20", t.elapsed());
    }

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
