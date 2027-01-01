//! The screen edge below large windows. Windows keeps a strip free for the taskbar; under a bar that does not fill it,
//! a bright wallpaper would show there like a gap. While windows cover everything above, this fills it with the colour
//! most of their lower edge has, or with one for each window or pane side by side. Calm colours, not a reflection: that one trailed behind whatever was scrolled above
//! it. It lies right behind those windows, so that others can still reach over it.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use crate::render::gpu::{Gpu, Surface};
use crate::render::tone::{self, Part, Tone};
use crate::window;

/// A colour that comes this soon after another window took the place is the one of that window, not of what scrolls by.
const NEW: Duration = Duration::from_millis(400);

pub struct Strip {
    pub hwnd: HWND,
    surface: Option<Surface>,
    /// Where it belongs, while windows cover everything above it.
    pub rect: Option<RECT>,
    behind: HWND,
    shown: bool,
    /// The colours shown, once known; what they are turning into; and the last ones heard of, which may just scroll by.
    pub tone: Option<Tone>,
    goal: Tone,
    heard: Tone,
    /// The colours of windows seen before: one that comes back has its own at once, not a moment later.
    known: HashMap<isize, Tone>,
    /// When `behind` became what it is, if it was not known.
    since: Option<Instant>,
    last: Instant,
}

impl Strip {
    pub fn new() -> Result<Strip> {
        let hwnd = window::create(WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP)?;
        Ok(Strip { hwnd, surface: None, rect: None, behind: HWND::default(), shown: false, tone: None, goal: Tone::default(), heard: Tone::default(), known: HashMap::new(), since: None, last: Instant::now() })
    }

    /// `behind`: the window to lie behind. Returns whether anything is to be drawn anew.
    pub fn place(&mut self, rect: Option<RECT>, behind: HWND) -> bool {
        let change = rect != self.rect;
        if change {
            self.hide();
            self.rect = rect;
        }
        if behind == self.behind {
            return change;
        }
        self.behind = behind;
        if self.shown {
            self.arrange();
        }
        if let Some(c) = self.known.get(&(behind.0 as isize)).filter(|_| rect.is_some()) {
            (self.tone, self.goal, self.heard, self.since) = (Some(*c), *c, *c, None);
        } else {
            self.since = Some(Instant::now());
            if self.tone.is_some() {
                self.settle();
            }
        }
        true
    }

    /// What was heard of `behind` until now does not count: something flew over it.
    pub fn uncovered(&mut self) {
        self.since = self.since.map(|_| Instant::now());
    }

    fn remember(&mut self) {
        let new = self.known.insert(self.behind.0 as isize, self.goal).is_none();
        if new {
            self.known.retain(|h, _| unsafe { IsWindow(Some(HWND(*h as _))) }.as_bool());
        }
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
        (self.surface, self.shown, self.tone) = (None, false, None);
    }

    /// The windows above have these colours now. Returns whether to call `settle` once no other has come for a while.
    pub fn hear(&mut self, c: Tone) -> bool {
        if self.rect.is_none() {
            return false;
        }
        if self.tone.is_none() {
            (self.tone, self.goal, self.heard) = (Some(c), c, c);
            self.remember();
            return false;
        }
        if tone::alike(&c, &self.heard) {
            return false;
        }
        self.heard = c;
        if self.since.is_some_and(|s| s.elapsed() < NEW) {
            self.settle();
            return false;
        }
        true
    }

    /// Take on the colours heard last.
    pub fn settle(&mut self) {
        if self.goal != self.heard {
            (self.goal, self.last) = (self.heard, Instant::now());
            // The parts are the new ones at once; only their colours turn.
            self.tone = self.tone.map(|t| self.goal.map(|p| Part { colour: tone::at(&t, p.right - 1), ..p }));
        }
        self.remember();
    }

    pub fn turning(&self) -> bool {
        self.tone.is_some_and(|t| t != self.goal)
    }

    /// Next frame of taking on a colour.
    pub fn step(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().min(0.05);
        self.last = now;
        if let Some(t) = &mut self.tone {
            for (p, goal) in t.iter_mut().zip(self.goal) {
                p.colour = std::array::from_fn(|i| super::ease(p.colour[i], goal.colour[i], dt, 0.06));
            }
        }
    }

    /// Nothing is left to draw before it can be seen.
    pub fn ready(&self) -> bool {
        self.rect.is_none() || self.shown
    }

    /// `fade`: come up slowly.
    pub fn paint(&mut self, gpu: &Gpu, fade: bool) -> Result<()> {
        let (Some(r), Some(tone)) = (self.rect, self.tone) else { return Ok(()) };
        if self.surface.is_none() {
            // Topmost from birth: only the bottom takes that away for good.
            let _ = unsafe { SetWindowPos(self.hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE) };
            self.arrange();
            self.surface = Some(gpu.surface(self.hwnd)?);
        }
        let Some(surface) = &mut self.surface else { return Ok(()) };
        gpu.plain(surface, ((r.right - r.left) as u32, (r.bottom - r.top) as u32), r.left, &tone)?;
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
