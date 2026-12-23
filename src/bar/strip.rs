//! The screen edge below large windows. Windows keeps a strip free for the taskbar; under a bar that does not fill it,
//! a bright wallpaper would show there like a gap. While windows cover everything above, this carries their lower edge
//! on down to the edge of the screen instead. It lies right behind those windows, so that others can still reach over
//! it, and draws only when the picture above changes.

use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use crate::render::gpu::{Glass, Gpu, Surface};
use crate::window;

pub struct Strip {
    pub hwnd: HWND,
    surface: Option<Surface>,
    /// Where it belongs, while windows cover everything above it.
    pub rect: Option<RECT>,
    behind: HWND,
    shown: bool,
}

impl Strip {
    pub fn new() -> Result<Strip> {
        let hwnd = window::create(WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP)?;
        Ok(Strip { hwnd, surface: None, rect: None, behind: HWND::default(), shown: false })
    }

    /// `behind`: the window to lie behind. Returns whether the place is a new one.
    pub fn place(&mut self, rect: Option<RECT>, behind: HWND) -> bool {
        let change = rect != self.rect;
        if behind != self.behind {
            self.behind = behind;
            if self.shown && !change {
                self.arrange();
            }
        }
        if change {
            self.hide();
            self.rect = rect;
        }
        change
    }

    fn arrange(&self) {
        let r = self.rect.unwrap_or_default();
        for after in [self.behind, HWND_BOTTOM] {
            if unsafe { SetWindowPos(self.hwnd, Some(after), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE) }.is_ok() {
                break;
            }
        }
    }

    /// Also forgets what lives on the GPU. The next `paint` shows it again.
    pub fn hide(&mut self) {
        if self.shown {
            let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        }
        (self.surface, self.shown) = (None, false);
    }

    /// Nothing is left to draw before it can be seen.
    pub fn ready(&self) -> bool {
        self.rect.is_none() || self.shown
    }

    /// `fade`: come up slowly. `light`: the theme, only used until there is a picture.
    pub fn paint(&mut self, gpu: &Gpu, scale: f32, light: bool, fade: bool) -> Result<()> {
        let Some(r) = self.rect.filter(|r| gpu.covers(r)) else { return Ok(()) };
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if self.surface.is_none() {
            // Topmost from birth: only the bottom takes that away for good.
            let _ = unsafe { SetWindowPos(self.hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE) };
            self.arrange();
            self.surface = Some(gpu.surface(self.hwnd)?);
        }
        let Some(surface) = &mut self.surface else { return Ok(()) };
        let base = if light { 0.95 } else { 0.10 };
        let glass = Glass {
            // Its rim lies far outside: only the soft middle is left.
            pill: [w as f32 / 2.0, h as f32 / 2.0, w as f32, w as f32],
            opt: [1.0, scale, 0.0, 1.6],
            tint: [base, base, base, 0.0],
            cur: [0.0, 0.0, 0.0, 1.0],
            ..Default::default()
        };
        gpu.render(surface, (w as u32, h as u32), (r.left, r.top), &[glass], &[], false, |_, _| {})?;
        if !self.shown {
            self.shown = true;
            if fade {
                gpu.appear(surface, 0.0)?;
            }
            let _ = unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
        }
        Ok(())
    }
}
