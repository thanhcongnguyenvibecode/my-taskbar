//! All bars: the one on the main screen, which has the tray, the notifications and the control centre, and a smaller one
//! on every other screen where Windows would show its taskbar. Hands each event to the bar it is for, and does what
//! concerns windows wherever they are.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use super::flight::WM_PRESSED;
use super::{Bar, Cross, cursor, raise, raise_behind};
use crate::system::screenshot;
use crate::system::taskbar::{self, WM_SCREENS};
use crate::system::winkey::{self, WM_SWEEP};
use crate::window::Event;

/// Look again which screens there are. Explorer needs a moment for its taskbars after one was plugged in.
const TIMER_SCREENS: usize = 100;

/// Windows brings back many windows one by one, and shows the desktop once more in between. It is done when all are there,
/// one of them has the focus, and that has been so for this long.
const SETTLED: Duration = Duration::from_millis(80);

pub struct Bars {
    /// The one on the main screen first.
    all: Vec<Bar>,
    still: bool,
    /// What "show desktop" minimized, the front one last: the next time brings it back.
    desktop: Vec<HWND>,
    /// All of that is flying back: Windows is to restore it, not this.
    returning: bool,
    asked_back: Vec<HWND>,
    /// When they were last not all back.
    unsettled: Instant,
}

fn down(h: HWND) -> bool {
    unsafe { IsIconic(h) }.as_bool()
}

impl Bars {
    pub fn new(still: bool) -> Result<Bars> {
        Ok(Bars { all: vec![Bar::new(still, None)?], still, desktop: vec![], returning: false, asked_back: vec![], unsettled: Instant::now() })
    }

    pub fn start(&mut self) -> Result<()> {
        taskbar::tell(self.all[0].input);
        self.all[0].start()?;
        self.screens();
        Ok(())
    }

    /// One bar for every taskbar Windows has.
    fn screens(&mut self) {
        let want = taskbar::others();
        for i in (1..self.all.len()).rev() {
            if !want.iter().any(|w| w.1 == self.all[i].mon) {
                self.all.remove(i).dismantle();
            }
        }
        for (_, mon) in &want {
            if !self.all[1..].iter().any(|b| b.mon == *mon) {
                let Ok(mut b) = Bar::new(self.still, Some(*mon)) else { continue };
                match b.start() {
                    Ok(()) => self.all.push(b),
                    // That screen keeps the taskbar of Windows.
                    Err(e) => {
                        eprintln!("another screen: {e}");
                        b.dismantle();
                    }
                }
            }
        }
        taskbar::stand_in(want.into_iter().filter(|w| self.all[1..].iter().any(|b| b.mon == w.1)).map(|w| w.0).collect());
    }

    fn screens_soon(&self) {
        unsafe { SetTimer(Some(self.all[0].input), TIMER_SCREENS, 1500, None) };
    }

    pub fn busy(&self) -> bool {
        self.all.iter().any(Bar::busy)
    }

    pub fn end(&mut self) {
        self.all.iter_mut().for_each(Bar::end);
    }

    /// The bar on the screen `h` is on, or was before it was minimized.
    fn at(&mut self, h: HWND) -> &mut Bar {
        let mon = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) };
        let i = self.all.iter().position(|b| b.mon == mon).unwrap_or(0);
        &mut self.all[i]
    }

    pub fn handle(&mut self, e: Event) {
        let Some(i) = self.all.iter().position(|b| b.owns(e.hwnd)) else { return };
        let main = i == 0 && e.hwnd == self.all[0].input;
        match e.msg {
            WM_SCREENS if main => return self.screens_soon(),
            WM_TIMER if main && e.w.0 == TIMER_SCREENS => {
                let _ = unsafe { KillTimer(Some(e.hwnd), TIMER_SCREENS) };
                return self.screens();
            }
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE if main => self.screens_soon(),
            WM_SWEEP if e.w.0 == VK_ESCAPE.0 as usize => return self.all.iter_mut().for_each(|b| b.put_down(false)),
            WM_SWEEP => return self.sweep(VIRTUAL_KEY(e.w.0 as u16)),
            WM_PRESSED => {
                let h = HWND(e.w.0 as _);
                return self.at(h).fly_down(h);
            }
            WM_HOTKEY if e.w.0 == winkey::HOTKEY as usize => {
                // Start opens on the screen in use.
                let i = self.in_use();
                self.others(i).for_each(Bar::close_panel);
                return self.all[i].toggle_start();
            }
            WM_HOTKEY if [winkey::CLIPS_HOTKEY, winkey::EMOJI_HOTKEY].contains(&(e.w.0 as i32)) => {
                // On the screen with the app that is typed into.
                let mon = unsafe { MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST) };
                let i = self.all.iter().position(|b| b.mon == mon && b.visible).unwrap_or_else(|| self.in_use());
                self.others(i).for_each(Bar::close_panel);
                return self.all[i].toggle_insert(if e.w.0 as i32 == winkey::CLIPS_HOTKEY { super::CLIPS } else { super::EMOJI });
            }
            WM_HOTKEY if winkey::NUMBER_HOTKEYS.contains(&(e.w.0 as i32)) => {
                let i = self.in_use();
                if let Some((n, new)) = winkey::number() {
                    self.all.iter_mut().for_each(Bar::close_panel);
                    self.all[i].open_nth(n, new);
                }
                return self.settle();
            }
            // The bars never take the focus, so a panel elsewhere does not notice.
            WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP if e.hwnd == self.all[i].input => self.others(i).for_each(Bar::close_panel),
            _ => {}
        }
        self.all[i].handle(e);
        if e.msg == WM_TIMER && !screenshot::seen() && std::mem::take(&mut self.all[0].shot_over) {
            self.all.iter().for_each(Bar::look_again);
        }
        self.settle();
    }

    /// The bar on the screen with the mouse.
    fn in_use(&self) -> usize {
        let mon = unsafe { MonitorFromPoint(cursor(), MONITOR_DEFAULTTONEAREST) };
        self.all.iter().position(|b| b.mon == mon && b.visible).unwrap_or(0)
    }

    fn others(&mut self, i: usize) -> impl Iterator<Item = &mut Bar> {
        self.all.iter_mut().enumerate().filter(move |b| b.0 != i).map(|b| b.1)
    }

    /// Do what the bars want done that may concern another one.
    fn settle(&mut self) {
        for i in 0..self.all.len() {
            for want in std::mem::take(&mut self.all[i].out) {
                match want {
                    Cross::Minimize(h) => {
                        self.at(h).fly_down(h);
                        let _ = unsafe { ShowWindowAsync(h, SW_MINIMIZE) };
                    }
                    Cross::Bring(h) => self.at(h).bring(h),
                    Cross::Back(h, sky) => {
                        if !self.returning {
                            raise_behind(h, sky);
                        } else if !self.desktop.is_empty() {
                            self.asked_back = std::mem::take(&mut self.desktop);
                            winkey::pass_on(VK_D);
                        }
                    }
                    Cross::Desktop => self.sweep(VK_D),
                    Cross::Told(id) => self.all.iter_mut().for_each(|b| b.told(&id)),
                    Cross::Seen(id) => self.all.iter_mut().for_each(|b| b.seen_by_user(&id)),
                    Cross::Pins => self.others(i).for_each(Bar::reload_pins),
                    Cross::Layout => self.others(i).for_each(Bar::layout),
                }
            }
        }
    }

    /// Windows+`key` is about to minimize windows, or to bring them back: have them fly, then let it through.
    fn sweep(&mut self, key: VIRTUAL_KEY) {
        let windows: Vec<HWND> = self.all[0].windows();
        let front = unsafe { GetForegroundWindow() };
        match key {
            VK_DOWN => {
                if windows.contains(&front) {
                    self.at(front).drop_down(front);
                }
            }
            // Something was opened since: then Windows minimizes again.
            VK_D if !self.desktop.is_empty() && windows.iter().all(|h| down(*h)) => {
                self.desktop.retain(|h| windows.contains(h));
                let all = self.parts(&self.desktop);
                self.returning = false;
                for (b, windows) in self.all.iter_mut().zip(all) {
                    self.returning |= b.fly_up_all(&windows);
                }
                if self.returning {
                    return; // the key goes on once they are nearly there
                }
                self.desktop.clear();
            }
            _ => {
                let all = self.parts(&windows);
                let gone: Vec<HWND> = self.all.iter_mut().zip(all).flat_map(|(b, windows)| b.fly_down_all(&windows)).collect();
                if key == VK_D {
                    self.desktop = gone;
                }
            }
        }
        winkey::pass_on(key);
    }

    /// `windows` by the bar they belong to.
    fn parts(&self, windows: &[HWND]) -> Vec<Vec<HWND>> {
        let mut out = vec![vec![]; self.all.len()];
        for h in windows {
            let mon = unsafe { MonitorFromWindow(*h, MONITOR_DEFAULTTONEAREST) };
            out[self.all.iter().position(|b| b.mon == mon).unwrap_or(0)].push(*h);
        }
        out
    }

    pub fn frame(&mut self) {
        if self.returning {
            let front = unsafe { GetForegroundWindow() };
            if self.asked_back.is_empty() || !self.asked_back.contains(&front) || self.asked_back.iter().any(|h| down(*h)) {
                self.unsettled = Instant::now();
            }
        }
        let hold = self.returning && self.unsettled.elapsed() < SETTLED;
        self.all.iter_mut().for_each(|b| b.hold = hold);
        self.all.iter_mut().filter(|b| b.busy()).for_each(Bar::frame);
        self.settle();
        if self.returning && !self.all.iter().any(Bar::flying) {
            self.returning = false;
            // Windows saw it differently: never leave them down after they were seen to come up.
            let left = std::mem::take(&mut self.desktop).into_iter().chain(std::mem::take(&mut self.asked_back));
            left.filter(|h| down(*h)).for_each(raise);
        }
    }
}
