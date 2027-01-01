//! Direct3D 11 + DirectComposition renderer. Pixels of the live glass never leave the GPU:
//! duplicated desktop -> shared texture -> mip chain -> one pixel shader -> swap chain.
//! One `Gpu` serves every window; each window draws into its own `Surface`.

use std::cell::{Cell, RefCell};
use std::ops::Deref;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::CreateEventW;
use windows::core::*;

use super::capture::{Bg, Capture, Shared};
use super::tone::Tone;
use crate::system::print::Print;

/// Without the driver's own worker threads: they cost some 20 MB per device and one pass has nothing for them to do.
const FLAGS: D3D11_CREATE_DEVICE_FLAG = D3D11_CREATE_DEVICE_FLAG(D3D11_CREATE_DEVICE_BGRA_SUPPORT.0 | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS.0);

/// Shader constants, same layout as `cbuffer C`.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Glass {
    pub pill: [f32; 4],
    pub bg: [f32; 4],
    pub opt: [f32; 4],
    pub tint: [f32; 4],
    pub cur: [f32; 4],
    pub parts: [[f32; 4]; 4],
}

/// What draws. Bars on screens of the same adapter share one: each costs some 20 MB.
pub struct Device {
    adapter: LUID,
    pub d2d: ID2D1DeviceContext,
    pub brush: ID2D1SolidColorBrush,
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    factory: IDXGIFactory2,
    dcomp: IDCompositionDevice,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    genie: ID3D11PixelShader,
    cb: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    fine: ID3D11SamplerState,
    blend: ID3D11BlendState,
}

thread_local! {
    static DEVICES: RefCell<Vec<Weak<Device>>> = const { RefCell::new(vec![]) };
}

/// One screen: what draws there, and the picture of it.
pub struct Gpu {
    device: Rc<Device>,
    shared: Arc<Shared>,
    backdrop: RefCell<Option<Backdrop>>,
    /// Screen y from which the picture is plain, see `extend`.
    fold: Cell<Fold>,
    /// Version of the picture left behind by `slow`.
    stale: Cell<Option<u64>>,
}

type Fold = Option<(i32, Tone)>;

/// The captured picture on the drawing device, with the mip chain the blur needs.
struct Backdrop {
    of: Bg,
    opened: ID3D11Texture2D,
    tex: ID3D11Texture2D,
    srv: ID3D11ShaderResourceView,
    rtv: ID3D11RenderTargetView,
    fold: Fold,
}

/// What one window shows.
pub struct Surface {
    swap: IDXGISwapChain1,
    rtv: Option<ID3D11RenderTargetView>,
    target: Option<ID2D1Bitmap1>,
    size: (u32, u32),
    /// The glass drawn last: what it was made of, and the result once the same is asked for again. Contents that move
    /// over a resting desktop then cost one copy instead of the whole blur.
    made: Option<(Vec<Glass>, u64, Fold)>,
    kept: Option<ID3D11Texture2D>,
    visual: IDCompositionVisual,
    _target: IDCompositionTarget,
}

/// A still picture with its mip chain.
pub struct Picture(ID3D11ShaderResourceView);

fn picture_desc(w: u32, h: u32) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
        MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
        ..Default::default() // MipLevels 0: all of them
    }
}

/// The adapter that drives `monitor`: on hybrid laptops only that one can duplicate it.
fn output_of(monitor: HMONITOR) -> Result<(IDXGIAdapter1, IDXGIOutput1)> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        for a in 0.. {
            let adapter = factory.EnumAdapters1(a)?;
            for o in 0.. {
                let Ok(output) = adapter.EnumOutputs(o) else { break };
                if output.GetDesc()?.Monitor == monitor {
                    return Ok((adapter, output.cast()?));
                }
            }
        }
        unreachable!()
    }
}

/// Textures let go of stay allocated until the driver is told to clean up.
pub fn release_unused(dev: &ID3D11Device, ctx: &ID3D11DeviceContext) {
    unsafe {
        ctx.ClearState();
        ctx.Flush();
        if let Ok(d) = dev.cast::<IDXGIDevice3>() {
            d.Trim();
        }
    }
}

/// From premultiplied BGRA.
pub fn bitmap(c: &ID2D1DeviceContext, w: u32, h: u32, px: &[u8]) -> Result<ID2D1Bitmap1> {
    let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
    let props = D2D1_BITMAP_PROPERTIES1 { pixelFormat: format, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
    unsafe { c.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(px.as_ptr() as _), w * 4, &props) }
}

impl Deref for Gpu {
    type Target = Device;

    fn deref(&self) -> &Device {
        &self.device
    }
}

impl Device {
    /// The one for `adapter`, made if there is none in good order.
    fn of(adapter: &IDXGIAdapter1) -> Result<Rc<Device>> {
        let id = unsafe { adapter.GetDesc1()? }.AdapterLuid;
        let have = DEVICES.with_borrow(|all| all.iter().filter_map(Weak::upgrade).find(|d| d.adapter == id && unsafe { d.dev.GetDeviceRemovedReason() }.is_ok()));
        if let Some(d) = have {
            return Ok(d);
        }
        let new = Rc::new(Device::new(adapter, id)?);
        DEVICES.with_borrow_mut(|all| {
            all.retain(|d| d.strong_count() > 0);
            all.push(Rc::downgrade(&new));
        });
        Ok(new)
    }

    fn new(adapter: &IDXGIAdapter1, id: LUID) -> Result<Device> {
        unsafe {
            let (mut dev, mut ctx) = (None, None);
            D3D11CreateDevice(adapter, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), FLAGS, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?;
            let (dev, ctx) = (dev.unwrap(), ctx.unwrap());

            let dxgi: IDXGIDevice1 = dev.cast()?;
            dxgi.SetMaximumFrameLatency(1)?;
            let factory: IDXGIFactory2 = adapter.GetParent()?;
            let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;

            let (mut vs, mut ps, mut genie, mut cb, mut sampler, mut fine) = (None, None, None, None, None, None);
            dev.CreateVertexShader(include_bytes!(concat!(env!("OUT_DIR"), "/vs.cso")), None, Some(&mut vs))?;
            dev.CreatePixelShader(include_bytes!(concat!(env!("OUT_DIR"), "/ps.cso")), None, Some(&mut ps))?;
            dev.CreatePixelShader(include_bytes!(concat!(env!("OUT_DIR"), "/genie.cso")), None, Some(&mut genie))?;
            dev.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: size_of::<Glass>() as u32, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() }, None, Some(&mut cb))?;
            dev.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_MIRROR,
                    AddressV: D3D11_TEXTURE_ADDRESS_MIRROR,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    MaxLOD: f32::MAX,
                    ..Default::default()
                },
                Some(&mut sampler),
            )?;
            // For pictures squeezed far more one way than the other.
            let clamp = D3D11_TEXTURE_ADDRESS_CLAMP;
            dev.CreateSamplerState(&D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_ANISOTROPIC, MaxAnisotropy: 8, AddressU: clamp, AddressV: clamp, AddressW: clamp, MaxLOD: f32::MAX, ..Default::default() }, Some(&mut fine))?;

            // Premultiplied "over".
            let mut over = D3D11_BLEND_DESC::default();
            over.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            let mut blend = None;
            dev.CreateBlendState(&over, Some(&mut blend))?;

            let d2d = D2D1CreateDevice(&dxgi, None)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            d2d.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = d2d.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;

            Ok(Device { adapter: id, d2d, brush, dev, ctx, factory, dcomp, vs: vs.unwrap(), ps: ps.unwrap(), genie: genie.unwrap(), cb: cb.unwrap(), sampler: sampler.unwrap(), fine: fine.unwrap(), blend: blend.unwrap() })
        }
    }
}

/// How long things take to come and go.
pub const GLIDE: Duration = Duration::from_millis(160);

impl Gpu {
    /// `still`: capture one frame, then stop (the windows stay visible in screenshots).
    pub fn new(notify: HWND, monitor: HMONITOR, still: bool) -> Result<Gpu> {
        unsafe {
            let (adapter, output) = output_of(monitor)?;
            let device = Device::of(&adapter)?;
            let (mut cap_dev, mut cap_ctx) = (None, None);
            D3D11CreateDevice(&adapter, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), FLAGS, None, D3D11_SDK_VERSION, Some(&mut cap_dev), None, Some(&mut cap_ctx))?;

            let shared = Arc::new(Shared::default());
            let cap = Capture { dev: cap_dev.unwrap(), ctx: cap_ctx.unwrap(), output, shared: shared.clone(), notify: notify.0 as isize, still, ready: CreateEventW(None, false, false, None)?.0 as isize };
            std::thread::spawn(move || cap.run());

            Ok(Gpu { device, shared, backdrop: RefCell::new(None), fold: Cell::new(None), stale: Cell::new(None) })
        }
    }

    /// A bitmap from premultiplied BGRA pixels.
    pub fn bitmap(&self, w: u32, h: u32, px: &[u8]) -> Result<ID2D1Bitmap1> {
        bitmap(&self.d2d, w, h, px)
    }

    pub fn surface(&self, hwnd: HWND) -> Result<Surface> {
        unsafe {
            let size = (8, 8); // resized by the first frame
            let swap = self.factory.CreateSwapChainForComposition(
                &self.dev,
                &DXGI_SWAP_CHAIN_DESC1 {
                    Width: size.0,
                    Height: size.1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 2,
                    Scaling: DXGI_SCALING_STRETCH,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                    AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                    ..Default::default()
                },
                None,
            )?;
            let target = self.dcomp.CreateTargetForHwnd(hwnd, true)?;
            let visual = self.dcomp.CreateVisual()?;
            visual.SetContent(&swap)?;
            target.SetRoot(&visual)?;
            self.dcomp.Commit()?;
            Ok(Surface { swap, rtv: None, target: None, size, made: None, kept: None, visual, _target: target })
        }
    }

    /// Fade in while rising by `rise` px. The desktop compositor plays it: no frames are drawn for it here.
    pub fn appear(&self, surface: &Surface, rise: f32) -> Result<()> {
        self.glide(surface, (0.0, 1.0), (rise, 0.0))
    }

    /// The other way round. It stays like that until `stand`.
    pub fn leave(&self, surface: &Surface, fall: f32) -> Result<()> {
        self.glide(surface, (1.0, 0.0), (0.0, fall))
    }

    /// In its place, to be seen, whatever came before.
    pub fn stand(&self, surface: &Surface) -> Result<()> {
        unsafe {
            surface.visual.SetEffect(None)?;
            surface.visual.SetOffsetY2(0.0)?;
            self.dcomp.Commit()
        }
    }

    fn glide(&self, surface: &Surface, opacity: (f32, f32), y: (f32, f32)) -> Result<()> {
        const T: f32 = GLIDE.as_millis() as f32 / 1000.0;
        unsafe {
            // from + (to - from) * (1 - (1 - t/T)^3), as a cubic of t.
            let ease = |from: f32, to: f32| -> Result<IDCompositionAnimation> {
                let (a, d) = (self.dcomp.CreateAnimation()?, to - from);
                a.AddCubic(0.0, from, 3.0 * d / T, -3.0 * d / (T * T), d / (T * T * T))?;
                a.End(T as f64, to)?;
                Ok(a)
            };
            let fade = self.dcomp.CreateEffectGroup()?;
            fade.SetOpacity(&ease(opacity.0, opacity.1)?)?;
            surface.visual.SetEffect(&fade)?;
            surface.visual.SetOffsetY(&ease(y.0, y.1)?)?;
            self.dcomp.Commit()
        }
    }

    /// Hand back the video memory a closed panel leaves cached in the driver and in Direct2D.
    pub fn trim(&self) {
        unsafe {
            let _ = self.dcomp.Commit(); // lets go of the buffers of closed windows
            if let Ok(d) = self.d2d.GetDevice() {
                d.ClearResources(0);
            }
            release_unused(&self.dev, &self.ctx);
        }
    }

    /// Screen rect to keep captured (what the glass can see), and the row whose colours `tone` is to tell.
    pub fn watch(&self, rect: RECT, edge: Option<i32>) {
        let mut w = self.shared.wanted.lock().unwrap();
        w.rect = rect;
        if std::mem::replace(&mut w.edge, edge) != edge {
            *self.shared.tone.lock().unwrap() = None; // of other windows
        }
        self.shared.wake.notify_all();
    }

    /// Nothing shows the picture for now: do not keep it up to date.
    pub fn slow(&self, slow: bool) {
        let mut w = self.shared.wanted.lock().unwrap();
        if std::mem::replace(&mut w.slow, slow) != slow {
            self.stale.set(self.version());
            self.shared.wake.notify_all();
        }
    }

    fn version(&self) -> Option<u64> {
        self.shared.bg.lock().unwrap().as_ref().map(|b| b.version)
    }

    /// Is the picture still the old one after `slow`?
    pub fn stale(&self) -> bool {
        self.stale.get().is_some() && self.stale.get() == self.version()
    }

    /// The colours windows have just above the row given to `watch`.
    pub fn tone(&self) -> Option<Tone> {
        *self.shared.tone.lock().unwrap()
    }

    /// Take a new picture even if nothing changes.
    pub fn look_again(&self) {
        self.shared.wanted.lock().unwrap().again = true;
        self.shared.wake.notify_all();
    }

    /// Paused: the duplication is released and the thread sleeps.
    pub fn pause(&self, paused: bool) {
        self.shared.wanted.lock().unwrap().paused = paused;
        self.shared.wake.notify_all();
    }

    /// Where the picture has changed since the last call, on the screen.
    pub fn changed(&self) -> RECT {
        self.shared.posted.store(false, SeqCst);
        std::mem::take(&mut *self.shared.changed.lock().unwrap())
    }

    /// Is all of `r` in the captured picture?
    pub fn covers(&self, r: &RECT) -> bool {
        self.shared.bg.lock().unwrap().as_ref().is_some_and(|b| b.rect.left <= r.left && b.rect.top <= r.top && b.rect.right >= r.right && b.rect.bottom >= r.bottom)
    }

    /// Below a screen row the glass sees these colours in place of what is there: the strip below large windows, which
    /// is not in the picture.
    pub fn extend(&self, fold: Fold) {
        self.fold.set(fold);
    }

    /// Bring over the newest picture, if there is one.
    fn backdrop(&self) -> Result<Option<(ID3D11ShaderResourceView, RECT)>> {
        let Some(bg) = self.shared.bg.lock().unwrap().clone() else { return Ok(None) };
        let mut have = self.backdrop.borrow_mut();
        unsafe {
            if have.as_ref().is_none_or(|h| h.of.tex != bg.tex) {
                let (mut opened, mut tex, mut srv, mut rtv) = (None, None, None, None);
                self.dev.OpenSharedResource(bg.tex.cast::<IDXGIResource>()?.GetSharedHandle()?, &mut opened)?;
                let opened: ID3D11Texture2D = opened.unwrap();
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                opened.GetDesc(&mut desc);
                (desc.MipLevels, desc.MiscFlags) = (4, D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32);
                self.dev.CreateTexture2D(&desc, None, Some(&mut tex))?;
                let tex = tex.unwrap();
                self.dev.CreateShaderResourceView(&tex, None, Some(&mut srv))?;
                self.dev.CreateRenderTargetView(&tex, None, Some(&mut rtv))?;
                let mut of = bg.clone();
                of.version = 0; // nothing copied yet
                let replaced = have.take().is_some();
                *have = Some(Backdrop { of, opened, tex, srv: srv.unwrap(), rtv: rtv.unwrap(), fold: None });
                if replaced {
                    release_unused(&self.dev, &self.ctx);
                }
            }
            let h = have.as_mut().unwrap();
            if h.of.version != bg.version || h.fold != self.fold.get() {
                (h.of.version, h.fold) = (bg.version, self.fold.get());
                self.ctx.CopySubresourceRegion(&h.tex, 0, 0, 0, 0, &h.opened, 0, None);
                if let Some((y, tone)) = h.fold {
                    let (right, bottom) = ((bg.rect.right - bg.rect.left) / 2, (bg.rect.bottom - bg.rect.top) / 2);
                    // Also over the window's own border line.
                    let below = RECT { left: 0, top: ((y - bg.rect.top) / 2 - 2).max(0), right, bottom };
                    if below.top < bottom {
                        self.fill(&h.rtv, below, &tone, |x| (x - bg.rect.left) / 2)?;
                    }
                }
                self.ctx.GenerateMips(&h.srv);
            }
            Ok(Some((h.srv.clone(), bg.rect)))
        }
    }

    /// The part `r` of the screen as it is now, or as `print` has it, `k` times smaller. Windows that hide from captures
    /// are not in it.
    pub fn photo(&self, r: &RECT, k: i32, print: Option<&Print>) -> Result<Picture> {
        let (rw, rh) = (r.right - r.left, r.bottom - r.top);
        let (w, h) = ((rw / k).max(1), (rh / k).max(1));
        let mut raw = None;
        unsafe {
            // GDI copies straight into this one: no copy in ordinary memory, and none left behind in the driver.
            self.dev.CreateTexture2D(&D3D11_TEXTURE2D_DESC { MipLevels: 1, MiscFlags: D3D11_RESOURCE_MISC_GDI_COMPATIBLE.0 as u32, ..picture_desc(w as u32, h as u32) }, None, Some(&mut raw))?;
            let raw: ID3D11Texture2D = raw.unwrap();
            let surface: IDXGISurface1 = raw.cast()?;
            let dc = surface.GetDC(true)?;
            SetStretchBltMode(dc, HALFTONE);
            let done = if let Some(p) = print {
                let from = CreateCompatibleDC(None);
                let old = SelectObject(from, p.bitmap.into());
                let done = StretchBlt(dc, 0, 0, w, h, Some(from), r.left - p.place.left, r.top - p.place.top, rw, rh, SRCCOPY).ok();
                SelectObject(from, old);
                let _ = DeleteDC(from);
                done
            } else {
                let screen = GetDC(None);
                let done = StretchBlt(dc, 0, 0, w, h, Some(screen), r.left, r.top, rw, rh, SRCCOPY).ok();
                ReleaseDC(None, screen);
                done
            };
            surface.ReleaseDC(None)?;
            done?;
            self.picture(w as u32, h as u32, &raw)
        }
    }

    /// A copy of `from` with a mip chain.
    fn picture(&self, w: u32, h: u32, from: &ID3D11Texture2D) -> Result<Picture> {
        let (mut tex, mut srv) = (None, None);
        unsafe {
            self.dev.CreateTexture2D(&picture_desc(w, h), None, Some(&mut tex))?;
            let tex: ID3D11Texture2D = tex.unwrap();
            self.dev.CreateShaderResourceView(&tex, None, Some(&mut srv))?;
            let picture = Picture(srv.unwrap());
            self.ctx.CopySubresourceRegion(&tex, 0, 0, 0, 0, from, 0, None);
            self.ctx.GenerateMips(&picture.0);
            Ok(picture)
        }
    }

    /// A copy two thirds as large, to keep.
    pub fn smaller(&self, p: &Picture) -> Result<Picture> {
        let mut d = D3D11_TEXTURE2D_DESC::default();
        let (mut raw, mut rtv) = (None, None);
        unsafe {
            p.0.GetResource()?.cast::<ID3D11Texture2D>()?.GetDesc(&mut d);
            let (w, h) = ((d.Width * 2 / 3).max(1), (d.Height * 2 / 3).max(1));
            self.dev.CreateTexture2D(&D3D11_TEXTURE2D_DESC { MipLevels: 1, MiscFlags: 0, ..picture_desc(w, h) }, None, Some(&mut raw))?;
            let raw: ID3D11Texture2D = raw.unwrap();
            self.dev.CreateRenderTargetView(&raw, None, Some(&mut rtv))?;
            let all = [0.0, 0.0, w as f32, h as f32];
            self.pass(&rtv, (w, h), &self.genie);
            self.ctx.OMSetBlendState(None, None, u32::MAX);
            self.ctx.PSSetShaderResources(0, Some(&[Some(p.0.clone())]));
            self.ctx.UpdateSubresource(&self.cb, 0, None, &Glass { pill: all, bg: all, ..Default::default() } as *const _ as _, 0, 0);
            self.ctx.Draw(3, 0);
            self.ctx.PSSetShaderResources(0, Some(&[None]));
            self.ctx.OMSetRenderTargets(None, None);
            self.picture(w, h, &raw)
        }
    }

    /// Show what is drawn in `to` enlarged `k` times.
    pub fn enlarge(&self, to: &Surface, k: f32) -> Result<()> {
        unsafe {
            to.visual.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
            to.visual.SetTransform2(&windows_numerics::Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: 0.0, M32: 0.0 })?;
            self.dcomp.Commit()
        }
    }

    /// One frame of nothing but `tone`, for a window whose left edge is at column `left`. Does not wait for the monitor.
    pub fn plain(&self, to: &mut Surface, size: (u32, u32), left: i32, tone: &Tone) -> Result<()> {
        self.fit(to, size)?;
        if let Some(rtv) = &to.rtv {
            self.fill(rtv, RECT { left: 0, top: 0, right: size.0 as i32, bottom: size.1 as i32 }, tone, |x| x - left)?;
        }
        unsafe { to.swap.Present(0, DXGI_PRESENT(0)).ok() }
    }

    /// Fill `r` with `tone`. `column`: where a column of the screen is in there.
    fn fill(&self, rtv: &ID3D11RenderTargetView, r: RECT, tone: &Tone, column: impl Fn(i32) -> i32) -> Result<()> {
        let c: ID3D11DeviceContext1 = self.ctx.cast()?;
        let mut left = r.left;
        for p in tone {
            let right = if p.right == i32::MAX { r.right } else { column(p.right).clamp(left, r.right) };
            if right > left {
                let [red, green, blue] = p.colour;
                unsafe { c.ClearView(rtv, &[red, green, blue, 1.0], Some(&[RECT { left, right, ..r }])) };
            }
            left = right;
        }
        Ok(())
    }

    /// One frame of pictures on their way into an icon (`genie` in the shader). Does not wait for the monitor.
    pub fn genie(&self, to: &mut Surface, size: (u32, u32), all: &[(&Picture, Glass)]) -> Result<()> {
        unsafe {
            self.fit(to, size)?;
            let c = &self.ctx;
            if let Some(rtv) = &to.rtv {
                c.ClearRenderTargetView(rtv, &[0.0; 4]);
            }
            self.pictures(to, size, all);
            to.swap.Present(0, DXGI_PRESENT(0)).ok()
        }
    }

    fn pictures(&self, to: &Surface, size: (u32, u32), all: &[(&Picture, Glass)]) {
        let c = &self.ctx;
        self.pass(&to.rtv, size, &self.genie);
        unsafe {
            c.OMSetBlendState(&self.blend, None, u32::MAX);
            for (p, g) in all {
                c.PSSetShaderResources(0, Some(&[Some(p.0.clone())]));
                c.UpdateSubresource(&self.cb, 0, None, g as *const _ as _, 0, 0);
                c.Draw(3, 0);
            }
            c.OMSetBlendState(None, None, u32::MAX);
            c.PSSetShaderResources(0, Some(&[None]));
        }
    }

    /// Give `to` buffers of this size.
    fn fit(&self, to: &mut Surface, size: (u32, u32)) -> Result<()> {
        unsafe {
            if to.size != size || to.rtv.is_none() {
                self.d2d.SetTarget(None);
                (to.rtv, to.target, to.made, to.kept) = (None, None, None, None);
                self.ctx.ClearState();
                self.ctx.Flush();
                to.swap.ResizeBuffers(0, size.0, size.1, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
                self.dev.CreateRenderTargetView(&to.swap.GetBuffer::<ID3D11Texture2D>(0)?, None, Some(&mut to.rtv))?;
                let target = self.d2d.CreateBitmapFromDxgiSurface(
                    &to.swap.GetBuffer::<IDXGISurface>(0)?,
                    Some(&D2D1_BITMAP_PROPERTIES1 {
                        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                        dpiX: 96.0,
                        dpiY: 96.0,
                        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                        ..Default::default()
                    }),
                )?;
                to.target = Some(target);
                to.size = size;
            }
        }
        Ok(())
    }

    /// Everything a full-window pass of `shader` needs, but its picture.
    fn pass(&self, to: &Option<ID3D11RenderTargetView>, size: (u32, u32), shader: &ID3D11PixelShader) {
        let c = &self.ctx;
        unsafe {
            c.OMSetRenderTargets(Some(&[to.clone()]), None);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: size.0 as f32, Height: size.1 as f32, MaxDepth: 1.0, ..Default::default() }]));
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.vs, None);
            c.PSSetShader(shader, None);
            c.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            c.PSSetSamplers(0, Some(&[Some(self.sampler.clone()), Some(self.fine.clone())]));
        }
    }

    /// One frame: the pieces of glass, the pictures flying over them, then whatever `draw` adds with Direct2D. `origin` is the window's screen
    /// position. `wait` for the monitor, or leave that to the next window drawn in the same frame.
    pub fn render(&self, to: &mut Surface, size: (u32, u32), origin: (i32, i32), glass: &[Glass], over: &[(&Picture, Glass)], wait: bool, draw: impl FnOnce(&ID2D1DeviceContext, &ID2D1SolidColorBrush)) -> Result<()> {
        unsafe {
            self.fit(to, size)?;
            // Without a picture the glass falls back to its plain tint.
            let bg = self.backdrop().unwrap_or_default();
            let c = &self.ctx;
            let mut glass = glass.to_vec();
            if let Some((_, r)) = &bg {
                for g in &mut glass {
                    g.bg = [(r.left - origin.0) as f32, (r.top - origin.1) as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32];
                    g.opt[2] = 1.0;
                }
            }
            let of = (glass, self.backdrop.borrow().as_ref().map_or(0, |b| b.of.version), self.fold.get());
            let same = to.made.as_ref() == Some(&of);
            let back: ID3D11Texture2D = to.swap.GetBuffer(0)?;
            if let Some(kept) = to.kept.as_ref().filter(|_| same) {
                c.CopyResource(&back, kept);
            } else {
                self.pass(&to.rtv, size, &self.ps);
                c.PSSetShaderResources(0, Some(&[bg.as_ref().map(|b| b.0.clone())]));
                for (i, g) in of.0.iter().enumerate() {
                    c.UpdateSubresource(&self.cb, 0, None, g as *const _ as _, 0, 0);
                    // The first one also clears what was there.
                    c.OMSetBlendState((i > 0).then_some(&self.blend), None, u32::MAX);
                    c.Draw(3, 0);
                }
                c.OMSetBlendState(None, None, u32::MAX);
                c.PSSetShaderResources(0, Some(&[None]));
                // Not at the first time: over a moving picture it would be work for nothing.
                to.kept = None;
                if same {
                    let mut d = D3D11_TEXTURE2D_DESC::default();
                    back.GetDesc(&mut d);
                    (d.BindFlags, d.MiscFlags) = (D3D11_BIND_SHADER_RESOURCE.0 as u32, 0);
                    self.dev.CreateTexture2D(&d, None, Some(&mut to.kept))?;
                    if let Some(kept) = &to.kept {
                        c.OMSetRenderTargets(None, None);
                        c.CopyResource(kept, &back);
                        c.OMSetRenderTargets(Some(&[to.rtv.clone()]), None);
                    }
                }
                to.made = Some(of);
            }
            if !over.is_empty() {
                self.pictures(to, size, over);
            }

            if let Some(t) = &to.target {
                self.d2d.SetTarget(t);
            }
            self.d2d.BeginDraw();
            draw(&self.d2d, &self.brush);
            self.d2d.EndDraw(None, None)?;
            let done = to.swap.Present(wait as u32, DXGI_PRESENT(0)).ok();
            self.d2d.SetTarget(None);
            done
        }
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        self.shared.wanted.lock().unwrap().stop = true;
        self.shared.wake.notify_all();
    }
}

/// The device alone, drawing into a texture: to see what drawing something costs in memory (`cargo test memory_of`).
#[cfg(test)]
pub struct Bench {
    device: Rc<Device>,
    fonts: super::ui::Fonts,
}

#[cfg(test)]
impl Bench {
    pub fn new() -> Bench {
        use windows::Win32::Graphics::DirectWrite::*;
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1().unwrap();
            let device = Device::of(&factory.EnumAdapters1(0).unwrap()).unwrap();
            Bench { device, fonts: super::ui::Fonts::new(&DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap(), 1.0).unwrap() }
        }
    }

    pub fn draw(&self, (w, h): (f32, f32), paint: impl FnOnce(&mut super::ui::Ui)) {
        let c = &self.device.d2d;
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default() };
            let target = c.CreateBitmap(D2D_SIZE_U { width: w as u32, height: h as u32 }, None, 0, &props).unwrap();
            c.SetTarget(&target);
            c.BeginDraw();
            paint(&mut super::ui::Ui { c, brush: &self.device.brush, fonts: &self.fonts, light: false, hover: None, hits: vec![] });
            c.EndDraw(None, None).unwrap();
            c.SetTarget(None);
        }
    }

    pub fn trim(&self) {
        self.fonts.forget();
        unsafe { self.device.d2d.GetDevice().unwrap().ClearResources(0) };
        release_unused(&self.device.dev, &self.device.ctx);
    }

    /// Private memory of this process, MB.
    pub fn memory() -> f32 {
        let out = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &format!("(Get-Process -Id {}).PrivateMemorySize64", std::process::id())]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).trim().parse::<f32>().unwrap() / 1048576.0
    }
}
