//! The bar itself: its state, how it reacts to the mouse and to Windows, and when it draws.
//!
//! Two windows: `view` shows the glass and lets every click through; `input` is an invisible strip on top of the
//! pill that takes the mouse, so the shadow and tooltip area never block the apps behind.

pub mod action;
mod all;
mod flight;
pub mod layout;
mod paint;
mod strip;

use std::collections::{HashMap, HashSet};
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::SystemServices::MK_LBUTTON;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use crate::panel::calendar::Calendar;
use crate::panel::clips::Clips;
use crate::panel::control::Control;
use crate::panel::emoji::{self, Emoji};
use crate::panel::menu::{Item, Menu};
use crate::panel::preview::Preview;
use crate::panel::start::{self, Start};
use crate::panel::toasts::Toasts;
use crate::panel::tray::Tray;
use crate::panel::{Panel, Place, View};
use crate::render::capture::{WM_BACKDROP, union};
use crate::render::gpu::{GLIDE, Glass, Gpu, Surface};
use crate::render::signs::WM_SIGNS;
use crate::render::ui::{Fonts, Ui, light_theme};
use crate::system::apps::{self, App, Icon, Ident, WM_ICONS};
use crate::system::brightness;
use crate::system::caret;
use crate::system::clips::WM_CLIPS;
use crate::system::controls::{WM_CONTROLS, power};
use crate::system::drop::{self, WM_DRAG, WM_GIVEN};
use crate::system::screenshot::{self, WM_SHOT};
use crate::system::find::WM_FOUND;
use crate::system::insert;
use crate::system::speaker::{self, Speaker, WM_SPEAKER};
use crate::system::start::{self as entries, WM_ENTRIES};
use crate::system::toasts::{self, WM_TOASTS};
use crate::system::tray::{self, WM_TRAY};
use crate::system::verbs::{self, Options, WM_VERBS};
use crate::system::{autostart, open, open_with, playing, press, taskbar, warn, winkey};
use crate::update::WM_UPDATE;
use crate::window::{self, Event};
use action::Action;
pub use all::Bars;
use flight::Flights;
use layout::*;
use strip::Strip;

const TIMER_REFRESH: usize = 1;
const TIMER_MINUTE: usize = 2;
const TIMER_COVER: usize = 3;
const TIMER_SPRING: usize = 4;
const TIMER_SHOT: usize = 5;
const TIMER_TONE: usize = 6;
/// Read what the Start panel shows before it is first opened.
const TIMER_AHEAD: usize = 7;
/// The shell takes too long to say what can be done with an app.
const TIMER_VERBS: usize = 8;
/// The mouse has rested on an app long enough to show its windows / has left both for long enough to hide them.
const TIMER_PEEK: usize = 9;
const TIMER_UNPEEK: usize = 10;
/// A file is being dragged out of the panel.
const TIMER_GIVE: usize = 11;
/// While something fills the screen: is the mouse at the edge? And after it: the bar has slid out of sight.
const TIMER_EDGE: usize = 12;
const TIMER_GONE: usize = 13;
/// The mouse has to stay at the edge for this long to call the bar, and away from it for that long to send it off.
const CALL: Duration = Duration::from_millis(180);
const LEAVE: Duration = Duration::from_millis(400);
/// Above the strip the bar's glass sees its colour already this far up, dip: what scrolls there must not flicker in the
/// bar's upper rim. Tooltips are higher.
const CALM: f32 = 20.0;
/// How far to drag the button of the control centre from silence to the loudest, dip.
const LOUDEST: f32 = 200.0;

// Which panel is open, so that a second click on its button closes it.
const CALENDAR: u32 = 1;
const CONTROL: u32 = 2;
const MENU: u32 = 3;
const TOASTS: u32 = 4;
const START: u32 = 5;
const POPUP: u32 = 6;
const PREVIEW: u32 = 7;
const TRAY: u32 = 8;
const CLIPS: u32 = 9;
const EMOJI: u32 = 10;

/// What a bar wants done that may concern the one on another screen.
enum Cross {
    Minimize(HWND),
    /// Bring up a window, out of its icon if it is minimized.
    Bring(HWND),
    /// A window's picture is almost back in its place, in this layer of pictures.
    Back(HWND, HWND),
    Desktop,
    /// An app has a notification / the user has seen to it.
    Told(Ident),
    Seen(Ident),
    /// The pins were changed.
    Pins,
    /// The taskbar of Windows came or went.
    Layout,
}

/// The button of the control centre, held down: a click, until it moves far enough to be about the volume.
struct Held {
    /// Where on the screen it began, and how loud it was.
    from: i32,
    level: f32,
    moved: bool,
}

/// An app's icon with the left button down on it: a click, until it moves far enough to be put elsewhere.
struct Carry {
    id: Ident,
    /// Where on the screen it began.
    from: POINT,
    moved: bool,
    /// How far from the middle of the icon the mouse has it.
    grip: f32,
    /// The middle of the icon now, from the pill's left edge.
    at: f32,
    /// The order until then.
    before: Vec<Ident>,
}

pub struct Bar {
    /// The one with the tray and all that there is only one of.
    main: bool,
    mon: HMONITOR,
    dpi: u32,
    out: Vec<Cross>,
    /// Pictures of windows stay in place: Windows is still bringing back all of them.
    hold: bool,
    /// The bars are out of screenshots again.
    shot_over: bool,
    view: HWND,
    input: HWND,
    panel: Panel,
    /// A menu next to the Start panel. It never takes the focus: keys go to the panel, and from there to it.
    popup: Panel,
    /// The app a menu was asked for, and where, until the shell has answered.
    asked: Option<(String, POINT)>,
    /// What the shell said about the app chosen in the Start panel.
    offered: Option<Options>,
    /// The same for a menu of an app on the bar: its identity, and where its icon is.
    asked_here: Option<(Ident, i32)>,
    /// The windows of the app under the mouse.
    preview: Panel,
    /// That app, from when the mouse is on it, and the windows shown.
    peek: Option<Ident>,
    peeked: Vec<HWND>,
    /// The mouse is on neither: TIMER_UNPEEK runs.
    leaving: bool,
    /// Notifications.
    banner: Panel,
    strip: Strip,
    flights: Flights,
    strip_dirty: bool,
    /// A look at the windows above is due.
    cover_due: bool,
    still: bool,
    gpu: Option<Gpu>,
    surface: Option<Surface>,
    wic: IWICImagingFactory,
    dw: IDWriteFactory,
    /// For the bar in px, for panels in dip.
    fonts: Option<Fonts>,
    panel_fonts: Fonts,
    /// Where somebody was typing when the clipboard or the emoji were asked for.
    typed_at: RECT,
    monitor: RECT,
    s: f32,
    light: bool,
    apps: Vec<App>,
    idents: apps::Idents,
    flashing: HashSet<isize>,
    /// The tray icon that is on the bar, if any, with its bitmap once drawn.
    tray: Vec<(tray::Icon, Option<ID2D1Bitmap>)>,
    /// There are others, for the panel.
    overflow: bool,
    double: bool,
    /// Something is being dragged over the bar; with files in it.
    drag: Option<bool>,
    /// The volume. Only on the main screen.
    speaker: Option<Speaker>,
    /// That button is held down.
    held: Option<Held>,
    carry: Option<Carry>,
    /// What was held is back in its place, but the button is still down: letting it go is no click.
    spent: bool,
    /// Apps with a notification since they were last in front.
    unread: Vec<Ident>,
    /// The notifications shown last, by app, title and text.
    told: Vec<(String, String, String)>,
    /// Wheel movement short of a notch: touchpads send many small ones.
    turn: i32,
    foreground: HWND,
    base: Vec<Slot>,
    width: f32,
    /// Slots as last drawn (hit testing).
    shown: Vec<Slot>,
    /// Window rect on screen, and the resting pill's left edge inside it.
    win: RECT,
    left: f32,
    /// What the bar's glass can see.
    seen: RECT,
    mouse: (f32, f32),
    hover: bool,
    /// How far the magnification wave is up, 0..1.
    amount: f32,
    /// The small button under the mouse, and how lit it is, 0..1.
    hot: Option<Kind>,
    heat: f32,
    last: Instant,
    tip: Option<(Kind, String)>,
    visible: bool,
    /// Something fills the screen, such as a film: the bar is only there while `called`, and nothing else of ours is.
    full: bool,
    called: bool,
    /// Since when the mouse is where that is about to change.
    edge: Option<Instant>,
    dirty: bool,
}

/// Move `v` towards `goal`, closing the gap in about `time` seconds.
fn ease(v: f32, goal: f32, dt: f32, time: f32) -> f32 {
    let v = v + (goal - v) * (1.0 - (-dt / time).exp());
    if (goal - v).abs() < 0.004 { goal } else { v }
}

fn clip(a: RECT, to: RECT) -> RECT {
    RECT { left: a.left.max(to.left), top: a.top.max(to.top), right: a.right.min(to.right), bottom: a.bottom.min(to.bottom) }
}

impl Bar {
    /// `still`: one background picture instead of the live one; the bar then shows in screenshots.
    /// `mon`: a screen other than the main one.
    fn new(mut still: bool, mon: Option<HMONITOR>) -> Result<Bar> {
        unsafe {
            let view = window::create(WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP)?;
            let input = window::create(WS_EX_NOACTIVATE | WS_EX_LAYERED)?;
            let panel = Panel::new(false)?;
            let banner = Panel::new(true)?;
            let popup = Panel::new(true)?;
            let preview = Panel::new(true)?;
            let strip = Strip::new()?;
            SetLayeredWindowAttributes(input, COLORREF(0), 1, LWA_ALPHA)?;
            // The glass must see what is behind the bar, not the bar itself. Before Windows 10 2004 that is not
            // possible, and one picture has to do.
            if !still {
                still = !screenshot::exclude(input, &[view, input, panel.hwnd, popup.hwnd, preview.hwnd, banner.hwnd, strip.hwnd]);
            }
            let _ = RegisterShellHookWindow(input);
            let _ = drop::accept(input);
            if mon.is_none() {
                let _ = RegisterHotKey(Some(input), 1, MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, VK_R.0 as u32);
                flight::watch(input);
            }
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Bar {
                main: mon.is_none(),
                mon: mon.unwrap_or_default(),
                dpi: 96,
                out: vec![],
                hold: false,
                shot_over: false,
                view,
                input,
                panel,
                popup,
                asked: None,
                offered: None,
                asked_here: None,
                preview,
                peek: None,
                peeked: vec![],
                leaving: false,
                banner,
                strip,
                flights: Flights::new(view)?,
                strip_dirty: false,
                cover_due: false,
                still,
                gpu: None,
                surface: None,
                wic: CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?,
                panel_fonts: Fonts::new(&dw, 1.0)?,
                typed_at: RECT::default(),
                dw,
                fonts: None,
                monitor: RECT::default(),
                s: 0.0,
                light: light_theme(),
                apps: apps::load_pins(),
                idents: Default::default(),
                flashing: HashSet::new(),
                tray: vec![],
                overflow: false,
                double: false,
                drag: None,
                speaker: None,
                held: None,
                carry: None,
                spent: false,
                unread: vec![],
                told: vec![],
                turn: 0,
                foreground: HWND::default(),
                base: vec![],
                width: 0.0,
                shown: vec![],
                win: RECT::default(),
                left: 0.0,
                seen: RECT::default(),
                mouse: (0.0, 0.0),
                hover: false,
                amount: 0.0,
                hot: None,
                heat: 0.0,
                last: Instant::now(),
                tip: None,
                visible: true,
                full: false,
                called: false,
                edge: None,
                dirty: true,
            })
        }
    }

    /// Put the bar on screen.
    fn start(&mut self) -> Result<()> {
        if self.still {
            std::thread::sleep(std::time::Duration::from_millis(300)); // let the hidden taskbar leave the picture
        }
        self.display_changed()?;
        let since = Instant::now();
        while self.still && !self.gpu.as_ref().is_some_and(|g| g.covers(&self.seen)) && since.elapsed().as_secs() < 2 {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        self.show(self.visible);
        if self.main {
            tray::start(self.input);
            toasts::start(self.input);
            crate::update::start(self.input);
            winkey::start(self.input);
            self.speaker = Some(Speaker::start(self.input));
        }
        arm_minute(self.input);
        Ok(())
    }

    /// Leave nothing half done in other apps' windows.
    fn end(&mut self) {
        self.flights.clear().into_iter().for_each(raise);
    }

    fn all_windows(&self) -> [HWND; 8] {
        [self.view, self.input, self.panel.hwnd, self.popup.hwnd, self.preview.hwnd, self.banner.hwnd, self.strip.hwnd, self.flights.sky]
    }

    fn owns(&self, h: HWND) -> bool {
        self.all_windows().contains(&h)
    }

    /// Its screen is gone.
    fn dismantle(mut self) {
        self.end();
        for p in [&mut self.panel, &mut self.popup, &mut self.preview, &mut self.banner] {
            p.close();
        }
        drop::refuse(self.input);
        // What draws into the windows goes before them.
        (self.surface, self.gpu) = (None, None);
        self.strip.hide();
        self.all_windows().into_iter().for_each(|h| _ = unsafe { DestroyWindow(h) });
    }

    /// Is there anything to draw?
    fn busy(&self) -> bool {
        self.dirty || self.strip_dirty || self.animating() || [&self.panel, &self.popup, &self.preview, &self.banner].iter().any(|p| p.dirty && p.visible())
    }

    fn animating(&self) -> bool {
        self.visible && (self.flights.active() || self.strip.turning() || self.amount != self.wave() || self.heat != self.hot.is_some() as u8 as f32 || self.apps.iter().any(|a| a.bounce.is_some() || a.shift != 0.0))
    }

    /// Icons rise only while the mouse is among them: over the small buttons they would crowd what is being aimed at.
    fn wave(&self) -> f32 {
        let end = self.shown.iter().find(|s| s.kind == Kind::Sep).map_or(0.0, |s| s.x);
        (self.hover && self.carried().is_none() && self.mouse.0 - self.left < end) as u8 as f32
    }

    fn slots(&self, s: f32) -> (Vec<Slot>, f32) {
        let status = if power().is_some() { SPEAKER + BATTERY } else { SPEAKER };
        slots(self.apps.len(), self.overflow, self.tray.len(), self.main.then_some(status), s)
    }

    fn drop_bitmaps(&mut self) {
        self.apps.iter_mut().for_each(|a| a.icon = Icon::Unknown);
        self.tray.iter_mut().for_each(|t| t.1 = None);
    }

    fn tray_changed(&mut self) {
        let (kept, others) = tray::split();
        let overflow = !others.is_empty();
        let mut old = std::mem::take(&mut self.tray);
        let before = (old.len(), self.overflow);
        let mut redraw = false;
        self.tray = kept
            .into_iter()
            .map(|i| {
                // Same picture: keep the bitmap. Apps update tooltips far more often than icons.
                let kept = old.iter_mut().find(|o| matches!((&o.0.image, &i.image), (Some(a), Some(b)) if Arc::ptr_eq(a, b))).and_then(|o| o.1.take());
                redraw |= kept.is_none();
                (i, kept)
            })
            .collect();
        self.overflow = overflow;
        if before != (self.tray.len(), overflow) {
            self.layout();
        }
        self.dirty |= redraw;
        if self.panel.owner() == Some(TRAY) {
            self.panel.refresh();
            if !overflow {
                self.close_panel();
            } else if self.panel.outgrown() {
                self.open_tray();
            }
        }
    }

    /// (Re)build everything that depends on the display: monitor, scale, device.
    fn display_changed(&mut self) -> Result<()> {
        unsafe {
            if self.main {
                self.mon = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
            }
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(self.mon, &mut info);
            self.monitor = info.rcMonitor;
            self.drop_bitmaps(); // they belong to the old device
            self.panel.close();
            self.popup.close();
            self.preview.close();
            self.banner.close();
            self.strip.hide();
            self.flights.clear().into_iter().for_each(raise);
            (self.surface, self.gpu) = (None, None);
            let gpu = Gpu::new(self.input, self.mon, self.still)?;
            self.surface = Some(gpu.surface(self.view)?);
            self.gpu = Some(gpu);
            if !self.visible {
                self.show(false); // the new capture starts paused too
            }
            self.win = RECT::default();
            self.refresh();
            self.layout();
            self.show_toasts();
        }
        if self.main {
            brightness::look(Duration::from_secs(2));
        }
        Ok(())
    }

    fn layout(&mut self) {
        if self.gpu.is_none() {
            return;
        }
        let dx = self.dpi_now();
        self.dpi = dx;
        let mut s = dx as f32 / 96.0;
        let m = self.monitor;
        let room = (m.right - m.left) as f32 - 2.0 * SIDE * s;
        // Too many apps for the screen: everything shrinks to fit.
        s *= (room / self.slots(s).1).min(1.0);
        if s != self.s {
            self.s = s;
            self.fonts = None;
            if self.main {
                unsafe { SetTimer(Some(self.input), TIMER_AHEAD, 3000, None) };
            }
            self.apps.iter_mut().for_each(|a| a.icon = Icon::Unknown);
        }
        (self.base, self.width) = self.slots(s);

        let w = (self.width + 2.0 * SIDE * s).ceil() as i32;
        let h = ((ABOVE + BAR + MARGIN) * s).ceil() as i32;
        let x = (m.left + m.right - w) / 2;
        // Next to a visible Windows taskbar the bar sits above it.
        let mut bottom = m.bottom;
        if !taskbar::hidden() {
            let mut t = RECT::default();
            if unsafe { GetWindowRect(taskbar::on(self.mon), &mut t) }.is_ok() && t.bottom == m.bottom && t.top > m.top {
                bottom = t.top;
            }
        }
        let win = RECT { left: x, top: bottom - h, right: x + w, bottom };
        self.left = (w as f32 - self.width) / 2.0;
        if win != self.win {
            // The Start panel is in the middle of the screen, however wide the bar.
            let stays = self.panel.owner() == Some(START) && win.top == self.win.top;
            self.win = win;
            let _ = unsafe { SetWindowPos(self.view, Some(HWND_TOPMOST), win.left, win.top, w, h, SWP_NOACTIVATE) };
            // The glass sees the pill at its widest and the tooltips, plus how far the rims bend light.
            let edge = (SIDE * s * 0.4) as i32;
            // One picture for good: tall enough for the panels too.
            self.seen = if self.still { RECT { top: (bottom - (800.0 * s) as i32).max(m.top), bottom, ..m } } else { clip(RECT { left: win.left + edge, right: win.right - edge, ..win }, m) };
            if !stays {
                self.panel.close(); // it was placed for the old layout
                self.popup.close();
                self.preview.close();
            }
        }
        self.place_input();
        self.cover();
        self.look();
        self.dirty = true;
    }

    fn dpi_now(&self) -> u32 {
        let (mut x, mut y) = (96, 96);
        let _ = unsafe { GetDpiForMonitor(self.mon, MDT_EFFECTIVE_DPI, &mut x, &mut y) };
        x
    }

    /// Capture what is behind everything on screen now.
    fn look(&self) {
        let Some(gpu) = &self.gpu else { return };
        let mut r = self.seen;
        for p in [&self.panel, &self.popup, &self.preview, &self.banner] {
            if p.owner().is_some() {
                r = union(r, clip(p.rect(), self.monitor));
            }
        }
        gpu.watch(r, self.strip.rect.map(|s| s.top));
    }

    /// Other windows over `view` would cut off the grown icons, and the strip would hide the bar.
    fn keep_on_top(&self) {
        if self.visible {
            for h in [self.view, self.input] {
                window::keep_on_top(h);
            }
        }
    }

    /// Fill the edge below the windows, or stop doing so.
    fn cover(&mut self) {
        self.keep_on_top();
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = unsafe { GetMonitorInfoW(self.mon, &mut info) };
        let (m, edge) = (info.rcMonitor, info.rcWork.bottom);
        // Only the edge this bar stands in for the Windows taskbar on.
        self.flights.ground = (!self.full && taskbar::hidden() && edge < m.bottom).then_some(RECT { top: edge, ..m });
        let behind = self.flights.ground.and_then(|_| apps::cover_bottom(&m, edge));
        let on = behind.is_some();
        if self.strip.place(on.then_some(RECT { top: edge, ..m }), behind.unwrap_or_default()) {
            self.look();
            (self.dirty, self.strip_dirty, self.panel.dirty) = (true, true, true);
        }
    }

    /// The strip that takes the mouse: the pill down to the screen edge, plus the grown icons while hovered.
    fn place_input(&self) {
        let (side, up) = if self.hover { (CELL * self.s, ICON * GROW * self.s) } else { (0.0, 0.0) };
        let l = self.win.left + (self.left - side) as i32;
        let t = self.win.top + (ABOVE * self.s - up) as i32;
        let _ = unsafe { SetWindowPos(self.input, Some(HWND_TOPMOST), l, t, (self.width + 2.0 * side) as i32, self.win.bottom - t, SWP_NOACTIVATE) };
    }

    fn refresh(&mut self) {
        let count = self.apps.len();
        apps::refresh(&mut self.apps, &mut self.idents);
        let fg = unsafe { GetForegroundWindow() };
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(fg, Some(&mut pid)) };
        let other = pid != std::process::id();
        if other {
            self.foreground = fg;
        }
        if other && !screenshot::seen() && screenshot::tool(fg) {
            screenshot::show();
        }
        self.flashing.remove(&(fg.0 as isize));
        let front = self.apps.iter().find(|a| a.windows.contains(&fg)).map(|a| a.id.clone());
        self.unread.retain(|id| Some(id) != front.as_ref());
        if self.carry.as_ref().is_some_and(|c| !self.apps.iter().any(|a| a.id == c.id)) {
            self.put_down(false);
        }
        // With the focus on another screen, what is in front on this one counts.
        // So it does with a panel of ours.
        let here = other && (fg.is_invalid() || unsafe { MonitorFromWindow(fg, MONITOR_DEFAULTTONULL) } == self.mon);
        let full = if here { Some(fg) } else { apps::front_on(self.mon) }.is_some_and(|h| self.fullscreen(h));
        if full != self.full {
            (self.full, self.called, self.edge) = (full, false, None);
            if full {
                unsafe { SetTimer(Some(self.input), TIMER_EDGE, 90, None) };
            } else {
                let _ = unsafe { KillTimer(Some(self.input), TIMER_EDGE) };
            }
            if self.main {
                toasts::enable(!full);
            }
        }
        let visible = !full || self.called;
        if visible != self.visible {
            self.visible = visible;
            self.put_down(false);
            self.close_panel();
            self.close_preview();
            self.banner.close();
            if !visible {
                self.flights.clear().into_iter().for_each(raise);
            }
            self.show(visible);
        }
        if self.apps.len() != count {
            self.layout();
        }
        self.check_preview();
        self.cover();
        self.dirty = true;
    }

    fn show(&self, on: bool) {
        if let (Some(g), Some(s)) = (&self.gpu, &self.surface) {
            let _ = unsafe { KillTimer(Some(self.input), TIMER_GONE) };
            let _ = g.stand(s);
        }
        let cmd = if on { SW_SHOWNOACTIVATE } else { SW_HIDE };
        unsafe {
            let _ = ShowWindow(self.view, cmd);
            let _ = ShowWindow(self.input, cmd);
        }
        if self.main {
            winkey::enable(on);
        }
        if let Some(g) = &self.gpu {
            g.pause(!on);
        }
    }

    /// Something fills the screen: see whether the mouse calls the bar, or is done with it.
    fn watch_edge(&mut self) {
        let p = cursor();
        if self.called {
            let mut r = RECT::default();
            let _ = unsafe { GetWindowRect(self.input, &mut r) };
            let near = (24.0 * self.s) as i32;
            let r = RECT { left: r.left - near, top: r.top - near, right: r.right + near, bottom: r.bottom };
            let open = [&self.panel, &self.popup, &self.preview].iter().any(|p| p.owner().is_some());
            if open || self.pressed() || self.drag.is_some() || unsafe { PtInRect(&r, p) }.as_bool() {
                self.edge = None;
            } else if self.edge.get_or_insert_with(Instant::now).elapsed() >= LEAVE {
                self.send_off();
            }
            return;
        }
        let near = (80.0 * self.s) as i32;
        let (l, r) = (self.win.left + self.left as i32, self.win.left + (self.left + self.width) as i32);
        let held = [VK_LBUTTON, VK_RBUTTON].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0);
        if calls((p.x, p.y), self.monitor.bottom, (l - near, r + near)) && !held && !playing() {
            if self.edge.is_none() {
                // The glass has seen nothing for a while: by the time the bar comes it has.
                if let Some(g) = &self.gpu {
                    g.pause(false);
                    g.look_again();
                }
            }
            if self.edge.get_or_insert_with(Instant::now).elapsed() >= CALL {
                self.call_out();
            }
        } else if self.edge.take().is_some()
            && let Some(g) = &self.gpu
        {
            g.pause(true);
        }
    }

    /// Slide up over what fills the screen. Only the bar: the strip along the edge stays away.
    fn call_out(&mut self) {
        (self.called, self.visible, self.edge) = (true, true, None);
        self.place_input();
        self.draw(false);
        self.show(true);
        if let (Some(g), Some(s)) = (&self.gpu, &self.surface) {
            let _ = g.appear(s, (BAR + MARGIN) * self.s);
        }
        self.keep_on_top();
        self.dirty = true;
    }

    /// Slide back down.
    fn send_off(&mut self) {
        (self.called, self.visible, self.edge) = (false, false, None);
        self.set_hover(false);
        // What is below gets the mouse at once.
        let _ = unsafe { ShowWindow(self.input, SW_HIDE) };
        if self.main {
            winkey::enable(false);
        }
        if let (Some(g), Some(s)) = (&self.gpu, &self.surface) {
            g.pause(true);
            let _ = g.leave(s, (BAR + MARGIN) * self.s);
        }
        unsafe { SetTimer(Some(self.input), TIMER_GONE, GLIDE.as_millis() as u32 + 20, None) };
    }

    fn fullscreen(&self, h: HWND) -> bool {
        let (mut r, m) = (RECT::default(), self.monitor);
        unsafe {
            if !apps::is_app_window(h) || GetWindowRect(h, &mut r).is_err() {
                return false;
            }
            let framed = WINDOW_STYLE(GetWindowLongPtrW(h, GWL_STYLE) as u32).contains(WS_CAPTION);
            r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom && !(framed && IsZoomed(h).as_bool())
        }
    }

    fn set_hover(&mut self, on: bool) {
        if self.hover != on {
            self.hover = on;
            self.last = Instant::now();
            self.keep_on_top();
            self.place_input();
        }
        if !on {
            (self.tip, self.hot) = (None, None);
        }
        self.dirty = true;
    }

    fn on_screen(&self, e: &Event) -> POINT {
        let mut p = e.point();
        let _ = unsafe { ClientToScreen(self.input, &mut p) };
        p
    }

    fn mouse_move(&mut self, e: &Event) {
        let p = self.on_screen(e);
        unsafe {
            let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.input, dwHoverTime: 0 });
        }
        self.point(p);
    }

    /// The left button went down on the button of the control centre.
    fn hold_volume(&mut self) {
        if let Some((level, _)) = self.speaker.as_ref().and_then(Speaker::now) {
            self.held = Some(Held { from: cursor().x, level, moved: false });
            unsafe { SetCapture(self.input) };
        }
    }

    fn drag_volume(&mut self, x: i32) {
        let (Some(h), Some(v)) = (&mut self.held, &self.speaker) else { return };
        let Some(to) = speaker::dragged(h.level, (x - h.from) as f32, LOUDEST * self.s) else { return };
        v.set(to);
        if !std::mem::replace(&mut h.moved, true) {
            self.close_panel();
            self.close_preview();
            self.tell_volume();
        }
    }

    /// The left button is down on something that can be moved.
    fn pressed(&self) -> bool {
        self.held.is_some() || self.carry.is_some()
    }

    /// The left button went down on app `i`.
    fn pick_up(&mut self, i: usize, from: POINT) {
        let Some(a) = self.apps.get(i) else { return };
        self.carry = Some(Carry { id: a.id.clone(), from, moved: false, grip: 0.0, at: 0.0, before: self.apps.iter().map(|a| a.id.clone()).collect() });
        unsafe { SetCapture(self.input) };
    }

    /// The app that is being moved.
    fn carried(&self) -> Option<usize> {
        let c = self.carry.as_ref().filter(|c| c.moved)?;
        self.apps.iter().position(|a| a.id == c.id)
    }

    /// The mouse moved with an app in its hand. Returns `false` while that is still a click.
    fn move_app(&mut self, p: POINT) -> bool {
        let s = self.s;
        let x = (p.x - self.win.left) as f32 - self.left;
        let Some(c) = &mut self.carry else { return false };
        if !c.moved {
            if ((p.x - c.from.x) as f32).hypot((p.y - c.from.y) as f32) < 6.0 * s {
                return false;
            }
            c.moved = true;
            // Where it is drawn now: icons under the mouse are larger and not in their place.
            let now = self.apps.iter().position(|a| a.id == c.id).and_then(|i| self.shown.iter().find(|s| s.kind == Kind::App(i)));
            let from = (c.from.x - self.win.left) as f32 - self.left;
            c.grip = now.map_or(0.0, |s| from - s.x - s.w / 2.0).clamp(-CELL / 2.0 * s, CELL / 2.0 * s);
            winkey::watch_escape(true);
            self.close_panel();
            self.close_preview();
            (self.tip, self.hot) = (None, None);
        }
        let Some(c) = &mut self.carry else { return false };
        let Some((at, to)) = place_of(&self.base, x - c.grip) else { return true };
        c.at = at;
        (self.mouse, self.dirty) = ((x + self.left, self.mouse.1), true);
        if let Some(now) = self.carried().filter(|now| *now != to) {
            self.reorder(|apps| {
                let a = apps.remove(now);
                apps.insert(to, a);
            });
        }
        true
    }

    /// Change the order of the apps; they slide to their new places.
    fn reorder(&mut self, how: impl FnOnce(&mut Vec<App>)) {
        let was: Vec<Ident> = self.apps.iter().map(|a| a.id.clone()).collect();
        how(&mut self.apps);
        for (i, a) in self.apps.iter_mut().enumerate() {
            if let Some(old) = was.iter().position(|id| *id == a.id) {
                a.shift += (old as f32 - i as f32) * CELL * self.s;
            }
        }
        (self.last, self.dirty) = (Instant::now(), true);
    }

    /// Let go of the app that is being moved. `stay`: where it is now, not where it came from.
    fn put_down(&mut self, stay: bool) {
        let now = self.carried();
        let Some(c) = self.carry.take() else { return };
        winkey::watch_escape(false);
        let _ = unsafe { ReleaseCapture() };
        if !c.moved {
            return;
        }
        if !stay {
            self.spent = true;
            self.reorder(|apps| apps.sort_by_key(|a| c.before.iter().position(|id| *id == a.id).unwrap_or(usize::MAX)));
        }
        // It slides the rest of the way.
        if let Some(i) = self.apps.iter().position(|a| a.id == c.id)
            && let Some(slot) = self.base.iter().find(|s| s.kind == Kind::App(i))
            && now.is_some()
        {
            self.apps[i].shift = c.at - slot.x - slot.w / 2.0;
        }
        let pins = |all: &mut dyn Iterator<Item = &Ident>| all.filter(|id| self.apps.iter().any(|a| a.pinned && a.id == **id)).cloned().collect::<Vec<_>>();
        if pins(&mut c.before.iter()) != pins(&mut self.apps.iter().map(|a| &a.id)) {
            self.save_pins();
        }
        (self.last, self.dirty) = (Instant::now(), true);
    }

    /// The left button was let go. Returns whether that was a click.
    fn let_go(&mut self) -> bool {
        let moved = self.held.take().is_some_and(|h| h.moved) || self.carried().is_some();
        self.put_down(true);
        let _ = unsafe { ReleaseCapture() };
        let p = cursor();
        let inside = unsafe { WindowFromPoint(p) } == self.input;
        if inside {
            if moved {
                self.point(p);
            }
            let _ = unsafe { TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.input, dwHoverTime: 0 }) };
        } else {
            self.set_hover(false);
        }
        inside && !moved
    }

    /// The volume changed: with the mouse on its button, say how loud it is.
    fn tell_volume(&mut self) {
        self.dirty = true;
        if self.hover && self.hit() == Some(Kind::Status) && self.panel.owner().is_none() {
            let text = match self.speaker.as_ref().and_then(Speaker::now) {
                None => "Không có loa".into(),
                Some((_, true)) => "Đang tắt tiếng".into(),
                Some((v, _)) => format!("Âm lượng {}%", (v * 100.0).round()),
            };
            self.tip = Some((Kind::Status, text));
        }
    }

    /// Something is dragged to `at`, or away.
    fn drag(&mut self, at: Option<(POINT, bool)>) {
        let before = self.drag.and(self.hit());
        self.drag = at.map(|a| a.1);
        let Some((p, files)) = at else {
            let _ = unsafe { KillTimer(Some(self.input), TIMER_SPRING) };
            drop::set_target(None);
            return self.set_hover(false);
        };
        self.point(p);
        let now = self.hit();
        if now != before {
            let app = now.and_then(|k| if let Kind::App(i) = k { self.apps.get(i) } else { None });
            drop::set_target(app.filter(|_| files).map(|a| (a.launch.as_str(), a.id.exe.as_str())));
            self.tip = now.and_then(|k| Some((k, self.label(k)?)));
            unsafe { SetTimer(Some(self.input), TIMER_SPRING, 450, None) };
        }
    }

    /// A drag has rested on an app: bring its window up to drop into. Staying longer goes on to its next window.
    fn spring(&mut self) {
        let _ = unsafe { KillTimer(Some(self.input), TIMER_SPRING) };
        let (Some(_), Some(Kind::App(i))) = (self.drag, self.hit()) else { return };
        let Some(a) = self.apps.get(i) else { return };
        if let Some(h) = if a.windows.contains(&self.foreground) { a.windows.last() } else { a.windows.first() } {
            raise(*h);
        }
        if a.windows.len() > 1 {
            unsafe { SetTimer(Some(self.input), TIMER_SPRING, 1200, None) };
        }
    }

    /// The pointer is at `p` on the screen.
    fn point(&mut self, p: POINT) {
        self.mouse = ((p.x - self.win.left) as f32, (p.y - self.win.top) as f32);
        let kind = self.hit();
        self.set_hover(kind.is_some());
        let hot = kind.filter(|k| !k.is_icon() && *k != Kind::Sep);
        if hot != self.hot {
            (self.hot, self.heat) = (hot, 0.0);
        }
        if self.tip.as_ref().map(|t| t.0) != kind {
            self.tip = kind.and_then(|k| Some((k, self.label(k)?)));
        }
        self.peek_at(kind);
        if self.panel.owner().is_some() || self.preview.owner().is_some() {
            self.tip = None;
        }
    }

    /// The mouse is on `kind` now: see to the preview.
    fn peek_at(&mut self, kind: Option<Kind>) {
        let calm = self.drag.is_none() && self.panel.owner().is_none();
        let app = kind.filter(|_| calm).and_then(|k| if let Kind::App(i) = k { self.apps.get(i) } else { None }).filter(|a| !a.windows.is_empty());
        let timer = |id, ms| _ = unsafe { SetTimer(Some(self.input), id, ms, None) };
        let stop = |id| drop(unsafe { KillTimer(Some(self.input), id) });
        let open = self.preview.owner().is_some();
        match app.map(|a| a.id.clone()) {
            Some(id) => {
                if std::mem::take(&mut self.leaving) {
                    stop(TIMER_UNPEEK);
                }
                if self.peek.as_ref() == Some(&id) {
                    return;
                }
                self.peek = Some(id);
                // Once one is open, the others follow the mouse at once.
                if open { self.open_preview() } else { timer(TIMER_PEEK, 400) }
            }
            None if open => {
                // Time enough to get from the icon to the preview.
                if !std::mem::replace(&mut self.leaving, true) {
                    timer(TIMER_UNPEEK, 300);
                }
            }
            None => {
                if self.peek.take().is_some() {
                    stop(TIMER_PEEK);
                }
            }
        }
    }

    /// Show the windows of the app `peek`.
    fn open_preview(&mut self) {
        let found = self.apps.iter().position(|a| Some(&a.id) == self.peek.as_ref() && !a.windows.is_empty());
        let slot = found.and_then(|i| self.shown.iter().find(|s| s.kind == Kind::App(i)));
        let (Some(i), Some(slot), Some(gpu)) = (found, slot, &self.gpu) else { return self.close_preview() };
        let mut windows = self.apps[i].windows.clone();
        // Not front-most first, or they would change places with every click.
        windows.sort_by_key(|h| h.0 as isize);
        let view = Preview::new(windows.iter().map(|h| (*h, apps::title(*h), apps::shape(*h))).collect(), (self.monitor.right - self.monitor.left) as f32 / self.s - 40.0);
        let at = Place::Above(self.win.left + (self.left + slot.x + slot.w / 2.0) as i32, self.win.top + ((ABOVE - ICON * GROW) * self.s) as i32);
        if self.preview.open(Box::new(view), PREVIEW, gpu, self.monitor, at, self.s).is_err() {
            return self.close_preview();
        }
        (self.peeked, self.tip) = (windows, None);
        self.look();
        self.reveal_panel(false);
        self.dirty = true;
    }

    fn close_preview(&mut self) {
        for id in [TIMER_PEEK, TIMER_UNPEEK] {
            let _ = unsafe { KillTimer(Some(self.input), id) };
        }
        (self.peek, self.leaving) = (None, false);
        if self.preview.owner().is_some() {
            self.preview.close();
            self.look();
        }
    }

    /// A window of the app shown may have come or gone.
    fn check_preview(&mut self) {
        if self.preview.owner().is_none() {
            return;
        }
        let now = self.apps.iter().find(|a| Some(&a.id) == self.peek.as_ref()).map(|a| a.windows.clone()).unwrap_or_default();
        if now.len() != self.peeked.len() || now.iter().any(|h| !self.peeked.contains(h)) {
            self.open_preview();
            // It got narrower: the mouse, still where a cross was, may be next to it now. Leave time to come back.
            if self.preview.owner().is_some() {
                self.leaving = true;
                unsafe { SetTimer(Some(self.input), TIMER_UNPEEK, 1500, None) };
            }
        }
    }

    fn handle_preview(&mut self, e: &Event) {
        match e.msg {
            WM_TIMER => return self.reveal_panel(true),
            WM_MOUSEMOVE if std::mem::take(&mut self.leaving) => drop(unsafe { KillTimer(Some(self.input), TIMER_UNPEEK) }),
            WM_MOUSELEAVE => self.peek_at(None),
            _ => {}
        }
        let action = self.preview.handle(e);
        if self.preview.owner().is_none() {
            self.close_preview();
        }
        if let Some(a) = action {
            self.act(a);
        }
    }

    fn hit(&self) -> Option<Kind> {
        let x = self.mouse.0 - self.left;
        let on_pill = x >= 0.0 && x < self.width;
        self.shown.iter().find(|s| x >= s.x && x < s.x + s.w).map(|s| s.kind).or(on_pill.then_some(Kind::Sep))
    }

    fn label(&self, k: Kind) -> Option<String> {
        Some(match k {
            Kind::App(i) => {
                let a = self.apps.get(i)?;
                if self.drag == Some(true) {
                    return Some(format!("Thả để mở bằng {}", a.name));
                }
                a.windows.first().map(|h| apps::title(*h)).filter(|t| !t.is_empty()).unwrap_or(a.name.clone())
            }
            Kind::Tray(i) => self.tray.get(i).map(|t| t.0.tip.clone()).filter(|t| !t.is_empty())?,
            Kind::Chevron => "Icon ẩn".into(),
            Kind::Start => "Start".into(),
            Kind::Status => "Trung tâm điều khiển".into(),
            Kind::Clock => "Lịch".into(),
            Kind::Sep => return None,
        })
    }

    fn click(&mut self, button: u32) {
        let double = std::mem::take(&mut self.double);
        // Any click on the bar closes the open panel; on the panel's own button that is all it does.
        let open = self.panel.owner();
        self.close_panel();
        let app = self.hit().and_then(|k| if let Kind::App(i) = k { Some(self.apps.get(i)?.id.clone()) } else { None });
        // The mouse was on the icon long enough to open what this click asks for: leave it.
        if button == WM_LBUTTONUP && self.preview.owner().is_some() && self.peek == app && self.peeked.len() > 1 {
            return;
        }
        self.close_preview();
        self.asked_here = None;
        // Not again until the mouse has been elsewhere.
        self.peek = app;
        match (self.hit(), button) {
            (Some(Kind::Tray(i)), _) => {
                if let Some((icon, _)) = self.tray.get(i) {
                    icon.click(button, double && button == WM_LBUTTONUP);
                }
            }
            (Some(Kind::Chevron), WM_LBUTTONUP) if open != Some(TRAY) => {
                tray::reload_promoted();
                self.tray_changed();
                self.open_tray();
            }
            (Some(Kind::Start), WM_LBUTTONUP) if open != Some(START) => self.open_start(),
            (Some(Kind::Start), WM_RBUTTONUP) => press(&[VK_LWIN, VK_X]),
            (Some(Kind::Status), WM_LBUTTONUP) if open != Some(CONTROL) => {
                let icons = self.apps.iter().filter_map(|a| if let Icon::Known(Some(b)) = &a.icon { Some((a.id.exe.clone(), b.clone())) } else { None }).collect();
                self.open(Box::new(Control::new(self.input, icons)), CONTROL)
            },
            (Some(Kind::Clock), WM_LBUTTONUP) if open != Some(CALENDAR) => self.open(Box::new(Calendar::new()), CALENDAR),
            (Some(Kind::Status), WM_MBUTTONUP) => self.speaker.iter().for_each(Speaker::mute),
            (Some(Kind::App(i)), WM_LBUTTONUP) => self.activate(i),
            (Some(Kind::App(i)), WM_MBUTTONUP) => self.launch(i),
            (Some(Kind::App(i)), WM_RBUTTONUP) => {
                let id = self.apps[i].id.clone();
                let ids = [&id.aumid].into_iter().filter(|a| !a.is_empty()).cloned().chain(verbs::ids_of_exe(&id.exe)).collect();
                verbs::ask_recent(self.input, name_of(&id), ids);
                self.asked_here = Some((id, self.spot().0));
                unsafe { SetTimer(Some(self.input), TIMER_VERBS, 250, None) };
            }
            (_, WM_RBUTTONUP) => self.open(Box::new(bar_menu()), MENU),
            _ => {}
        }
    }

    fn open_tray(&mut self) {
        let Some(at) = self.shown.iter().find(|s| s.kind == Kind::Chevron) else { return };
        let x = self.win.left + (self.left + at.x + at.w / 2.0) as i32;
        self.open_at(x, false, Box::new(Tray::new(self.s)), TRAY);
    }

    fn toggle_start(&mut self) {
        let open = self.panel.owner();
        self.close_panel();
        if open != Some(START) {
            self.open_start();
        }
    }

    /// The clipboard or the emoji, next to where somebody is typing.
    fn toggle_insert(&mut self, owner: u32) {
        let open = self.panel.owner();
        if !matches!(open, Some(CLIPS | EMOJI)) {
            // Asked while that app still has the focus.
            self.typed_at = caret::find();
        }
        self.close_panel();
        if open != Some(owner) {
            self.show_insert(owner);
        }
    }

    /// The same where the other one was.
    fn show_insert(&mut self, owner: u32) {
        self.close_preview();
        let view: Box<dyn View> = if owner == CLIPS { Box::new(Clips::new(self.input, self.s)) } else { Box::new(Emoji::new(self.input, self.s)) };
        let area = RECT { bottom: self.win.top + (ABOVE * self.s) as i32, ..self.monitor };
        self.open_in(area, Place::Near(self.typed_at), view, owner);
    }

    fn open_start(&mut self) {
        self.close_preview();
        entries::refresh(self.input, self.start_px());
        verbs::forget();
        self.offered = None;
        self.open_at(self.middle(), true, Box::new(Start::new(self.input, self.start_px(), (start::PHOTO * self.s).ceil() as i32)), START);
    }

    /// Size of the icons in the Start panel.
    fn start_px(&self) -> i32 {
        (start::ICON * self.s).ceil() as i32
    }

    fn middle(&self) -> i32 {
        (self.monitor.left + self.monitor.right) / 2
    }

    /// A menu next to the Start panel, for what was just pressed there.
    fn open_popup(&mut self, menu: Menu, at: POINT) {
        let Some(gpu) = self.gpu.as_ref().filter(|_| self.panel.owner() == Some(START)) else { return };
        // Not out over the sides of the panel.
        let area = RECT { top: self.monitor.top, bottom: self.win.top + (ABOVE * self.s) as i32, ..self.panel.glass() };
        self.panel.hold(true);
        if self.popup.open(Box::new(menu), POPUP, gpu, area, Place::Corner(at), self.s).is_err() {
            return self.close_popup();
        }
        self.look();
        // Mostly over the panel, whose surroundings are known already: then it shows at once.
        self.reveal_panel(false);
    }

    fn close_popup(&mut self) {
        self.asked = None;
        self.popup.close();
        self.panel.hold(false);
    }

    /// Open the menu that was asked for, with what the shell says about the app.
    fn open_app_menu(&mut self, o: Options) {
        let _ = unsafe { KillTimer(Some(self.input), TIMER_VERBS) };
        let Some((launch, at)) = self.asked.take() else { return };
        let Some([others, pins, recent, last]) = self.rows_for(&o) else { return self.close_popup() };
        let mut rows = recent;
        if !rows.is_empty() {
            rows.push(Item::Line);
        }
        rows.push(Item::Row("\u{E8A7}", "Mở".into(), Action::Open(launch)));
        rows.extend(others);
        for more in [pins, last].into_iter().filter(|m| !m.is_empty()) {
            rows.push(Item::Line);
            rows.extend(more);
        }
        self.open_popup(Menu(rows), at);
    }

    /// What can be done with an app of the Start panel besides opening it: with the shell's help, pins, files it opened
    /// lately, removing it. `None`: it is no app.
    fn rows_for(&self, o: &Options) -> Option<[Vec<Item>; 4]> {
        let (lists, launch) = (entries::lists(), &o.launch);
        let e = lists.all.iter().find(|e| e.launch == *launch)?;
        let recent = o.recent.iter().map(|(name, path)| {
            let what = if o.exe.is_empty() { Action::Open(path.clone()) } else { Action::OpenWith(o.exe.clone(), format!("\"{path}\"")) };
            Item::Row("\u{E8A5}", name.clone(), what)
        }).collect();
        let (last, others): (Vec<_>, Vec<_>) = o.verbs.iter().partition(|v| v.0 == "uninstall");
        let row = |(verb, text): &(String, String)| verbs::label(verb, text).map(|(glyph, text)| Item::Row(glyph, text, Action::Verb(launch.clone(), verb.clone())));
        let mut rows = vec![];
        // Not known yet at the very first: then there is nothing to change either.
        if let Some(pins) = &lists.pins {
            let place = pins.iter().position(|p| p == launch);
            let (glyph, text) = if place.is_some() { ("\u{E77A}", "Bỏ ghim khỏi Start") } else { ("\u{E718}", "Ghim vào Start") };
            rows.push(Item::Row(glyph, text.into(), Action::ToggleStartPin(launch.clone())));
            if place.is_some_and(|i| i > 0) {
                rows.push(Item::Row("\u{E74A}", "Chuyển lên đầu".into(), Action::StartPinFirst(launch.clone())));
            }
        }
        let id = apps::pin_of(&e.name, launch, &o.exe).id;
        let on_bar = self.apps.iter().any(|a| a.pinned && a.id.same(&id));
        let (glyph, text) = if on_bar { ("\u{E77A}", "Bỏ ghim khỏi thanh") } else { ("\u{E718}", "Ghim vào thanh") };
        rows.push(Item::Row(glyph, text.into(), Action::ToggleBarPin(e.name.clone(), launch.clone(), o.exe.clone())));
        Some([others.into_iter().filter_map(row).collect(), rows, recent, last.into_iter().filter_map(row).collect()])
    }

    /// Tell the Start panel what can be done with what is chosen there.
    fn offer(&mut self) {
        if let Some(o) = self.offered.as_ref().filter(|_| self.panel.owner() == Some(START)) {
            let file = || [vec![file_row(&o.launch)], vec![], vec![], vec![]];
            let rows = self.rows_for(o).unwrap_or_else(file);
            self.panel.offer(&o.launch, rows);
        }
    }

    /// The menu of an app on the bar, with the files it has opened lately.
    fn open_bar_menu(&mut self, recent: Vec<(String, String)>) {
        let _ = unsafe { KillTimer(Some(self.input), TIMER_VERBS) };
        let Some((id, x)) = self.asked_here.take() else { return };
        let Some(a) = self.apps.iter().find(|a| a.id == id) else { return };
        self.open_at(x, true, Box::new(app_menu(a, recent)), MENU);
    }

    /// Open a panel above whatever is under the mouse.
    fn open(&mut self, view: Box<dyn View>, owner: u32) {
        let (x, icon) = self.spot();
        self.open_at(x, icon, view, owner);
    }

    /// The middle of what is under the mouse, on the screen, and whether that is an icon.
    fn spot(&self) -> (i32, bool) {
        let kind = self.hit();
        let x = match self.shown.iter().find(|s| Some(s.kind) == kind && s.kind != Kind::Sep) {
            Some(s) => self.left + s.x + s.w / 2.0,
            None => self.mouse.0,
        };
        (self.win.left + x as i32, kind.is_some_and(Kind::is_icon))
    }

    /// `icons`: clear of the icons, which stand taller while the mouse is on them.
    fn open_at(&mut self, x: i32, icons: bool, view: Box<dyn View>, owner: u32) {
        let up = if icons { ICON * GROW } else { 0.0 };
        self.open_in(self.monitor, Place::Above(x, self.win.top + ((ABOVE - up) * self.s) as i32), view, owner);
    }

    fn open_in(&mut self, area: RECT, place: Place, view: Box<dyn View>, owner: u32) {
        let Some(gpu) = &self.gpu else { return };
        match self.panel.open(view, owner, gpu, area, place, self.s) {
            Ok(()) => {
                self.look();
                if self.still {
                    self.reveal_panel(false);
                }
            }
            Err(_) => self.panel.close(),
        }
        self.tip = None;
        self.dirty = true;
    }

    /// Show the notifications there are now, in the corner where Windows has them.
    fn show_toasts(&mut self) {
        if !self.main {
            return;
        }
        let all = toasts::current();
        let now: Vec<_> = all.iter().map(|t| (t.app.clone(), t.title.clone(), t.body.clone())).collect();
        for (t, _) in all.iter().zip(&now).filter(|n| !self.told.contains(n.1)) {
            // Without an entry in Start there is only the name.
            let id = if t.id == Ident::default() { self.apps.iter().find(|a| a.name.eq_ignore_ascii_case(&t.app)).map(|a| a.id.clone()) } else { Some(t.id.clone()) };
            self.out.extend(id.map(Cross::Told));
        }
        self.told = now;
        let Some(gpu) = self.gpu.as_ref().filter(|_| self.visible) else { return };
        if all.is_empty() {
            self.banner.close();
            return self.look();
        }
        let px = (38.0 * self.s).ceil() as i32;
        let all = all
            .into_iter()
            .map(|t| {
                let icon = t.launch.as_ref().and_then(|l| apps::shell_icon(&gpu.d2d, &self.wic, l, px));
                let on_bar = || self.apps.iter().find(|a| a.name.eq_ignore_ascii_case(&t.app)).and_then(|a| if let Icon::Known(i) = &a.icon { i.clone() } else { None });
                let icon = icon.or_else(on_bar);
                let photo = t.picture.as_ref().and_then(|p| gpu.bitmap(p.w, p.h, &p.px).ok()?.cast().ok());
                (t, icon, photo)
            })
            .collect();
        let view = Toasts::new(all, &self.dw, &self.panel_fonts);
        let at = (self.monitor.right, self.win.bottom - ((BAR + MARGIN) * self.s) as i32);
        if self.banner.open(Box::new(view), TOASTS, gpu, self.monitor, Place::Above(at.0, at.1), self.s).is_err() {
            self.banner.close();
        }
        self.look();
        if self.still {
            self.reveal_panel(false);
        }
    }

    /// The picture behind changed in `r`: only what shows some of it is drawn again.
    fn backdrop_changed(&mut self, r: RECT) {
        // Glass also bends and blurs in what lies this far around it.
        let edge = (48.0 * self.s) as i32;
        let near = |w: RECT| r.left < w.right + edge && r.right > w.left - edge && r.top < w.bottom + edge && r.bottom > w.top - edge;
        // On the strip the bar has a colour behind it, and only a tooltip reaches above.
        self.dirty |= near(self.win) && (self.strip.tone.is_none() || self.tip.is_some());
        let Some(gpu) = &self.gpu else { return };
        for p in [&mut self.panel, &mut self.popup, &mut self.preview, &mut self.banner] {
            let behind = clip(p.rect(), self.monitor);
            p.backdrop(gpu, &self.panel_fonts, self.light, &behind, near(p.rect()));
        }
    }

    /// Tell the capture whether anybody looks at its picture, and the glass what the strip hides from it.
    fn attend(&self) {
        let Some(gpu) = &self.gpu else { return };
        let open = [&self.panel, &self.preview, &self.banner].iter().any(|p| p.owner().is_some());
        let ground = self.strip.rect.zip(self.strip.tone);
        gpu.slow(!self.still && ground.is_some() && !open && self.tip.is_none() && !self.flights.active() && gpu.covers(&self.seen));
        // A tooltip, or the desktop after the last large window, comes before its picture: until then the glass sees the
        // colour, not what was there once.
        if gpu.stale() && !open {
            return gpu.extend(Some((self.monitor.top, self.strip.tone.unwrap_or(self.flights.tone))));
        }
        let up = if open { 0 } else { (CALM * self.s) as i32 };
        gpu.extend(ground.map(|(r, tone)| (r.top - up, tone)));
    }

    /// Pass the colour above the strip on to it.
    fn hear_tone(&mut self) {
        let first = self.strip.tone.is_none();
        // What flies is in the picture too, and is not what the strip belongs to.
        if self.flights.active() && !first {
            return;
        }
        let Some(tone) = self.gpu.as_ref().and_then(Gpu::tone) else { return };
        if self.strip.hear(tone) {
            unsafe { SetTimer(Some(self.input), TIMER_TONE, 250, None) };
        }
        if first && self.strip.tone.is_some() {
            (self.dirty, self.strip_dirty, self.panel.dirty) = (true, true, true);
        }
    }

    /// `waited`: show it whether or not its backdrop has arrived.
    fn reveal_panel(&mut self, waited: bool) {
        let Some(gpu) = &self.gpu else { return };
        for p in [&mut self.panel, &mut self.popup, &mut self.preview, &mut self.banner] {
            let behind = clip(p.rect(), self.monitor);
            p.backdrop(gpu, &self.panel_fonts, self.light, &behind, true);
            if waited {
                p.reveal(gpu, &self.panel_fonts, self.light);
            }
        }
    }

    fn close_panel(&mut self) {
        if self.panel.owner().is_some() {
            let front = unsafe { GetForegroundWindow() } == self.panel.hwnd;
            self.panel.close();
            self.panel_closed(front);
        }
    }

    /// Give the focus back to the app it was taken from, and look only behind the bar again.
    fn panel_closed(&mut self, had_focus: bool) {
        self.close_popup();
        if had_focus {
            let _ = unsafe { SetForegroundWindow(self.foreground) };
        }
        // There can be anything in what was copied.
        self.panel_fonts.forget();
        if let Some(g) = &self.gpu {
            g.trim();
        }
        self.look();
    }

    fn launch(&mut self, i: usize) {
        let a = &mut self.apps[i];
        a.bounce = Some(Instant::now());
        self.last = Instant::now();
        open(&a.launch);
    }

    fn activate(&mut self, i: usize) {
        let w = self.apps[i].windows.clone();
        let front = w.contains(&self.foreground) && !unsafe { IsIconic(self.foreground) }.as_bool();
        match (w.as_slice(), front) {
            ([], _) => self.launch(i),
            ([one], true) => self.out.push(Cross::Minimize(*one)),
            ([one], false) => self.out.push(Cross::Bring(*one)),
            // Which one is for the user to say.
            _ => self.open_preview(),
        }
    }

    /// Windows+a number: open the app, or go to its window, or on to its next one.
    fn open_nth(&mut self, n: usize, new: bool) {
        let Some(a) = self.apps.get(n) else { return };
        match (a.windows.as_slice(), new) {
            ([], _) | (_, true) => self.launch(n),
            ([_], _) => self.activate(n),
            // The one behind all others comes next, so that every one has its turn.
            ([first, .., last], _) => self.out.push(Cross::Bring(if a.windows.contains(&self.foreground) { *last } else { *first })),
        }
        self.close_preview();
        self.dirty = true;
    }

    /// The app `id` has a notification.
    fn told(&mut self, id: &Ident) {
        let front = unsafe { GetForegroundWindow() };
        if let Some(a) = self.apps.iter().find(|a| a.id.same(id))
            && !a.windows.contains(&front)
            && !self.unread.contains(&a.id)
        {
            self.unread.push(a.id.clone());
            self.dirty = true;
        }
    }

    fn seen_by_user(&mut self, id: &Ident) {
        self.unread.retain(|u| !u.same(id));
        self.dirty = true;
    }

    /// `h` is about to be minimized.
    fn fly_down(&mut self, h: HWND) {
        if let Some(gpu) = self.gpu.as_ref().filter(|_| self.visible) {
            self.flights.minimize(gpu, h);
        }
    }

    /// All of `windows`, which are on this screen, are about to be minimized. Returns the ones that were not yet.
    fn fly_down_all(&mut self, windows: &[HWND]) -> Vec<HWND> {
        match self.gpu.as_ref().filter(|_| self.visible) {
            Some(gpu) => self.flights.minimize_all(gpu, windows, &self.monitor),
            None => vec![],
        }
    }

    /// `false`: nothing flies.
    fn fly_up_all(&mut self, windows: &[HWND]) -> bool {
        self.gpu.as_ref().filter(|_| self.visible).is_some_and(|gpu| self.flights.restore_all(gpu, windows))
    }

    /// Windows+Down is about to do something with `h`.
    fn drop_down(&mut self, h: HWND) {
        if apps::drops(h, &self.monitor) {
            self.fly_down(h);
        }
    }

    fn flying(&self) -> bool {
        self.flights.active()
    }

    fn windows(&self) -> Vec<HWND> {
        self.apps.iter().flat_map(|a| a.windows.clone()).collect()
    }

    /// Bring up `h`, out of its icon if it is minimized.
    fn bring(&mut self, h: HWND) {
        let flies = unsafe { IsIconic(h) }.as_bool() && self.gpu.as_ref().is_some_and(|g| self.flights.restore(g, h));
        if !flies {
            raise(h);
        }
    }

    fn act(&mut self, a: Action) {
        let find = |id: &Ident| self.apps.iter().position(|a| a.id == *id);
        match a {
            Action::Launch(id) => {
                if let Some(i) = find(&id) {
                    self.launch(i);
                }
            }
            Action::TogglePin(id) => {
                if let Some(i) = find(&id) {
                    self.apps[i].pinned ^= true;
                    self.save_pins();
                    self.refresh();
                }
            }
            Action::CloseWindows(id) => {
                for h in find(&id).map(|i| &self.apps[i].windows).into_iter().flatten() {
                    let _ = unsafe { PostMessageW(Some(*h), WM_CLOSE, WPARAM(0), LPARAM(0)) };
                }
            }
            Action::CloseWindow(h) => drop(unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) }),
            Action::Raise(h) => self.out.push(Cross::Bring(h)),
            Action::Seen(id) => self.out.push(Cross::Seen(id)),
            Action::ShowDesktop => self.out.push(Cross::Desktop),
            Action::TaskManager => open("taskmgr.exe"),
            Action::ToggleWindowsTaskbar => {
                taskbar::set_hidden(!taskbar::hidden());
                self.layout();
                self.out.push(Cross::Layout);
            }
            Action::ToggleAutostart => {
                let done = if autostart::enabled() { autostart::disable() } else { std::env::current_exe().map_err(Error::from).and_then(|exe| autostart::enable(&exe)) };
                if let Err(e) = done {
                    warn(format!("Không đổi được mục khởi động cùng Windows: {e}"));
                }
            }
            Action::Press(keys) => press(keys),
            Action::Open(target) => open(&target),
            Action::OpenWith(target, arguments) => open_with(&target, &arguments),
            Action::DragFile(path) => {
                drop::give(self.input, path);
                unsafe { SetTimer(Some(self.input), TIMER_GIVE, 30, None) };
            }
            Action::PowerMenu => {
                if let Some(at) = self.panel.spot() {
                    self.open_popup(power_menu(), at);
                }
            }
            Action::AppMenu(launch) => {
                self.panel.hold(true);
                self.asked = Some((launch.clone(), cursor()));
                verbs::ask(self.input, launch);
                unsafe { SetTimer(Some(self.input), TIMER_VERBS, 700, None) };
            }
            Action::FileMenu(path) => {
                let folder = file_row(&path);
                let rows = vec![Item::Row("\u{E8A7}", "Mở".into(), Action::Open(path)), folder];
                self.open_popup(Menu(rows), cursor());
            }
            Action::ToggleStartPin(launch) => self.pins_changed(entries::toggle_pin(&launch)),
            Action::StartPinFirst(launch) => self.pins_changed(entries::pin_first(&launch)),
            Action::ToggleBarPin(name, launch, exe) => {
                let new = apps::pin_of(&name, &launch, &exe);
                match self.apps.iter_mut().find(|a| a.id.same(&new.id)) {
                    Some(a) => a.pinned ^= true,
                    None => self.apps.push(new),
                }
                self.save_pins();
                self.refresh();
                self.layout();
                self.offer();
            }
            Action::Verb(launch, verb) => verbs::run(launch, verb),
            Action::Insert(what) => insert::into(self.foreground, what),
            Action::Clips => self.show_insert(CLIPS),
            Action::Emoji => self.show_insert(EMOJI),
            Action::Lock => {
                if let Err(e) = unsafe { LockWorkStation() } {
                    warn(format!("Không khóa được máy: {e}"));
                }
            }
            Action::Sleep => drop(std::thread::spawn(|| unsafe { SetSuspendState(false, false, false) })), // returns after waking up
            Action::Shutdown(how) => {
                if let Err(e) = Command::new("shutdown.exe").args(how).creation_flags(CREATE_NO_WINDOW.0).spawn() {
                    warn(format!("Không thực hiện được: {e}"));
                }
            }
            Action::Quit => unsafe { PostQuitMessage(0) },
        }
    }

    fn save_pins(&mut self) {
        if let Err(e) = apps::save_pins(&self.apps) {
            warn(format!("Không lưu được danh sách ghim: {e}"));
        }
        self.out.push(Cross::Pins);
    }

    /// The bar on another screen has changed them.
    fn reload_pins(&mut self) {
        let old = std::mem::replace(&mut self.apps, apps::load_pins());
        apps::refresh(&mut self.apps, &mut self.idents);
        for o in old {
            if let Some(a) = self.apps.iter_mut().find(|a| a.id == o.id) {
                a.icon = o.icon;
            }
        }
        self.refresh();
        self.layout();
    }

    fn look_again(&self) {
        if let Some(g) = &self.gpu {
            g.look_again();
        }
    }

    fn pins_changed(&mut self, saved: std::io::Result<()>) {
        if let Err(e) = saved {
            warn(format!("Không lưu được danh sách ghim: {e}"));
        }
        self.panel.refresh();
        self.offer();
    }

    fn handle(&mut self, e: Event) {
        if e.hwnd == self.popup.hwnd {
            return self.handle_popup(&e);
        }
        if e.hwnd == self.preview.hwnd {
            return self.handle_preview(&e);
        }
        if e.hwnd == self.panel.hwnd {
            return self.handle_panel(&e);
        }
        if e.hwnd == self.banner.hwnd {
            if e.msg == WM_TIMER {
                return self.reveal_panel(true);
            }
            // Its clicks go to the original notification.
            if let Some(a) = self.banner.handle(&e) {
                self.act(a);
            }
            return;
        }
        // These come to every window: once is enough.
        if e.hwnd != self.input {
            return;
        }
        if matches!(e.msg, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
            self.spent = false;
        }
        match e.msg {
            WM_BACKDROP => {
                if let Some(changed) = self.gpu.as_ref().map(Gpu::changed).filter(|r| *r != RECT::default()) {
                    self.backdrop_changed(changed);
                }
                self.hear_tone();
                self.attend();
                // A window maximized or moved away changes the picture, and nothing else tells.
                if !std::mem::replace(&mut self.cover_due, true) {
                    unsafe { SetTimer(Some(self.input), TIMER_COVER, 120, None) };
                }
            }
            WM_TIMER if e.w.0 == TIMER_COVER => {
                let _ = unsafe { KillTimer(Some(self.input), TIMER_COVER) };
                self.cover_due = false;
                self.cover();
            }
            WM_TIMER if e.w.0 == TIMER_TONE => {
                let _ = unsafe { KillTimer(Some(self.input), TIMER_TONE) };
                self.strip.settle();
            }
            WM_SHOT => drop(unsafe { SetTimer(Some(self.input), TIMER_SHOT, screenshot::STAY, None) }),
            WM_TIMER if e.w.0 == TIMER_SHOT => {
                if screenshot::over() {
                    let _ = unsafe { KillTimer(Some(self.input), TIMER_SHOT) };
                    self.shot_over = true; // what changed meanwhile was not looked at
                }
            }
            WM_DRAG => self.drag((e.w.0 > 0).then(|| (e.point(), e.w.0 == 2))),
            WM_TIMER if e.w.0 == TIMER_EDGE => self.watch_edge(),
            WM_TIMER if e.w.0 == TIMER_GONE => {
                let _ = unsafe { KillTimer(Some(self.input), TIMER_GONE) };
                if !self.visible {
                    self.show(false);
                }
            }
            WM_TIMER if e.w.0 == TIMER_SPRING => self.spring(),
            // Out of the panel: it would only cover the apps to drop into.
            WM_TIMER if e.w.0 == TIMER_GIVE => {
                if !unsafe { PtInRect(&self.panel.glass(), cursor()) }.as_bool() {
                    self.close_panel();
                    let _ = unsafe { KillTimer(Some(self.input), TIMER_GIVE) };
                }
            }
            WM_GIVEN => drop(unsafe { KillTimer(Some(self.input), TIMER_GIVE) }),
            WM_TOASTS => self.show_toasts(),
            WM_TRAY => self.tray_changed(),
            WM_CONTROLS if self.panel.owner() == Some(CONTROL) => self.panel.refresh(),
            WM_ICONS => {
                for (id, px, image) in apps::loaded(self.input) {
                    let bitmap = image.and_then(|i| self.gpu.as_ref()?.bitmap(i.w, i.h, &i.px).ok()?.cast().ok());
                    // Read for another size, or gone since: no longer of use.
                    if let Some(a) = self.apps.iter_mut().find(|a| a.id == id && matches!(a.icon, Icon::Asked(p) if p == px)) {
                        a.icon = Icon::Known(bitmap);
                    }
                }
                self.dirty = true;
            }
            WM_ENTRIES | WM_FOUND | WM_CLIPS | WM_SIGNS => self.panel.refresh(),
            WM_VERBS => {
                // Not the answer to an earlier question.
                let Some(o) = verbs::answer() else { return };
                if self.asked.as_ref().is_some_and(|a| a.0 == o.launch) {
                    self.open_app_menu(o);
                } else if self.asked_here.as_ref().is_some_and(|a| name_of(&a.0) == o.launch) {
                    self.open_bar_menu(o.recent);
                } else {
                    self.offered = Some(o);
                    self.offer();
                }
            }
            WM_TIMER if e.w.0 == TIMER_PEEK => {
                let _ = unsafe { KillTimer(Some(self.input), TIMER_PEEK) };
                self.open_preview();
            }
            WM_TIMER if e.w.0 == TIMER_UNPEEK => self.close_preview(),
            WM_TIMER if e.w.0 == TIMER_VERBS && self.asked_here.is_some() => self.open_bar_menu(vec![]),
            WM_TIMER if e.w.0 == TIMER_VERBS => self.open_app_menu(Options::default()),
            WM_TIMER if e.w.0 == TIMER_AHEAD => {
                let _ = unsafe { KillTimer(Some(self.input), TIMER_AHEAD) };
                emoji::prepare(self.input, self.s);
                entries::refresh(self.input, self.start_px());
                // Right after signing in Explorer may not answer yet.
                if entries::lists().all.is_empty() {
                    unsafe { SetTimer(Some(self.input), TIMER_AHEAD, 15_000, None) };
                }
            }
            WM_UPDATE => (self.dirty, self.panel.dirty) = (true, true),
            WM_LBUTTONUP if std::mem::take(&mut self.spent) => {}
            WM_SPEAKER => self.tell_volume(),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK if self.hit() == Some(Kind::Status) => self.hold_volume(),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK if let Some(Kind::App(i)) = self.hit() => self.pick_up(i, self.on_screen(&e)),
            WM_LBUTTONDBLCLK => self.double = true,
            // Let go where nobody could tell us, as under a question for administrator rights.
            WM_MOUSEMOVE if self.pressed() && e.w.0 & MK_LBUTTON.0 as usize == 0 => drop(self.let_go()),
            WM_MOUSEMOVE if self.held.is_some() => self.drag_volume(self.on_screen(&e).x),
            WM_MOUSEMOVE if self.carry.is_some() => {
                if !self.move_app(self.on_screen(&e)) {
                    self.mouse_move(&e);
                }
            }
            WM_MOUSELEAVE if self.pressed() => {}
            // Not in the middle of something.
            WM_RBUTTONUP | WM_MBUTTONUP if self.carried().is_some() => {}
            WM_LBUTTONUP if self.pressed() => {
                if self.let_go() {
                    self.click(e.msg);
                }
            }
            WM_MOUSEWHEEL if self.hit() == Some(Kind::Status) => {
                self.turn += (e.w.0 >> 16) as i16 as i32;
                let notches = self.turn / WHEEL_DELTA as i32;
                self.turn %= WHEEL_DELTA as i32;
                if let Some(v) = self.speaker.as_ref().filter(|_| notches != 0) {
                    v.turn(notches as f32 * 0.02);
                }
            }
            WM_MOUSEMOVE => self.mouse_move(&e),
            WM_MOUSELEAVE => {
                self.set_hover(false);
                self.peek_at(None);
            }
            WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => self.click(e.msg),
            WM_HOTKEY | WM_CLOSE => unsafe { PostQuitMessage(0) },
            WM_TIMER if e.w.0 == TIMER_REFRESH => {
                let _ = unsafe { KillTimer(Some(self.input), TIMER_REFRESH) };
                self.refresh();
            }
            WM_TIMER | WM_POWERBROADCAST => {
                arm_minute(self.input);
                self.cover(); // in case nothing told
                (self.dirty, self.panel.dirty) = (true, true);
            }
            WM_SETTINGCHANGE => {
                self.light = light_theme();
                self.layout();
            }
            // Also sent when a window is first put on a screen of another scale.
            WM_DPICHANGED if self.dpi_now() == self.dpi => {}
            WM_DISPLAYCHANGE | WM_DPICHANGED => self.rebuild(),
            m if m == window::taskbar_created() => {
                taskbar::watch();
                taskbar::set_hidden(taskbar::hidden());
                self.layout();
            }
            m if m == window::shell_hook() => {
                const REDRAW: usize = 6;
                const FLASH: usize = 0x8006;
                match e.w.0 {
                    REDRAW => return,
                    FLASH => drop(self.flashing.insert(e.l.0)),
                    _ => {}
                }
                // Opening one window sends several of these: handle them together.
                unsafe { SetTimer(Some(self.input), TIMER_REFRESH, 60, None) };
            }
            _ => {}
        }
    }

    fn handle_panel(&mut self, e: &Event) {
        if self.panel.owner().is_none() {
            return;
        }
        match e.msg {
            WM_TIMER if !self.panel.visible() => return self.reveal_panel(true),
            WM_CLOSE => return self.close_panel(),
            _ => {}
        }
        if self.popup.owner().is_some() || self.asked.is_some() {
            match e.msg {
                WM_KEYDOWN if self.popup.owner().is_some() => return self.handle_popup(e),
                WM_CHAR if self.popup.owner().is_some() && e.w.0 == b' ' as usize => return self.handle_popup(e),
                // Next to the menu: that closes it, and only the right button and typing go on to the panel.
                WM_LBUTTONUP => return self.close_popup(),
                WM_KEYDOWN | WM_CHAR | WM_RBUTTONUP | WM_MOUSEWHEEL => self.close_popup(),
                _ => {}
            }
        }
        let front = unsafe { GetForegroundWindow() } == self.panel.hwnd;
        let action = self.panel.handle(e);
        if self.panel.owner().is_none() {
            self.panel_closed(front);
        }
        if let Some(a) = action {
            self.act(a);
        }
    }

    fn handle_popup(&mut self, e: &Event) {
        if self.popup.owner().is_none() {
            return;
        }
        if e.msg == WM_TIMER {
            return self.reveal_panel(true);
        }
        let action = self.popup.handle(e);
        if self.popup.owner().is_none() {
            self.close_popup();
        }
        if let Some(a) = action {
            // The Start panel shows what became of its pins.
            if !matches!(a, Action::ToggleStartPin(_) | Action::StartPinFirst(_) | Action::ToggleBarPin(..)) {
                self.close_panel();
            }
            self.act(a);
        }
    }

    /// The display or the GPU went away. Retried by the next event if it is not back yet.
    fn rebuild(&mut self) {
        if let Err(e) = self.display_changed() {
            eprintln!("display: {e}");
        }
    }

    fn frame(&mut self) {
        if self.flights.at_window() {
            self.cover();
        }
        if self.strip.turning() {
            self.strip.step();
            (self.dirty, self.strip_dirty) = (true, true);
        }
        self.attend();
        self.flights.tone = self.strip.tone.unwrap_or(self.flights.tone);
        if self.flights.active()
            && let Some(gpu) = &self.gpu
        {
            let sky = self.flights.sky;
            self.out.extend(self.flights.step(gpu, self.strip.ready(), self.hold).into_iter().map(|h| Cross::Back(h, sky)));
            if !self.flights.active() {
                self.strip.uncovered();
                self.hear_tone();
            }
        }
        // Several windows in one frame: only the last one waits for the monitor.
        let panel = self.panel.dirty && self.panel.visible();
        if std::mem::take(&mut self.strip_dirty)
            && let Some(gpu) = &self.gpu
            && let Err(e) = self.strip.paint(gpu, !self.flights.active())
        {
            return self.lost(e);
        }
        if (self.dirty || self.animating()) && self.visible {
            self.draw(!panel);
        }
        self.dirty = false;
        if panel {
            let Some(gpu) = &self.gpu else { return };
            if let Err(e) = self.panel.paint(gpu, &self.panel_fonts, self.light) {
                return self.lost(e);
            }
        }
        let Some(gpu) = &self.gpu else { return };
        let others = [&mut self.popup, &mut self.preview, &mut self.banner].into_iter().filter(|p| p.dirty && p.visible());
        let done: Result<()> = others.map(|p| p.paint(gpu, &self.panel_fonts, self.light)).collect();
        if let Err(e) = done {
            self.lost(e);
        }
    }

    /// The GPU was reset or removed: everything on it is rebuilt by the next frame.
    fn lost(&mut self, e: Error) {
        eprintln!("render: {e}");
        self.panel.close();
        self.popup.close();
        self.preview.close();
        self.banner.close();
        self.strip.hide();
        self.flights.clear().into_iter().for_each(raise);
        (self.surface, self.gpu) = (None, None);
        self.drop_bitmaps();
        self.dirty = true;
    }

    /// Where the icon of every window is on the screen.
    fn icon_rects(&self) -> HashMap<isize, RECT> {
        let base = self.win.top as f32 + icon_base(self.s);
        let mut out = HashMap::new();
        for slot in &self.shown {
            let Kind::App(i) = slot.kind else { continue };
            let (cx, half) = (self.win.left as f32 + self.left + slot.x + slot.w / 2.0, slot.w * ICON / CELL / 2.0);
            let r = RECT { left: (cx - half) as i32, top: (base - 2.0 * half) as i32, right: (cx + half) as i32, bottom: base as i32 };
            out.extend(self.apps.get(i).into_iter().flat_map(|a| &a.windows).map(|h| (h.0 as isize, r)));
        }
        out
    }

    fn draw(&mut self, wait: bool) {
        if self.gpu.is_none() {
            self.rebuild();
        }
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().min(0.05);
        self.last = now;
        self.amount = ease(self.amount, self.wave(), dt, 0.07);
        self.heat = ease(self.heat, self.hot.is_some() as u8 as f32, dt, 0.05);
        for a in &mut self.apps {
            a.bounce = a.bounce.filter(|b| b.elapsed().as_secs_f32() < 2.5);
            a.shift = ease(a.shift, 0.0, dt, 0.06);
        }

        let s = self.s;
        let (shown, l, r) = magnify(&self.base, self.width, self.mouse.0 - self.left, self.amount, s);
        self.shown = shown;
        let icons = self.icon_rects();
        if let Some(gpu) = &self.gpu {
            self.flights.set_icons(gpu, icons);
        }
        if self.fonts.is_none() {
            self.fonts = Fonts::new(&self.dw, s).ok();
        }
        let Some(mut surface) = self.surface.take() else { return };
        let (Some(gpu), Some(fonts)) = (&self.gpu, &self.fonts) else { return };
        apps::load_icons(self.input, &mut self.apps, (ICON * (1.0 + GROW) * s).ceil() as i32);
        for (i, b) in self.tray.iter_mut().filter(|t| t.1.is_none()) {
            *b = i.image.as_ref().and_then(|i| gpu.bitmap(i.w, i.h, &i.px).ok()?.cast().ok());
        }

        let (l, r) = (self.left + l, self.left + r);
        let glass = Glass {
            pill: [(l + r) / 2.0, (ABOVE + BAR / 2.0) * s, (r - l) / 2.0, BAR / 2.0 * s],
            opt: [17.0 * s, s, 0.0, 1.0],
            tint: if self.light { [0.96, 0.97, 1.0, 0.45] } else { [0.07, 0.08, 0.10, 0.42] },
            cur: [self.mouse.0, self.mouse.1, if self.hover { self.amount.max(self.heat) } else { self.amount }, 0.0],
            ..Default::default()
        };
        let tip = self.tip_rect().map(|r| Glass {
            pill: [(r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0, (r.right - r.left) / 2.0, (r.bottom - r.top) / 2.0],
            opt: [(r.bottom - r.top) / 2.0, s * 0.7, 0.0, 1.3],
            tint: [glass.tint[0], glass.tint[1], glass.tint[2], 0.55],
            ..Default::default()
        });
        let size = ((self.win.right - self.win.left) as u32, (self.win.bottom - self.win.top) as u32);
        let over = self.flights.pictures((self.win.left, self.win.top), 1.0, Some(self.win.top + (ABOVE * s) as i32));
        let done = gpu.render(&mut surface, size, (self.win.left, self.win.top), &[&[glass][..], tip.as_slice()].concat(), &over, wait, |c, brush| {
            self.paint(&Ui { c, brush, fonts, light: self.light, hover: None, hits: vec![] });
        });
        self.surface = Some(surface);
        if let Err(e) = done {
            self.lost(e);
        }
    }
}

fn cursor() -> POINT {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    p
}

/// How to tell the answer for one app from the one for another.
fn name_of(id: &Ident) -> String {
    format!("{}|{}", id.aumid, id.exe)
}

/// `recent`: names and paths of files.
fn app_menu(a: &App, recent: Vec<(String, String)>) -> Menu {
    let mut rows = vec![];
    let store = a.id.exe.is_empty() || a.id.exe.contains(r"\windowsapps\") || a.id.exe.ends_with("applicationframehost.exe");
    for (name, path) in recent {
        let glyph = if std::path::Path::new(&path).is_dir() { "\u{E8B7}" } else { "\u{E8A5}" };
        // A Store app has no program to pass a file to: the one Windows has for such files gets it.
        rows.push(Item::Row(glyph, name, if store { Action::Open(path) } else { Action::OpenWith(a.id.exe.clone(), format!("\"{path}\"")) }));
    }
    if !rows.is_empty() {
        rows.push(Item::Line);
    }
    // Too many windows would run off the screen; clicking the icon still walks through all of them.
    for h in a.windows.iter().take(10) {
        rows.push(Item::Row("\u{E737}", apps::title(*h), Action::Raise(*h)));
    }
    if !a.windows.is_empty() {
        rows.push(Item::Line);
    }
    rows.push(Item::Row("\u{E710}", "Mở cửa sổ mới".into(), Action::Launch(a.id.clone())));
    let (glyph, text) = if a.pinned { ("\u{E77A}", "Bỏ ghim") } else { ("\u{E718}", "Ghim vào thanh") };
    rows.push(Item::Row(glyph, text.into(), Action::TogglePin(a.id.clone())));
    if !a.windows.is_empty() {
        let text = if a.windows.len() > 1 { "Đóng tất cả cửa sổ" } else { "Đóng" };
        rows.push(Item::Row("\u{E711}", text.into(), Action::CloseWindows(a.id.clone())));
    }
    Menu(rows)
}

fn file_row(path: &str) -> Item {
    Item::Row("\u{E838}", "Mở vị trí tệp".into(), Action::OpenWith("explorer.exe".into(), format!("/select,\"{path}\"")))
}

fn power_menu() -> Menu {
    Menu(vec![
        Item::Row("\u{F3B1}", "Đăng xuất".into(), Action::Shutdown(&["/l"])),
        Item::Row("\u{E777}", "Khởi động lại".into(), Action::Shutdown(&["/r", "/t", "0"])),
        Item::Row("\u{E7E8}", "Tắt máy".into(), Action::Shutdown(&["/s", "/t", "0"])),
        Item::Line,
        Item::Row("\u{E708}", "Ngủ".into(), Action::Sleep),
        Item::Row("\u{E72E}", "Khóa".into(), Action::Lock),
    ])
}

fn bar_menu() -> Menu {
    let taskbar = if taskbar::hidden() { "Hiện taskbar Windows" } else { "Ẩn taskbar Windows" };
    let check = if autostart::enabled() { "\u{E73D}" } else { "\u{E739}" };
    // The mouse is just below: what is used most comes last, and what must not be hit by accident first.
    Menu(vec![
        Item::Row("\u{E7E8}", "Thoát (Ctrl+Alt+Shift+R)".into(), Action::Quit),
        Item::Line,
        Item::Row("\u{E90E}", taskbar.into(), Action::ToggleWindowsTaskbar),
        Item::Row(check, "Khởi động cùng Windows".into(), Action::ToggleAutostart),
        Item::Update,
        Item::Line,
        Item::Row("\u{E80F}", "Về màn hình chính".into(), Action::ShowDesktop),
        Item::Row("\u{E713}", "Cài đặt Windows".into(), Action::Open("ms-settings:".into())),
        Item::Row("\u{E9D9}", "Task Manager".into(), Action::TaskManager),
    ])
}

fn raise(h: HWND) {
    raise_behind(h, HWND_TOPMOST);
}

/// `front`: a topmost window that is to stay in front of it, even for a moment.
fn raise_behind(h: HWND, front: HWND) {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_RESTORE);
        }
        if !SetForegroundWindow(h).as_bool() || GetForegroundWindow() != h {
            // Not allowed to give it the focus, as in the middle of a drag from another app: at least show it.
            let topmost = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
            for after in [front, HWND_NOTOPMOST].into_iter().take(if topmost { 1 } else { 2 }) {
                let _ = SetWindowPos(h, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
            }
        }
    }
}

fn arm_minute(h: HWND) {
    let t = unsafe { GetLocalTime() };
    let ms = 60_000 - t.wSecond as u32 * 1000 - t.wMilliseconds as u32 + 20;
    unsafe { SetTimer(Some(h), TIMER_MINUTE, ms, None) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::ui::picture;

    /// A bar in memory: an app is moved, put down and brought back. Pictures in target\test, nothing on the screen, and
    /// no pins, so that none are saved. `cargo test moving_an_app -- --ignored`
    #[test]
    #[ignore]
    fn moving_an_app() {
        unsafe { windows::Win32::System::Ole::OleInitialize(None) }.unwrap();
        window::register().unwrap();
        let mut b = Bar::new(true, None).unwrap();
        b.apps = ["notepad", "mspaint", "cmd", "taskmgr", "charmap", "control"].map(|n| {
            let exe = format!(r"C:\Windows\System32\{n}.exe");
            App { pinned: false, ..apps::pin_of(n, &exe, &exe) }
        }).into();
        (b.s, b.left, b.mouse) = (2.0, SIDE * 2.0, (0.0, 100.0));
        (b.base, b.width) = b.slots(2.0);
        b.shown = b.base.clone();
        b.fonts = Fonts::new(&b.dw, 2.0).ok();
        b.apps[1].windows = vec![b.view];
        b.told(&b.apps[1].id.clone());
        b.told(&b.apps[4].id.clone());
        let ids = |b: &Bar| b.apps.iter().map(|a| a.id.clone()).collect::<Vec<_>>();
        let was = ids(&b);
        let shot = |b: &mut Bar, name: &str| {
            let fonts = b.fonts.take().unwrap();
            let size = (b.width + 4.0 * SIDE, (ABOVE + BAR + MARGIN) * 2.0);
            let wic = b.wic.clone();
            picture(&format!("target/test/{name}.png"), size, 1.0, false, |ui| {
                for a in &mut b.apps {
                    a.icon = Icon::Known(apps::shell_icon(ui.c, &wic, &a.launch, 96));
                }
                b.paint(&Ui { c: ui.c, brush: ui.brush, fonts: &fonts, light: false, hover: None, hits: vec![] });
            });
            b.fonts = Some(fonts);
        };
        shot(&mut b, "bar-rest");
        let middle = |b: &Bar, i: usize| (b.left + b.base[i + 1].x + b.base[i + 1].w / 2.0) as i32;
        let start = POINT { x: middle(&b, 0) + 6, y: 150 };
        b.pick_up(0, start);
        assert!(!b.move_app(POINT { x: start.x + 5, ..start }), "still a click");
        assert!(b.move_app(POINT { x: middle(&b, 3) + 25, ..start }));
        assert_eq!(b.carried(), Some(3));
        assert_eq!((b.apps[0].shift, b.apps[2].shift, b.apps[4].shift), (CELL * 2.0, CELL * 2.0, 0.0), "drawn where they were, about to slide");
        b.apps.iter_mut().for_each(|a| a.shift *= 0.3);
        shot(&mut b, "bar-moving");
        b.put_down(true);
        assert_eq!(ids(&b), [&was[1..4], &was[..1], &was[4..]].concat());
        assert!(b.apps[3].shift.abs() < CELL * 2.0 && b.apps[3].shift != 0.0 && !b.spent);
        // And one brought back with Esc.
        b.apps.iter_mut().for_each(|a| a.shift = 0.0);
        let now = ids(&b);
        b.pick_up(4, POINT { x: middle(&b, 4), y: 150 });
        assert!(b.move_app(POINT { x: -900, y: 150 }));
        assert_eq!(b.carried(), Some(0));
        b.put_down(false);
        assert!(ids(&b) == now && b.spent && b.carry.is_none());
        b.seen_by_user(&was[1]);
        assert_eq!(b.unread, [was[4].clone()]);
    }
}
