//! Windows pulled into their icon on the bar when minimized, and back out of it, like the genie of macOS. Windows' own
//! animation is short and fades away halfway.
//!
//! By the time Windows tells that a window is being minimized, its own animation runs already. So it has to be turned
//! off just before: when the bar itself minimizes, or when the mouse goes down where a window has its minimize button
//! (it minimizes when the button comes up), or when a shortcut for it was pressed (`winkey` holds that back). A picture of the window, taken off the screen, then lies over it until it
//! is gone. With something else over the window, such as a note that stays on top, the window is asked for its picture
//! instead, and that flies below the other thing. Windows minimized any other way, such as by their app, keep the animation of Windows.
//!
//! DWM thumbnails would need no picture, but they only draw rectangles, and enough of them for a curve run at 36 fps.

use std::collections::HashMap;
use std::sync::atomic::{AtomicIsize, Ordering::SeqCst};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use super::union;
use crate::render::gpu::{Glass, Gpu, Picture, Surface};
use crate::system::apps::cloaked;
use crate::system::print::Print;
use crate::window;

/// The mouse went down on the minimize button of window `w`.
pub const WM_PRESSED: u32 = WM_APP + 7;

/// Seconds from window to icon.
const TIME: f32 = 0.42;
/// On the way up the picture is in its place at this `t`; what is left is for the window to take over.
const THERE: f32 = 0.15;
/// The window is asked to come back a little earlier: it takes a few frames to be seen below its picture.
const ASK: f32 = 0.27;
/// How long a restored window gets to draw itself, then how long its picture takes to fade. The picture is coarse:
/// cutting to the sharp window at once looks like a jolt.
const PAINT: f32 = 0.04;
const FADE: f32 = 0.1;
/// The strip is drawn, but takes a few frames to be seen.
const SETTLE: f32 = 0.06;
/// The window was not minimized after all, or hangs and does not come up: let go of its picture.
const GIVE_UP: f32 = 0.4;
/// Minimized windows whose picture is kept for the way back, some 2 MB each. The others come back the way of Windows.
const KEEP: usize = 5;
/// How long a covered window may take to draw its picture: the bar stands still until then.
const ANSWER: Duration = Duration::from_millis(150);
/// How long taking the pictures of several windows may go on. The rest then goes without.
const ALL: Duration = Duration::from_millis(100);
/// How long pictures may wait for `hold` to end.
const HOLD: f32 = 1.2;

#[derive(PartialEq, Clone, Copy)]
enum Stage {
    /// Over the window, which is about to be minimized.
    Waiting(Instant),
    Down,
    Up,
}

struct Flight {
    hwnd: HWND,
    picture: Picture,
    /// Where the window is when open.
    open: RECT,
    /// It stands on the strip along the edge of the screen, which then flies with it: down to this row.
    ground: Option<i32>,
    /// The colour of that strip.
    tone: [f32; 3],
    /// 0 at the window, 1 in the icon.
    t: f32,
    stage: Stage,
    /// On the way up: when the window was asked to come back, and when it was.
    asked: Option<Instant>,
    back: Option<Instant>,
    /// How far the picture has faded, 0..1.
    gone: f32,
}

impl Flight {
    /// The window is back; its picture only stands in for the strip, until that is there too.
    fn only_ground(&self) -> bool {
        self.gone == 1.0
    }

    fn shape(&self) -> [f32; 3] {
        shape(if self.stage == Stage::Up { ((self.t - THERE) / (1.0 - THERE)).max(0.0) } else { self.t })
    }
}

pub struct Flights {
    /// Shown around everything that flies, right behind the bar. Clicks go through it.
    pub sky: HWND,
    bar: HWND,
    surface: Option<Surface>,
    area: RECT,
    /// The edge of the screen that the strip fills below large windows, if it does now.
    pub ground: Option<RECT>,
    /// The colour it has there now.
    pub tone: [f32; 3],
    /// Icons on screen, by window.
    icons: HashMap<isize, RECT>,
    now: Vec<Flight>,
    /// Pictures of minimized windows, where those were, and the colour of the strip below. The last one, the likeliest to
    /// come back, is as sharp as it was taken; the others are made smaller.
    kept: Vec<(HWND, Picture, RECT, [f32; 3], bool)>,
    /// Windows that come and go at once, below others that fly.
    quiet: Vec<HWND>,
    last: Instant,
    /// When the strip was last not ready.
    bare: Instant,
}

static NOTIFY: AtomicIsize = AtomicIsize::new(0);

/// `bar` is to get WM_PRESSED.
pub fn watch(bar: HWND) {
    NOTIFY.store(bar.0 as isize, SeqCst);
    unsafe { SetWinEventHook(EVENT_SYSTEM_CAPTURESTART, EVENT_SYSTEM_CAPTURESTART, None, Some(on_capture), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) };
}

/// Some window took the mouse: a button went down in it.
extern "system" fn on_capture(_: HWINEVENTHOOK, _: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
    let mut p = POINT::default();
    unsafe {
        let top = GetAncestor(h, GA_ROOT);
        if GetCursorPos(&mut p).is_ok() && frame_of(top).is_some_and(|r| on_minimize(&r, p, GetDpiForWindow(top) as f32 / 96.0)) {
            let _ = PostMessageW(Some(HWND(NOTIFY.load(SeqCst) as _)), WM_PRESSED, WPARAM(top.0 as usize), LPARAM(0));
        }
    }
}

/// Is `p` where windows have their minimize button, the third from the right? Going by the place also finds the ones
/// apps draw themselves, and a wrong guess does no harm.
fn on_minimize(r: &RECT, p: POINT, s: f32) -> bool {
    let (x, y) = ((r.right - p.x) as f32 / s, (p.y - r.top) as f32 / s);
    (80.0..150.0).contains(&x) && (0.0..48.0).contains(&y)
}

/// How far the top edge, the bottom edge and the bend are at `t`. The window first bends into a funnel that ends in the
/// icon, then slides down through it, its lower edge ahead.
fn shape(t: f32) -> [f32; 3] {
    let soft = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    [soft((t - 0.2) / 0.8), soft(t / 0.65), soft(t / 0.45)]
}

/// How many times smaller `r` is photographed and drawn: a few MB whatever the screen, and too fast to look soft.
fn coarse(r: &RECT) -> i32 {
    let area = (r.right - r.left) as f32 * (r.bottom - r.top) as f32;
    (area / 1.1e6).sqrt().ceil().max(1.0) as i32
}

fn frame_of(h: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32) }.ok()?;
    (r.right > r.left && r.bottom > r.top).then_some(r)
}

fn meet(a: &RECT, b: &RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

fn holds(a: &RECT, b: &RECT) -> bool {
    a.left <= b.left && a.top <= b.top && a.right >= b.right && a.bottom >= b.bottom
}

/// Every window above `h`, the nearest first.
fn above(h: HWND) -> impl Iterator<Item = HWND> {
    // The order may change on the way: never go round for ever.
    std::iter::successors(Some(h), |h| unsafe { GetWindow(*h, GW_HWNDPREV) }.ok()).skip(1).take(5000)
}

/// Does `w` lie over the part `r` of `h`? Not what belongs to `h`, goes with it and may be in its picture; nor the
/// windows of the bar, which no picture shows; nor what lets the mouse through, mostly large and empty.
fn covers(w: HWND, h: HWND, r: &RECT) -> bool {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(w, Some(&mut pid));
        IsWindowVisible(w).as_bool()
            && pid != std::process::id()
            && GetAncestor(w, GA_ROOTOWNER) != h
            && GetWindowLongPtrW(w, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 == 0
            && frame_of(w).is_some_and(|f| meet(&f, r))
            && !cloaked(w)
    }
}

fn topmost(h: HWND) -> bool {
    unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 }
}

fn pressed() -> bool {
    [VK_LBUTTON, VK_RBUTTON].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0)
}

fn native_animation(h: HWND, on: bool) -> bool {
    let off = BOOL::from(!on);
    unsafe { DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, &off as *const _ as _, 4) }.is_ok()
}

/// Did the user leave window animations on?
fn wanted() -> bool {
    let mut a = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, ..Default::default() };
    unsafe { SystemParametersInfoW(SPI_GETANIMATION, a.cbSize, Some(&mut a as *mut _ as _), Default::default()) }.is_ok() && a.iMinAnimate != 0
}

impl Flights {
    /// Pictures fly behind the window `bar`.
    pub fn new(bar: HWND) -> Result<Flights> {
        let sky = window::create(WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP)?;
        Ok(Flights { sky, bar, surface: None, area: RECT::default(), ground: None, tone: [0.0; 3], icons: HashMap::new(), now: vec![], kept: vec![], quiet: vec![], last: Instant::now(), bare: Instant::now() })
    }

    /// Put `picture` over the place of `h`, or into its icon. `false`: nothing flies.
    fn start(&mut self, gpu: &Gpu, h: HWND, picture: Picture, open: RECT, tone: [f32; 3], up: bool) -> bool {
        // Programs run as administrator do not let this one change them: they keep the animation of Windows.
        let Some(icon) = self.icons.get(&(h.0 as isize)).filter(|_| native_animation(h, false)) else { return false };
        let first = self.now.is_empty();
        let ground = self.ground.filter(|g| open.left <= g.left + 4 && open.right >= g.right - 4 && (open.bottom - g.top).abs() <= 16).map(|g| g.bottom);
        let place = union(RECT { bottom: ground.unwrap_or(open.bottom), ..open }, *icon);
        self.area = if first { place } else { union(self.area, place) };
        let (t, stage) = if up { (1.0, Stage::Up) } else { (0.0, Stage::Waiting(Instant::now())) };
        self.now.push(Flight { hwnd: h, picture, open, ground, tone, t, stage, asked: None, back: None, gone: 0.0 });
        self.last = Instant::now();
        let a = self.area;
        // Below whatever stays on top of the window too: that would vanish under the picture for a moment.
        let front = above(h).find(|w| *w == self.bar || topmost(*w) && covers(*w, h, &a)).unwrap_or(self.bar);
        unsafe {
            // Behind the last topmost window it would become an ordinary one, and the window come up over it.
            if !topmost(self.sky) {
                let _ = SetWindowPos(self.sky, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
            }
            let _ = SetWindowPos(self.sky, Some(front), a.left, a.top, a.right - a.left, a.bottom - a.top, SWP_NOACTIVATE);
        }
        if self.surface.is_none() {
            self.surface = gpu.surface(self.sky).ok();
        }
        if let Some(s) = &self.surface {
            let _ = gpu.enlarge(s, coarse(&a) as f32);
        }
        if self.draw(gpu).is_err() {
            self.end(gpu, self.now.len() - 1);
            return false;
        }
        let _ = unsafe { ShowWindow(self.sky, SW_SHOWNOACTIVATE) };
        true
    }

    /// `h` is about to be minimized: be ready.
    pub fn minimize(&mut self, gpu: &Gpu, h: HWND) {
        if unsafe { IsIconic(h) }.as_bool() || !self.icons.contains_key(&(h.0 as isize)) || !wanted() {
            return;
        }
        if let Some(i) = self.now.iter().position(|f| f.hwnd == h) {
            self.end(gpu, i);
        }
        // Off right away: the button may come up while the picture is taken.
        if let Some(open) = frame_of(h).filter(|_| native_animation(h, false))
            && !self.photo(gpu, h, &open, ANSWER).is_some_and(|picture| self.start(gpu, h, picture, open, self.tone, false))
        {
            native_animation(h, true);
        }
    }

    /// All these `windows` on the screen `area` are about to be minimized at once. Returns the ones it concerns, the front
    /// one last.
    pub fn minimize_all(&mut self, gpu: &Gpu, windows: &[HWND], area: &RECT) -> Vec<HWND> {
        let first = unsafe { GetTopWindow(None) }.ok();
        let order = std::iter::successors(first, |h| unsafe { GetWindow(*h, GW_HWNDNEXT) }.ok()).take(5000);
        let all: Vec<_> = order.filter(|h| windows.contains(h) && !unsafe { IsIconic(*h) }.as_bool()).filter_map(|h| Some((h, frame_of(h)?))).collect();
        if let [(one, _)] = all[..] {
            self.minimize(gpu, one);
        } else if wanted() {
            for (h, _) in &all {
                if let Some(i) = self.now.iter().position(|f| f.hwnd == *h) {
                    self.end(gpu, i);
                }
            }
            let since = Instant::now();
            let mut taken = vec![];
            // One picture of the screen for all that nothing lies over.
            let mut screen = None;
            for (i, (h, open)) in all.iter().enumerate() {
                if !self.icons.contains_key(&(h.0 as isize)) || !native_animation(*h, false) {
                    continue;
                }
                let seen = !all[..i].iter().any(|over| holds(&over.1, open)) && taken.len() < KEEP && since.elapsed() < ALL;
                let picture = if !seen {
                    None
                } else if holds(area, open) && !above(*h).any(|w| covers(w, *h, open)) {
                    screen.get_or_insert_with(|| Print::screen(*area)).as_ref().and_then(|p| gpu.photo(open, coarse(open), Some(p)).ok())
                } else {
                    // The front one is what the user looks at. The others have what is left of the time.
                    self.photo(gpu, *h, open, if i == 0 { ANSWER } else { ALL.saturating_sub(since.elapsed()) })
                };
                match picture {
                    Some(p) => taken.push((*h, p, *open)),
                    None => self.quiet.push(*h),
                }
            }
            for (h, picture, open) in taken.into_iter().rev() {
                if !self.start(gpu, h, picture, open, self.tone, false) {
                    native_animation(h, true);
                }
            }
            self.speak();
        }
        all.into_iter().rev().map(|w| w.0).collect()
    }

    /// Fly all these out of their icons. `false`: none does, restore them right away.
    pub fn restore_all(&mut self, gpu: &Gpu, windows: &[HWND]) -> bool {
        for h in windows {
            if !self.restore(gpu, *h) && native_animation(*h, false) {
                self.quiet.push(*h);
            }
        }
        self.speak();
        self.active()
    }

    /// Nothing flies any more: give the quiet windows their animation back.
    fn speak(&mut self) {
        if self.now.is_empty() {
            self.quiet.drain(..).for_each(|h| _ = native_animation(h, true));
        }
    }

    fn photo(&self, gpu: &Gpu, h: HWND, open: &RECT, limit: Duration) -> Option<Picture> {
        let print = if above(h).any(|w| covers(w, h, open)) {
            // One that Windows enlarges draws its picture in another size.
            let same = unsafe { GetDpiForWindow(h) == GetDpiForWindow(self.bar) };
            Some(same.then(|| Print::take_within(h, limit)).flatten()?)
        } else {
            None
        };
        gpu.photo(open, coarse(open), print.as_ref()).ok()
    }

    /// Fly the minimized window `h` out of its icon. `false`: it cannot, restore it right away.
    pub fn restore(&mut self, gpu: &Gpu, h: HWND) -> bool {
        if let Some(f) = self.now.iter_mut().find(|f| f.hwnd == h) {
            // On its way down: turn round.
            if matches!(f.stage, Stage::Waiting(_) | Stage::Down) {
                // From the same shape on.
                (f.stage, f.t) = (Stage::Up, THERE + (1.0 - THERE) * f.t);
            }
            return true;
        }
        let Some(i) = self.kept.iter().position(|k| k.0 == h) else { return false };
        let (_, picture, open, tone, _) = self.kept.remove(i);
        wanted() && self.start(gpu, h, picture, open, tone, true)
    }

    fn draw(&mut self, gpu: &Gpu) -> Result<()> {
        let a = self.area;
        let k = coarse(&a) as f32;
        let Some(mut surface) = self.surface.take() else { return Err(E_FAIL.into()) };
        let size = |v: i32| (v as f32 / k).ceil() as u32;
        let done = gpu.genie(&mut surface, (size(a.right - a.left), size(a.bottom - a.top)), &self.pictures((a.left, a.top), k, None));
        self.surface = Some(surface);
        done
    }

    /// Everything flying, for a window at `origin` drawn `k` times smaller. The bar draws the part below its upper edge
    /// `bar` (a row of the screen) itself, over its glass and under its icons.
    pub fn pictures(&self, origin: (i32, i32), k: f32, bar: Option<i32>) -> Vec<(&Picture, Glass)> {
        let local = |r: &RECT| [r.left - origin.0, r.top - origin.1, r.right - origin.0, r.bottom - origin.1].map(|v| v as f32 / k);
        self.now
            .iter()
            // Not under a pressed button: the window itself is still there, and sharper.
            .filter(|f| !(pressed() && matches!(f.stage, Stage::Waiting(_))))
            // A window that reaches below the bar stays there.
            .filter(|f| bar.is_none_or(|y| f.open.bottom <= y + 4))
            .filter_map(|f| {
                let [top, bottom, bend] = f.shape();
                let icon = self.icons.get(&(f.hwnd.0 as isize))?;
                let row = |y: i32| (y - origin.1) as f32 / k;
                let from = match bar {
                    Some(_) if f.only_ground() => return None,
                    Some(y) => row(y),
                    None if f.only_ground() => row(f.open.bottom),
                    None => 0.0,
                };
                let ground = f.ground.filter(|_| bar.is_none()).map_or(0.0, row);
                Some((&f.picture, Glass { pill: local(&f.open), bg: local(icon), opt: [top, bottom, bend, from], tint: [ground, f.tone[0], f.tone[1], f.tone[2]], cur: [f.gone, 0.0, 0.0, 0.0], ..Default::default() }))
            })
            .collect()
    }

    fn end(&mut self, gpu: &Gpu, i: usize) {
        let f = self.now.remove(i);
        native_animation(f.hwnd, true);
        if f.stage == Stage::Down {
            // Only the last one can still be a large one.
            if let Some(last) = self.kept.pop()
                && let Ok(small) = if last.4 { gpu.smaller(&last.1) } else { Ok(last.1) }
            {
                self.kept.push((last.0, small, last.2, last.3, false));
            }
            self.kept.push((f.hwnd, f.picture, f.open, f.tone, true));
            if self.kept.len() > KEEP {
                self.kept.remove(0);
            }
        }
        self.speak();
        if self.now.is_empty() {
            let _ = unsafe { ShowWindow(self.sky, SW_HIDE) };
            self.surface = None;
            gpu.trim();
        }
    }

    /// Where the icons are now.
    pub fn set_icons(&mut self, gpu: &Gpu, icons: HashMap<isize, RECT>) {
        self.icons = icons;
        // A window that came back some other way may have changed since.
        let before = self.kept.len();
        self.kept.retain(|k| self.icons.contains_key(&(k.0.0 as isize)) && unsafe { IsIconic(k.0) }.as_bool());
        if self.kept.len() != before {
            gpu.trim();
        }
    }

    pub fn active(&self) -> bool {
        !self.now.is_empty()
    }

    /// Is a window just leaving its place, or back in it? What stands below it changes then.
    pub fn at_window(&self) -> bool {
        self.now.iter().any(|f| f.t < ASK)
    }

    /// Next frame. `ground`: the strip is as it should be. `hold`: windows come back in some order of their own, so the
    /// pictures stay where they are. Returns the windows whose picture is almost back in place: they are to be restored now.
    pub fn step(&mut self, gpu: &Gpu, ground: bool, hold: bool) -> Vec<HWND> {
        let now = Instant::now();
        let by = (now - self.last).as_secs_f32().min(0.05) / TIME;
        self.last = now;
        if !ground {
            self.bare = now;
        }
        let ground = (now - self.bare).as_secs_f32() > SETTLE;
        let mut back = vec![];
        for i in (0..self.now.len()).rev() {
            let f = &mut self.now[i];
            let iconic = unsafe { IsIconic(f.hwnd) }.as_bool();
            let late = |since: Instant, limit| (now - since).as_secs_f32() > limit;
            let mut done = !self.icons.contains_key(&(f.hwnd.0 as isize));
            match f.stage {
                Stage::Waiting(_) if iconic => f.stage = Stage::Down,
                // Snapped or moved instead.
                Stage::Waiting(_) if frame_of(f.hwnd) != Some(f.open) => done = true,
                Stage::Waiting(_) if pressed() => f.stage = Stage::Waiting(now),
                Stage::Waiting(since) => done |= late(since, GIVE_UP),
                Stage::Down => {
                    f.t = (f.t + by).min(1.0);
                    done |= f.t == 1.0 || !iconic; // or something else brought the window back
                }
                Stage::Up => {
                    f.t = (f.t - by).max(0.0);
                    if f.t <= ASK && f.asked.is_none() {
                        f.asked = Some(now);
                        back.push(f.hwnd);
                    } else if f.asked.is_some() && !iconic && !hold && f.back.is_none() {
                        f.back = Some(now);
                    }
                    if f.back.is_some_and(|b| late(b, PAINT)) {
                        f.gone = (f.gone + by * TIME / FADE).min(1.0);
                    }
                    done |= f.gone == 1.0 && (ground || f.ground.is_none()) || f.back.or(f.asked).is_some_and(|since| late(since, if hold { HOLD } else { GIVE_UP }));
                }
            }
            if done {
                self.end(gpu, i);
            }
        }
        if self.active() {
            let _ = self.draw(gpu); // a lost device is noticed by the bar, drawn right after
        }
        back
    }

    /// The bar or its GPU goes away: end everything at once. Returns the windows that were still to be restored.
    pub fn clear(&mut self) -> Vec<HWND> {
        self.kept.clear();
        let _ = unsafe { ShowWindow(self.sky, SW_HIDE) };
        self.surface = None;
        let flying = std::mem::take(&mut self.now);
        self.speak();
        for f in &flying {
            native_animation(f.hwnd, true);
        }
        flying.iter().filter(|f| f.stage == Stage::Up).map(|f| f.hwnd).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_funnel_leads_from_the_window_into_the_icon() {
        assert_eq!(shape(0.0), [0.0; 3]);
        assert_eq!(shape(1.0), [1.0; 3]);
        let all: Vec<_> = (0..=50).map(|t| shape(t as f32 / 50.0)).collect();
        assert!(all.iter().all(|[top, bottom, bend]| top <= bottom && bottom <= bend), "bent before it slides, lower edge ahead");
        assert!(all.windows(2).all(|p| (0..3).all(|i| p[0][i] <= p[1][i])), "never back");
    }

    #[test]
    fn only_the_minimize_button_counts() {
        let r = RECT { left: 100, top: 50, right: 1600, bottom: 900 };
        for s in [1.0, 1.5, 3.0] {
            let at = |button: f32| on_minimize(&r, POINT { x: r.right - (button * 46.0 * s) as i32, y: r.top + (15.0 * s) as i32 }, s);
            assert!(!at(0.5) && !at(1.5) && at(2.5) && !at(3.5));
        }
        assert!(!on_minimize(&r, POINT { x: 1485, y: 400 }, 1.0));
    }
}
