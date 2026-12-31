//! Text and shapes in one consistent style, for the bar and the panels. Panels also get hit testing: what `button`
//! draws is what the mouse can press.

use std::cell::RefCell;
use std::collections::HashMap;

use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::System::Registry::*;
use windows::core::*;
use windows_numerics::Vector2;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Font {
    Body,
    Bold,
    Title,
    Small,
    Glyph,
    SmallGlyph,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub struct Fonts {
    all: [IDWriteTextFormat; 6],
    dw: IDWriteFactory,
    /// Text already laid out. Doing that again in every frame is most of what drawing a panel costs the processor.
    done: RefCell<HashMap<Text, IDWriteTextLayout>>,
}

#[derive(PartialEq, Eq, Hash)]
struct Text {
    text: String,
    font: Font,
    align: Align,
    /// Several lines from the top, instead of one in the middle.
    wrap: bool,
    /// In quarters, so that rounding while something moves does not make a new one.
    size: (i32, i32),
}

impl Fonts {
    pub fn new(dw: &IDWriteFactory, scale: f32) -> Result<Fonts> {
        let make = |family, size: f32, weight| unsafe {
            let f = dw.CreateTextFormat(family, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size * scale, w!("vi-vn"))?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            // Text that does not fit ends in an ellipsis.
            f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &dw.CreateEllipsisTrimmingSign(&f)?)?;
            Ok::<_, Error>(f)
        };
        // The same code points exist in this font on Windows 10 and 11.
        let (text, glyph) = (w!("Segoe UI"), w!("Segoe MDL2 Assets"));
        let all = [
            make(text, 13.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            make(text, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
            make(text, 17.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
            make(text, 11.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            make(glyph, 15.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            make(glyph, 10.0, DWRITE_FONT_WEIGHT_NORMAL)?,
        ];
        Ok(Fonts { all, dw: dw.clone(), done: Default::default() })
    }

    /// Keep no text that was shown.
    pub fn forget(&self) {
        self.done.borrow_mut().clear();
    }

    fn layout(&self, t: &str, font: Font, align: Align, wrap: bool, r: &D2D_RECT_F) -> Result<IDWriteTextLayout> {
        let quarters = |v: f32| (v.max(0.0) * 4.0).round() as i32;
        let key = Text { text: t.into(), font, align, wrap, size: (quarters(r.right - r.left), quarters(r.bottom - r.top)) };
        let mut done = self.done.borrow_mut();
        if let Some(l) = done.get(&key) {
            return Ok(l.clone());
        }
        let text: Vec<u16> = t.encode_utf16().collect();
        let l = unsafe {
            let l = self.dw.CreateTextLayout(&text, &self.all[font as usize], key.size.0 as f32 / 4.0, key.size.1 as f32 / 4.0)?;
            l.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            if wrap {
                l.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
                l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            }
            l
        };
        // More than any panel shows: old ones have piled up.
        if done.len() >= 400 {
            done.clear();
        }
        done.insert(key, l.clone());
        Ok(l)
    }
}

pub fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }
}

pub fn inside(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

pub const BLUE: [f32; 3] = [0.04, 0.48, 1.0];
pub const ORANGE: [f32; 3] = [1.0, 0.58, 0.0];
pub const RED: [f32; 3] = [1.0, 0.23, 0.19];
pub const GREEN: [f32; 3] = [0.20, 0.78, 0.35];

pub struct Ui<'a> {
    pub c: &'a ID2D1DeviceContext,
    pub brush: &'a ID2D1SolidColorBrush,
    pub fonts: &'a Fonts,
    pub light: bool,
    pub hover: Option<u32>,
    pub hits: Vec<(D2D_RECT_F, u32)>,
}

fn paragraph(dw: &IDWriteFactory, fonts: &Fonts, t: &str, font: Font, w: f32, h: f32) -> Result<IDWriteTextLayout> {
    let t: Vec<u16> = t.encode_utf16().collect();
    unsafe {
        let l = dw.CreateTextLayout(&t, &fonts.all[font as usize], w, h)?;
        l.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
        l.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
        l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
        Ok(l)
    }
}

/// Height of `t` wrapped to `w`, at most `max`.
pub fn text_height(dw: &IDWriteFactory, fonts: &Fonts, t: &str, font: Font, w: f32, max: f32) -> f32 {
    let mut m = DWRITE_TEXT_METRICS::default();
    let read = paragraph(dw, fonts, t, font, w, max).and_then(|l| unsafe { l.GetMetrics(&mut m) });
    if read.is_ok() { m.height.min(max).ceil() } else { max }
}

pub fn text_width(dw: &IDWriteFactory, fonts: &Fonts, t: &str, font: Font) -> f32 {
    let t: Vec<u16> = t.encode_utf16().collect();
    let mut m = DWRITE_TEXT_METRICS::default();
    unsafe {
        if let Ok(l) = dw.CreateTextLayout(&t, &fonts.all[font as usize], 9999.0, 99.0) {
            let _ = l.GetMetrics(&mut m);
        }
    }
    m.widthIncludingTrailingWhitespace
}

impl Ui<'_> {
    /// Text and icon colour of the current theme.
    pub fn ink(&self, a: f32) {
        let v = if self.light { 0.05 } else { 1.0 };
        self.color([v, v, v], a);
    }

    pub fn color(&self, c: [f32; 3], a: f32) {
        unsafe { self.brush.SetColor(&D2D1_COLOR_F { r: c[0], g: c[1], b: c[2], a }) };
    }

    pub fn fill(&self, r: D2D_RECT_F, radius: f32) {
        unsafe { self.c.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, self.brush) };
    }

    pub fn text(&self, t: &str, font: Font, align: Align, r: D2D_RECT_F) {
        self.write(t, font, align, false, r);
    }

    /// Text from the left, marked as selected.
    pub fn selected(&self, t: &str, font: Font, r: D2D_RECT_F) {
        let mut m = DWRITE_TEXT_METRICS::default();
        if self.fonts.layout(t, font, Align::Left, false, &r).and_then(|l| unsafe { l.GetMetrics(&mut m) }).is_ok() {
            let (w, h) = (m.widthIncludingTrailingWhitespace.min(r.right - r.left), m.height + 4.0);
            self.color(BLUE, 0.55);
            self.fill(rect(r.left - 3.0, (r.top + r.bottom - h) / 2.0, w + 6.0, h), 4.0);
        }
        self.ink(0.95);
        self.text(t, font, Align::Left, r);
    }

    /// Text from the top left, on as many lines as fit. Emoji have no colours in it: those cost Direct2D megabytes.
    pub fn lines(&self, t: &str, r: D2D_RECT_F) {
        self.ink(0.95);
        self.write(t, Font::Body, Align::Left, true, r);
    }

    fn write(&self, t: &str, font: Font, align: Align, wrap: bool, r: D2D_RECT_F) {
        if let Ok(l) = self.fonts.layout(t, font, align, wrap, &r) {
            unsafe { self.c.DrawTextLayout(Vector2 { X: r.left, Y: r.top }, &l, self.brush, D2D1_DRAW_TEXT_OPTIONS_CLIP) };
        }
    }

    /// Text over several lines, from the top left.
    pub fn paragraph(&self, dw: &IDWriteFactory, t: &str, font: Font, r: D2D_RECT_F) {
        if let Ok(l) = paragraph(dw, self.fonts, t, font, r.right - r.left, r.bottom - r.top) {
            unsafe { self.c.DrawTextLayout(Vector2 { X: r.left, Y: r.top }, &l, self.brush, D2D1_DRAW_TEXT_OPTIONS_CLIP) };
        }
    }

    pub fn image(&self, b: &ID2D1Bitmap, r: D2D_RECT_F) {
        unsafe { self.c.DrawBitmap(b, Some(&r), 1.0, D2D1_INTERPOLATION_MODE_MULTI_SAMPLE_LINEAR, None, None) };
    }

    /// The part `from` of `b`, pixel by pixel if `r` is as large.
    pub fn part(&self, b: &ID2D1Bitmap, from: D2D_RECT_F, r: D2D_RECT_F) {
        unsafe { self.c.DrawBitmap(b, Some(&r), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, Some(&from), None) };
    }

    /// A picture with round corners, filling `r`.
    pub fn photo(&self, b: &ID2D1Bitmap, r: D2D_RECT_F, radius: f32) {
        unsafe {
            let size = b.GetSize();
            let at = D2D1_BRUSH_PROPERTIES { opacity: 1.0, transform: windows_numerics::Matrix3x2 { M11: (r.right - r.left) / size.width, M12: 0.0, M21: 0.0, M22: (r.bottom - r.top) / size.height, M31: r.left, M32: r.top } };
            if let Ok(brush) = self.c.CreateBitmapBrush(b, None, Some(&at)) {
                self.c.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, &brush);
            }
        }
    }

    /// A round picture.
    pub fn disc(&self, b: &ID2D1Bitmap, x: f32, y: f32, radius: f32) {
        unsafe {
            let k = 2.0 * radius / b.GetSize().width;
            let at = D2D1_BRUSH_PROPERTIES { opacity: 1.0, transform: windows_numerics::Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: x - radius, M32: y - radius } };
            if let Ok(brush) = self.c.CreateBitmapBrush(b, None, Some(&at)) {
                self.c.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: radius, radiusY: radius }, &brush);
            }
        }
    }

    /// A loudspeaker filling the square `r`: waves light up with the volume, a cross stands for silence. `now`: 0..1 and
    /// whether it is muted; `None` without a device.
    pub fn speaker(&self, r: D2D_RECT_F, now: Option<(f32, bool)>) {
        const BODY: [(f32, f32); 6] = [(2.2, 8.6), (6.0, 8.6), (11.6, 4.0), (11.6, 20.0), (6.0, 15.4), (2.2, 15.4)];
        let k = (r.right - r.left) / 24.0;
        let at = |x: f32, y: f32| Vector2 { X: r.left + x * k, Y: r.top + y * k };
        let silent = now.is_none_or(|n| n.1);
        let ink = if now.is_some() { 0.95 } else { 0.35 };
        let draw = || -> Result<()> {
            unsafe {
                let f = self.c.GetFactory()?;
                let round = f.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, ..Default::default() }, None)?;
                self.ink(ink);
                let body = f.CreatePathGeometry()?;
                let sink = body.Open()?;
                let n = BODY.len();
                for i in 0..n {
                    // Each corner is cut short and bridged by a curve.
                    let (a, b, c) = (BODY[(i + n - 1) % n], BODY[i], BODY[(i + 1) % n]);
                    let near = |o: (f32, f32)| {
                        let (dx, dy) = (o.0 - b.0, o.1 - b.1);
                        let t = 1.7 / dx.hypot(dy);
                        at(b.0 + dx * t, b.1 + dy * t)
                    };
                    if i == 0 { sink.BeginFigure(near(a), D2D1_FIGURE_BEGIN_FILLED) } else { sink.AddLine(near(a)) }
                    sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: at(b.0, b.1), point2: near(c) });
                }
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                self.c.FillGeometry(&body, self.brush, None);
                if silent {
                    for (y0, y1) in [(9.0, 15.0), (15.0, 9.0)] {
                        self.c.DrawLine(at(15.4, y0), at(21.4, y1), self.brush, 1.8 * k, &round);
                    }
                    return Ok(());
                }
                let level = now.map_or(0.0, |n| n.0);
                for (radius, from) in [(4.4, 0.005), (8.4, 0.5)] {
                    let (sin, cos) = 44f32.to_radians().sin_cos();
                    let wave = f.CreatePathGeometry()?;
                    let sink = wave.Open()?;
                    sink.BeginFigure(at(12.0 + radius * cos, 12.0 - radius * sin), D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddArc(&D2D1_ARC_SEGMENT { point: at(12.0 + radius * cos, 12.0 + radius * sin), size: D2D_SIZE_F { width: radius * k, height: radius * k }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: D2D1_ARC_SIZE_SMALL });
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    sink.Close()?;
                    self.ink(if level >= from { ink } else { 0.28 });
                    self.c.DrawGeometry(&wave, self.brush, 1.8 * k, &round);
                }
                Ok(())
            }
        };
        let _ = draw();
    }

    /// Nothing at all in `r`, not even glass: what the compositor has below shows there.
    pub fn hole(&self, r: D2D_RECT_F, radius: f32) {
        unsafe { self.c.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY) };
        self.color([0.0; 3], 0.0);
        self.fill(r, radius);
        unsafe { self.c.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER) };
    }

    /// A name in the middle, on two lines if need be.
    pub fn heading(&self, t: &str, r: D2D_RECT_F) {
        self.write(t, Font::Bold, Align::Center, true, r);
    }

    /// Small text centred below something, on as many lines as fit.
    pub fn label(&self, t: &str, r: D2D_RECT_F) {
        self.write(t, Font::Small, Align::Center, true, r);
    }

    /// A raised piece of glass on the panel's own: lighter, with light caught on its edge.
    pub fn card(&self, r: D2D_RECT_F, radius: f32) {
        self.ink(if self.light { 0.06 } else { 0.10 });
        self.fill(r, radius);
        self.color([1.0; 3], if self.light { 0.55 } else { 0.16 });
        self.outline(r, radius, 1.0);
    }

    /// A line this wide along the inside of `r`.
    pub fn outline(&self, r: D2D_RECT_F, radius: f32, width: f32) {
        let (h, radius) = (width / 2.0, radius - width / 2.0);
        let r = D2D_RECT_F { left: r.left + h, top: r.top + h, right: r.right - h, bottom: r.bottom - h };
        unsafe { self.c.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, self.brush, width, None) };
    }

    /// Draw with `f` only inside `r`.
    pub fn clip(&mut self, r: D2D_RECT_F, f: impl FnOnce(&mut Self)) {
        unsafe { self.c.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED) };
        f(self);
        unsafe { self.c.PopAxisAlignedClip() };
    }

    /// Make `r` pressable as `id` and light it up under the mouse. Leaves the text colour set.
    pub fn button(&mut self, r: D2D_RECT_F, id: u32, radius: f32) {
        self.hits.push((r, id));
        if self.hover == Some(id) {
            self.ink(0.13);
            self.fill(r, radius);
        }
        self.ink(0.95);
    }
}

pub fn light_theme() -> bool {
    let (mut v, mut n) = (0u32, 4);
    let _ = unsafe { RegGetValueW(HKEY_CURRENT_USER, w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), w!("SystemUsesLightTheme"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n)) };
    v != 0
}

/// Paint without a window, into a file: to look at a panel while somebody uses the PC.
#[cfg(test)]
pub fn picture(file: &str, (w, h): (f32, f32), s: f32, light: bool, paint: impl FnOnce(&mut Ui)) {
    use windows::Win32::Foundation::GENERIC_WRITE;
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::*;
    let run = || -> Result<()> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let _ = std::fs::create_dir_all("target/test");
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let (pw, ph) = ((w * s) as u32, (h * s) as u32);
            let bitmap = wic.CreateBitmap(pw, ph, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnDemand)?;
            let f: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = f.CreateWicBitmapRenderTarget(&bitmap, &D2D1_RENDER_TARGET_PROPERTIES { dpiX: 96.0, dpiY: 96.0, ..Default::default() })?;
            let c: ID2D1DeviceContext = target.cast()?;
            let fonts = Fonts::new(&DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?, 1.0)?;
            c.BeginDraw();
            let v = if light { 0.85 } else { 0.17 };
            c.Clear(Some(&D2D1_COLOR_F { r: v, g: v, b: v + 0.02, a: 1.0 }));
            c.SetTransform(&windows_numerics::Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: s, M31: 0.0, M32: 0.0 });
            let brush = c.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            paint(&mut Ui { c: &c, brush: &brush, fonts: &fonts, light, hover: None, hits: vec![] });
            c.EndDraw(None, None)?;
            let stream = wic.CreateStream()?;
            stream.InitializeFromFilename(&HSTRING::from(file), GENERIC_WRITE.0)?;
            let png = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            png.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut frame = None;
            png.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
            let frame = frame.unwrap();
            frame.Initialize(None)?;
            frame.SetSize(pw, ph)?;
            frame.WriteSource(&bitmap, std::ptr::null())?;
            frame.Commit()?;
            png.Commit()
        }
    };
    run().unwrap();
}
