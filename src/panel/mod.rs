//! The glass pop-ups above the bar. `Panel` is the window: placement, glass, mouse, keyboard, closing. What it shows is
//! a `View`: `start`, `calendar`, `control`, `tray` or `menu`. A new pop-up only needs a new `View`.

pub mod calendar;
pub mod clips;
mod lunar;
pub mod control;
pub mod emoji;
pub mod menu;
pub mod preview;
pub mod start;
pub mod toasts;
pub mod tray;

use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::System::SystemServices::MK_LBUTTON;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use crate::bar::action::Action;
use crate::render::gpu::{Glass, Gpu, Surface};
use crate::render::ui::{Align, Font, Fonts, Ui, inside, rect};
use crate::system::copied;
use crate::window::{self, Event};

/// What a click leads to.
pub enum Outcome {
    /// Stay open and redraw.
    Keep,
    /// Close, then do this.
    Do(Action),
    /// Do this next to the panel, which stays open.
    Ask(Action),
}

/// Contents of a panel. Coordinates are dip from its top left corner; ids are whatever `paint` gives its buttons.
pub trait View {
    fn size(&self) -> (f32, f32);
    fn paint(&self, ui: &mut Ui);
    fn click(&mut self, id: u32) -> Outcome;
    /// For what is not ours to answer: button `_up` (WM_*BUTTONUP) was released on `_id`. `true`: that was all.
    fn mouse(&mut self, _id: u32, _up: u32, _double: bool) -> bool {
        false
    }
    /// What the right button does on `_id`, next to the panel.
    fn menu(&self, _id: u32) -> Option<Action> {
        None
    }
    /// Corner radius.
    fn radius(&self) -> f32 {
        20.0
    }
    /// The file that button `_id` stands for: it can be dragged into an app.
    fn file(&self, _id: u32) -> Option<String> {
        None
    }
    /// Is `id` a slider?
    fn slides(&self, _id: u32) -> bool {
        false
    }
    /// Slider `id` moved to `at`, 0..1.
    fn slide(&mut self, _id: u32, _at: f32) {}
    /// Current position of slider `id`, for the keyboard.
    fn position(&self, _id: u32) -> f32 {
        0.0
    }
    fn wheel(&mut self, _up: bool) {}
    /// A character was typed. Returns whether it was of use; then Enter presses button 0.
    fn typed(&mut self, _c: char) -> bool {
        false
    }
    /// Where key `_k` leads from button `_from`. `None`: to the next or previous one.
    fn step(&mut self, _from: Option<u32>, _k: VIRTUAL_KEY) -> Option<u32> {
        None
    }
    /// What Enter presses while nothing is lit.
    fn first(&self) -> Option<u32> {
        None
    }
    /// What it shows changed in the background.
    fn refresh(&mut self) {}
    /// The same, returning where button `hover` is now.
    fn refresh_at(&mut self, hover: Option<u32>) -> Option<u32> {
        self.refresh();
        hover
    }
    /// What can be done with `_of`, for a panel that shows that: with the shell's help, pins, files opened lately, removing it.
    fn offer(&mut self, _of: &str, _rows: [Vec<menu::Item>; 4]) {}
    /// Windows to show live, and where. Does not change while the panel is open.
    fn thumbs(&self) -> Vec<(HWND, D2D_RECT_F)> {
        vec![]
    }
    /// Is something moving, so that the next frame is needed too?
    fn moving(&self) -> bool {
        false
    }
}

/// Where a panel goes.
pub enum Place {
    /// Centred on x, its bottom just above y.
    Above(i32, i32),
    /// A corner here, to whichever side there is room.
    Corner(POINT),
    /// Next to this, without covering it: below if there is room, or else above, or at a side.
    Near(RECT),
}

/// Left and bottom of glass `size` next to `r`, `gap` away from it and from the edges of `area`.
fn near(r: RECT, (w, h): (i32, i32), gap: i32, area: RECT) -> (i32, i32) {
    let (first, last) = (area.left + gap, area.right - gap - w);
    let along = r.left.min(last).max(first);
    if r.bottom + gap + h <= area.bottom - gap {
        return (along, r.bottom + gap + h);
    }
    if r.top - gap - h >= area.top + gap {
        return (along, r.top - gap);
    }
    let beside = if r.right + gap <= last { r.right + gap } else { r.left - gap - w };
    (beside.min(last).max(first), (r.bottom + h / 2).min(area.bottom - gap).max(area.top + gap + h))
}

/// `size` as large as it fits into the middle of `r`.
fn centred(r: RECT, size: SIZE) -> RECT {
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    let k = (w / size.cx.max(1) as f32).min(h / size.cy.max(1) as f32);
    let (x, y) = (((w - size.cx as f32 * k) / 2.0) as i32, ((h - size.cy as f32 * k) / 2.0) as i32);
    RECT { left: r.left + x, top: r.top + y, right: r.right - x, bottom: r.bottom - y }
}

/// Something typed on one line.
#[derive(Default)]
struct Field {
    text: String,
    /// All of it: what is typed next replaces it.
    selected: bool,
}

impl Field {
    fn clear(&mut self) {
        *self = Field::default();
    }

    /// `c` was typed; no more than `most` letters fit. Returns whether it was of use.
    fn typed(&mut self, c: char, most: usize) -> bool {
        match c {
            '\u{1}' => { // Ctrl+A
                self.selected = !self.text.is_empty();
                return self.selected;
            }
            '\u{8}' | '\u{7f}' | '\u{16}' => {}
            // A space at the beginning presses what is lit.
            c if c.is_control() || c == ' ' && self.text.is_empty() => return false,
            _ => {}
        }
        let all = std::mem::take(&mut self.selected);
        if all {
            self.text.clear();
        }
        match c {
            '\u{8}' => return self.text.pop().is_some() || all,
            '\u{7f}' => self.text.clear(), // Ctrl+Backspace
            // Ctrl+V
            '\u{16}' => self.text.extend(copied().unwrap_or_default().trim().chars().filter(|c| !c.is_control())),
            c => self.text.push(c),
        }
        if let Some((at, _)) = self.text.char_indices().nth(most) {
            self.text.truncate(at);
        }
        true
    }

    /// With a lens and, while empty, what it is for.
    fn paint(&self, ui: &mut Ui, r: D2D_RECT_F, hint: &str) {
        let h = r.bottom - r.top;
        ui.card(r, h / 2.0);
        ui.ink(0.6);
        ui.text("\u{E721}", Font::Glyph, Align::Center, rect(r.left + 8.0, r.top, 28.0, h));
        let at = rect(r.left + 42.0, r.top, r.right - r.left - 56.0, h);
        if self.text.is_empty() {
            ui.ink(0.55);
            ui.text(hint, Font::Body, Align::Left, at);
        } else {
            self.show(ui, &self.text, at);
        }
    }

    /// `shown` stands for the text.
    fn show(&self, ui: &Ui, shown: &str, r: D2D_RECT_F) {
        if self.selected {
            return ui.selected(shown, Font::Body, r);
        }
        ui.ink(0.95);
        ui.text(&format!("{shown}|"), Font::Body, Align::Left, r);
    }
}

/// Longest search.
const SEARCH: usize = 40;

/// Which of `all` arrow `k` leads to from `from`: the nearest one on that side, straight ahead before sideways.
fn neighbour(from: D2D_RECT_F, all: impl Iterator<Item = (u32, D2D_RECT_F)>, k: VIRTUAL_KEY) -> Option<u32> {
    let mid = |r: &D2D_RECT_F| ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
    let (x, y) = mid(&from);
    all.filter_map(|(id, r)| {
        let (dx, dy) = (mid(&r).0 - x, mid(&r).1 - y);
        let (ahead, aside) = match k {
            VK_LEFT => (-dx, dy),
            VK_RIGHT => (dx, dy),
            VK_UP => (-dy, dx),
            _ => (dy, dx),
        };
        (ahead > 1.0 && (matches!(k, VK_UP | VK_DOWN) || aside.abs() < 20.0)).then_some((id, ahead + 2.0 * aside.abs()))
    })
    .min_by(|a, b| a.1.total_cmp(&b.1))
    .map(|n| n.0)
}

/// Room around the glass for its shadow, dip.
const EDGE: f32 = 22.0;
const GAP: f32 = 9.0;
/// Shown at the latest this long after opening, even without its backdrop.
const TIMER_REVEAL: usize = 1;
/// Looks whether the menu of an app is still there.
const TIMER_MENU: usize = 2;
/// An app has this long to open its menu once it has the focus.
const MENU: Duration = Duration::from_millis(600);

pub struct Panel {
    pub hwnd: HWND,
    /// Shows up without taking the focus, and stays until told to close.
    passive: bool,
    pub dirty: bool,
    surface: Option<Surface>,
    view: Option<Box<dyn View>>,
    /// What it was opened from, so that the same click closes it.
    owner: u32,
    rect: RECT,
    s: f32,
    shown: bool,
    hits: Vec<(D2D_RECT_F, u32)>,
    /// The compositor's handles of `View::thumbs`.
    thumbs: Vec<isize>,
    hover: Option<u32>,
    /// A menu is open for what `hover` says: that stays lit.
    held: bool,
    sliding: Option<u32>,
    /// A file is held down: a click, until the mouse has moved some way from here.
    grabbed: Option<(String, f32, f32)>,
    /// The button that is down now went down for the second time.
    double: bool,
    /// An app was asked for its menu, and since when it has the focus for that: the panel stays as long as the menu.
    asked: bool,
    menu: Option<Instant>,
    /// Wheel movement short of a notch: touchpads send many small ones.
    turn: i32,
}

impl Panel {
    pub fn new(passive: bool) -> Result<Panel> {
        let hwnd = window::create(WS_EX_NOREDIRECTIONBITMAP | if passive { WS_EX_NOACTIVATE } else { Default::default() })?;
        Ok(Panel { hwnd, passive, dirty: false, surface: None, view: None, owner: 0, rect: RECT::default(), s: 1.0, shown: false, hits: vec![], thumbs: vec![], hover: None, held: false, sliding: None, grabbed: None, double: false, asked: false, menu: None, turn: 0 })
    }

    pub fn owner(&self) -> Option<u32> {
        self.view.as_ref().map(|_| self.owner)
    }

    /// Lay the panel out within `area`. It shows itself once the desktop behind it was captured.
    pub fn open(&mut self, view: Box<dyn View>, owner: u32, gpu: &Gpu, area: RECT, place: Place, s: f32) -> Result<()> {
        self.close();
        let (w, h) = view.size();
        // On a low screen the whole panel shrinks rather than losing its top.
        let floor = if let Place::Above(_, y) = place { y } else { area.bottom };
        let s = s.min((floor - area.top) as f32 / (h + 2.0 * GAP));
        let (pw, ph) = (((w + 2.0 * EDGE) * s).ceil() as i32, ((h + 2.0 * EDGE) * s).ceil() as i32);
        // The shadow may leave the screen, the glass keeps its distance.
        let slack = ((EDGE - GAP) * s) as i32;
        let (left, bottom) = match place {
            Place::Above(x, y) => (x - pw / 2, y - (GAP * s) as i32 + (EDGE * s) as i32),
            Place::Corner(p) => {
                let (edge, w, h) = ((EDGE * s) as i32, (w * s) as i32, (h * s) as i32);
                let left = if p.x + w > area.right { p.x - w } else { p.x };
                let bottom = if p.y + h > area.bottom { p.y } else { p.y + h };
                (left - edge, (bottom + edge).max(area.top + ph - slack))
            }
            Place::Near(r) => {
                let edge = (EDGE * s) as i32;
                let (left, bottom) = near(r, ((w * s) as i32, (h * s) as i32), (GAP * s) as i32, area);
                (left - edge, bottom + edge)
            }
        };
        let left = left.min(area.right - pw + slack).max(area.left - slack);
        self.rect = RECT { left, top: bottom - ph, right: left + pw, bottom };
        (self.asked, self.menu, self.grabbed) = (false, None, None);
        (self.s, self.owner, self.hover, self.held, self.sliding, self.turn) = (s, owner, None, false, None, 0);
        self.surface = Some(gpu.surface(self.hwnd)?);
        self.view = Some(view);
        self.dirty = true;
        unsafe {
            SetWindowPos(self.hwnd, Some(HWND_TOPMOST), left, bottom - ph, pw, ph, SWP_NOACTIVATE)?;
            SetTimer(Some(self.hwnd), TIMER_REVEAL, 250, None);
        }
        Ok(())
    }

    pub fn close(&mut self) {
        if self.view.take().is_some() {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_REVEAL);
                let _ = KillTimer(Some(self.hwnd), TIMER_MENU);
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            // Its buffers are not kept for next time.
            (self.surface, self.shown, self.dirty) = (None, false, false);
            self.hits.clear();
            for t in self.thumbs.drain(..) {
                let _ = unsafe { DwmUnregisterThumbnail(t) };
            }
        }
    }

    /// Have the compositor put the live windows in their places.
    fn show_thumbs(&mut self) {
        for (window, r) in self.view.iter().flat_map(|v| v.thumbs()) {
            unsafe {
                let Ok(t) = DwmRegisterThumbnail(self.hwnd, window) else { continue };
                self.thumbs.push(t);
                let px = |v: f32| ((v + EDGE) * self.s).round() as i32;
                let place = RECT { left: px(r.left), top: px(r.top), right: px(r.right), bottom: px(r.bottom) };
                let how = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                    rcDestination: DwmQueryThumbnailSourceSize(t).map_or(place, |s| centred(place, s)),
                    opacity: 255,
                    fVisible: true.into(),
                    ..Default::default()
                };
                let _ = DwmUpdateThumbnailProperties(t, &how);
            }
        }
    }

    /// Show it as soon as the glass has something to show. `changed`: so did what is behind it.
    pub fn backdrop(&mut self, gpu: &Gpu, fonts: &Fonts, light: bool, seen: &RECT, changed: bool) {
        if self.view.is_some() && !self.shown && gpu.covers(seen) {
            self.reveal(gpu, fonts, light);
        }
        self.dirty |= self.shown && changed;
    }

    pub fn reveal(&mut self, gpu: &Gpu, fonts: &Fonts, light: bool) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_REVEAL);
        }
        if self.shown || self.view.is_none() {
            return;
        }
        self.shown = true;
        if self.paint(gpu, fonts, light).is_err() {
            return self.close();
        }
        self.show_thumbs();
        if let Some(s) = &self.surface {
            // The live windows do not rise with it.
            let _ = gpu.appear(s, if self.thumbs.is_empty() { 12.0 * self.s } else { 0.0 });
        }
        unsafe {
            let _ = ShowWindow(self.hwnd, if self.passive { SW_SHOWNOACTIVATE } else { SW_SHOW });
            if !self.passive {
                let _ = SetForegroundWindow(self.hwnd);
            }
        }
    }

    pub fn refresh(&mut self) {
        if let Some(v) = &mut self.view {
            self.hover = v.refresh_at(self.hover);
            self.dirty = true;
        }
    }

    pub fn offer(&mut self, of: &str, rows: [Vec<menu::Item>; 4]) {
        if let Some(v) = &mut self.view {
            v.offer(of, rows);
            self.dirty = true;
        }
    }

    /// The menu asked for is gone, or never came: be a panel in use again, or close if something else is in use now.
    fn menu_over(&mut self) {
        let _ = unsafe { KillTimer(Some(self.hwnd), TIMER_MENU) };
        (self.asked, self.menu) = (false, None);
        self.hold(false);
        if unsafe { GetForegroundWindow() } != self.hwnd {
            self.close();
        }
    }

    /// What it shows no longer has the height it was opened with. Not to be changed next to a menu.
    pub fn outgrown(&self) -> bool {
        self.menu.is_none() && self.view.as_ref().is_some_and(|v| ((v.size().1 + 2.0 * EDGE) * self.s).ceil() as i32 != self.rect.bottom - self.rect.top)
    }

    /// Keep what was pressed last lit while there is a menu for it, or no longer.
    pub fn hold(&mut self, on: bool) {
        if self.held && !on {
            self.hover = None;
        }
        self.dirty |= self.held != on && self.shown;
        self.held = on;
    }

    /// The upper edge of the button under the mouse, in its middle, on the screen.
    pub fn spot(&self) -> Option<POINT> {
        let r = self.hits.iter().find(|h| Some(h.1) == self.hover)?.0;
        let px = |v: f32| ((v + EDGE) * self.s) as i32;
        Some(POINT { x: self.rect.left + px((r.left + r.right) / 2.0), y: self.rect.top + px(r.top) })
    }

    /// `rect` without the room for the shadow.
    pub fn glass(&self) -> RECT {
        let (r, edge) = (self.rect, (EDGE * self.s) as i32);
        RECT { left: r.left + edge, top: r.top + edge, right: r.right - edge, bottom: r.bottom - edge }
    }

    pub fn rect(&self) -> RECT {
        self.rect
    }

    pub fn visible(&self) -> bool {
        self.shown
    }

    pub fn paint(&mut self, gpu: &Gpu, fonts: &Fonts, light: bool) -> Result<()> {
        self.dirty = self.view.as_ref().is_some_and(|v| v.moving());
        let (Some(view), Some(surface)) = (&self.view, &mut self.surface) else { return Ok(()) };
        let (s, (w, h)) = (self.s, view.size());
        let size = ((self.rect.right - self.rect.left) as u32, (self.rect.bottom - self.rect.top) as u32);
        let glass = Glass {
            pill: [size.0 as f32 / 2.0, size.1 as f32 / 2.0, w * s / 2.0, h * s / 2.0],
            opt: [view.radius() * s, s, 0.0, 1.55],
            // More tint than the bar: this one is read, not glanced at.
            tint: if light { [0.96, 0.97, 1.0, 0.66] } else { [0.08, 0.09, 0.11, 0.64] },
            ..Default::default()
        };
        let mut hits = vec![];
        gpu.render(surface, size, (self.rect.left, self.rect.top), &[glass], &[], true, |c, brush| unsafe {
            c.SetTransform(&windows_numerics::Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: s, M31: EDGE * s, M32: EDGE * s });
            let mut ui = Ui { c, brush, fonts, light, hover: self.hover, hits: vec![] };
            view.paint(&mut ui);
            hits = ui.hits;
            c.SetTransform(&windows_numerics::Matrix3x2::identity());
        })?;
        self.hits = hits;
        Ok(())
    }

    fn at(&self, e: &Event) -> (f32, f32) {
        let p = e.point();
        (p.x as f32 / self.s - EDGE, p.y as f32 / self.s - EDGE)
    }

    fn slide(&mut self, id: u32, x: f32) {
        if let (Some((r, _)), Some(v)) = (self.hits.iter().find(|h| h.1 == id), &mut self.view) {
            v.slide(id, ((x - r.left) / (r.right - r.left)).clamp(0.0, 1.0));
            self.dirty = true;
        }
    }

    fn press(&mut self, id: u32) -> Option<Action> {
        self.dirty = true;
        match self.view.as_mut()?.click(id) {
            Outcome::Keep => None,
            Outcome::Ask(a) => {
                self.hover = Some(id);
                Some(a)
            }
            Outcome::Do(a) => {
                self.close();
                Some(a)
            }
        }
    }

    pub fn handle(&mut self, e: &Event) -> Option<Action> {
        let (x, y) = self.at(e);
        let view = self.view.as_mut()?;
        match e.msg {
            WM_MOUSEMOVE if let Some((_, x0, y0)) = self.grabbed && (x - x0).hypot(y - y0) > 5.0 => {
                let file = self.grabbed.take().filter(|_| e.w.0 & MK_LBUTTON.0 as usize != 0)?.0;
                let _ = unsafe { ReleaseCapture() };
                return Some(Action::DragFile(file));
            }
            WM_MOUSELEAVE | WM_MOUSEMOVE if self.held => {}
            WM_MOUSELEAVE => {
                (self.hover, self.dirty) = (None, true);
            }
            WM_MOUSEMOVE => {
                let _ = unsafe { TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 }) };
                if let Some(id) = self.sliding {
                    self.slide(id, x);
                    return None;
                }
                let over = self.hits.iter().rev().find(|h| inside(&h.0, x, y)).map(|h| h.1);
                if over != self.hover {
                    self.hover = over;
                    self.dirty = true;
                }
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                self.double = e.msg == WM_LBUTTONDBLCLK;
                let id = self.hits.iter().rev().find(|h| inside(&h.0, x, y)).map(|h| h.1);
                if let Some(id) = id.filter(|id| view.slides(*id)) {
                    self.sliding = Some(id);
                    unsafe { SetCapture(self.hwnd) };
                    self.slide(id, x);
                } else if let Some(file) = id.and_then(|id| view.file(id)) {
                    self.grabbed = Some((file, x, y));
                    // Moved quickly, it is outside by the next message.
                    unsafe { SetCapture(self.hwnd) };
                }
            }
            WM_LBUTTONUP => {
                let double = std::mem::take(&mut self.double);
                if self.grabbed.take().is_some() {
                    let _ = unsafe { ReleaseCapture() };
                }
                if self.sliding.take().is_some() {
                    let _ = unsafe { ReleaseCapture() };
                    return None;
                }
                let (w, h) = view.size();
                if x < 0.0 || y < 0.0 || x > w || y > h {
                    if !self.passive {
                        self.close(); // the shadow: outside, to the eye
                    }
                    return None;
                }
                let id = self.hits.iter().rev().find(|h| inside(&h.0, x, y)).map(|h| h.1)?;
                if !view.slides(id) && !view.mouse(id, e.msg, double) {
                    return self.press(id);
                }
            }
            WM_RBUTTONUP | WM_MBUTTONUP => {
                let id = self.hits.iter().rev().find(|h| inside(&h.0, x, y)).map(|h| h.1)?;
                if view.mouse(id, e.msg, false) {
                    (self.asked, self.hover, self.dirty) = (e.msg == WM_RBUTTONUP, Some(id), true);
                    return None;
                }
                if e.msg == WM_MBUTTONUP {
                    return None;
                }
                let action = view.menu(id)?;
                (self.hover, self.dirty) = (Some(id), true);
                return Some(action);
            }
            WM_MOUSEWHEEL => {
                self.turn += (e.w.0 >> 16) as i16 as i32;
                let notches = self.turn / WHEEL_DELTA as i32;
                self.turn %= WHEEL_DELTA as i32;
                (0..notches.abs()).for_each(|_| view.wheel(notches > 0));
                if notches != 0 {
                    // Something else is under the mouse now.
                    (self.hover, self.dirty) = (None, true);
                }
            }
            WM_CHAR => match char::from_u32(e.w.0 as u32) {
                Some(c) if view.typed(c) => (self.hover, self.dirty) = (Some(0), true),
                Some(' ') => return self.hover.filter(|id| !view.slides(*id)).and_then(|id| self.press(id)),
                _ => {}
            },
            WM_KEYDOWN => return self.key(VIRTUAL_KEY(e.w.0 as u16)),
            WM_ACTIVATE if self.menu.is_some() => {
                if unsafe { GetForegroundWindow() } == self.hwnd {
                    self.menu_over();
                }
            }
            WM_ACTIVATE if self.asked && e.w.0 as u32 & 0xFFFF == WA_INACTIVE => {
                self.menu = Some(Instant::now());
                self.hold(true);
                unsafe { SetTimer(Some(self.hwnd), TIMER_MENU, 80, None) };
            }
            WM_TIMER if e.w.0 == TIMER_MENU && self.menu.is_some_and(|t| t.elapsed() > MENU) && !window::menu_above(self.hwnd) => self.menu_over(),
            // Late news from an earlier opening do not count: check who is in front now.
            WM_ACTIVATE if self.shown && !self.passive && e.w.0 as u32 & 0xFFFF == WA_INACTIVE && unsafe { GetForegroundWindow() } != self.hwnd => self.close(),
            _ => {}
        }
        None
    }

    /// Arrows or Tab walk through the buttons, Enter or Space (`WM_CHAR`) presses, left and right move a slider, Esc closes.
    fn key(&mut self, k: VIRTUAL_KEY) -> Option<Action> {
        let view = self.view.as_mut()?;
        let slider = self.hover.filter(|id| view.slides(*id));
        match (k, slider) {
            (VK_ESCAPE, _) => self.close(),
            (VK_PRIOR | VK_NEXT, _) => view.wheel(k == VK_PRIOR),
            (VK_LEFT | VK_RIGHT, Some(id)) => {
                let step = if k == VK_RIGHT { 0.05 } else { -0.05 };
                view.slide(id, (view.position(id) + step).clamp(0.0, 1.0));
            }
            _ if let Some(id) = view.step(self.hover, k) => self.hover = Some(id),
            (VK_DOWN | VK_RIGHT | VK_TAB | VK_UP | VK_LEFT, _) if !self.hits.is_empty() => {
                let n = self.hits.len();
                let now = self.hits.iter().position(|h| Some(h.1) == self.hover);
                let next = match (now, matches!(k, VK_UP | VK_LEFT)) {
                    (None, false) => 0,
                    (None, true) => n - 1,
                    (Some(i), false) => (i + 1) % n,
                    (Some(i), true) => (i + n - 1) % n,
                };
                self.hover = Some(self.hits[next].1);
            }
            (VK_RETURN, None) => return self.hover.or(view.first()).and_then(|id| self.press(id)),
            _ => return None,
        }
        self.dirty = true;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_in_a_field() {
        let mut f = Field::default();
        let mut go = |keys: &str| {
            let used = keys.chars().map(|c| f.typed(c, 8)).last().unwrap();
            (f.text.clone(), f.selected, used)
        };
        assert_eq!(go(" "), ("".into(), false, false));
        assert_eq!(go("\u{1}"), ("".into(), false, false), "nothing to select");
        assert_eq!(go("tim đỏ"), ("tim đỏ".into(), false, true));
        assert_eq!(go("\u{1}"), ("tim đỏ".into(), true, true));
        assert_eq!(go("\r"), ("tim đỏ".into(), true, false), "Enter is not for the field");
        assert_eq!(go("\u{8}"), ("".into(), false, true));
        assert_eq!(go("nha\u{1}x"), ("x".into(), false, true));
        assert_eq!(go("1234567890"), ("x1234567".into(), false, true));
    }

    #[test]
    fn next_to_what_is_typed() {
        let area = RECT { left: 0, top: 0, right: 2560, bottom: 1370 };
        let caret = |x, y| RECT { left: x, top: y, right: x + 2, bottom: y + 20 };
        let go = |r| near(r, (380, 500), 10, area);
        assert_eq!(go(caret(700, 200)), (700, 730), "below");
        assert_eq!(go(caret(700, 1200)), (700, 1190), "above");
        assert_eq!(go(caret(2500, 200)), (2170, 730), "all of it on the screen");
        // No room below or above on a low one: at the side, and never over the caret.
        let low = RECT { bottom: 700, ..area };
        let (left, bottom) = near(caret(700, 340), (380, 500), 10, low);
        assert!(left > 702 && bottom <= 690 && bottom - 500 >= 10);
        let (left, _) = near(caret(2400, 340), (380, 500), 10, low);
        assert!(left + 380 < 2400);
        // On a screen to the left of the main one.
        let left = RECT { left: -1920, top: 0, right: 0, bottom: 1000 };
        assert_eq!(near(caret(-1900, 100), (380, 500), 10, left), (-1900, 630));
    }
}
