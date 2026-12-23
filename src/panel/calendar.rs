//! A month at a time. Click the title to come back to today, scroll to change month.

use std::time::Instant;

use windows::Win32::System::SystemInformation::GetLocalTime;

use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LWIN, VK_N};

use super::{Outcome, View};
use crate::bar::action::Action;
use crate::render::ui::{Align, BLUE, Font, Ui, rect};

const W: f32 = 316.0;
const PAD: f32 = 16.0;
const CELL: f32 = (W - 2.0 * PAD) / 7.0;
const ROW: f32 = 36.0;
const TOP: f32 = 126.0;
/// A new month slides in over this many seconds, from this far.
const TURN: f32 = 0.18;
const SLIDE: f32 = 46.0;

const PREVIOUS: u32 = 1;
const NEXT: u32 = 2;
const TODAY: u32 = 3;
const NOTIFICATIONS: u32 = 4;
const SETTINGS: u32 = 5;

pub struct Calendar {
    year: i32,
    /// 1..=12
    month: i32,
    /// When the month last changed, and towards which side.
    turned: Option<(Instant, f32)>,
}

fn today() -> (i32, i32, i32) {
    let t = unsafe { GetLocalTime() };
    (t.wYear as i32, t.wMonth as i32, t.wDay as i32)
}

/// Days since 1970-01-01 in the Gregorian calendar.
fn days(y: i32, m: i32, d: i32) -> i32 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// 0 = Monday.
fn weekday(day: i32) -> i32 {
    (day + 3).rem_euclid(7)
}

fn shift(year: i32, month: i32, by: i32) -> (i32, i32) {
    let n = year * 12 + month - 1 + by;
    (n.div_euclid(12), n.rem_euclid(12) + 1)
}

impl Calendar {
    pub fn new() -> Calendar {
        let (year, month, _) = today();
        Calendar { year, month, turned: None }
    }

    fn go(&mut self, by: i32) {
        (self.year, self.month) = shift(self.year, self.month, by);
        self.turned = Some((Instant::now(), by.signum() as f32));
    }

    /// How far the slide is from done, 1..0, slowing down towards the end.
    fn left(&self) -> f32 {
        self.turned.map_or(0.0, |t| (1.0 - t.0.elapsed().as_secs_f32() / TURN).max(0.0).powi(3))
    }
}

impl View for Calendar {
    fn size(&self) -> (f32, f32) {
        (W, TOP + 6.0 * ROW + 56.0)
    }

    fn paint(&self, ui: &mut Ui) {
        let (y, m, d) = today();
        let now = days(y, m, d);
        const NAMES: [&str; 7] = ["Thứ Hai", "Thứ Ba", "Thứ Tư", "Thứ Năm", "Thứ Sáu", "Thứ Bảy", "Chủ Nhật"];
        ui.ink(0.95);
        ui.text(NAMES[weekday(now) as usize], Font::Title, Align::Left, rect(PAD + 4.0, 14.0, W, 24.0));
        ui.ink(0.65);
        ui.text(&format!("{d} tháng {m}, {y}"), Font::Body, Align::Left, rect(PAD + 4.0, 37.0, W, 18.0));

        ui.button(rect(PAD, 66.0, 170.0, 28.0), TODAY, 8.0);
        ui.text(&format!("Tháng {}, {}", self.month, self.year), Font::Bold, Align::Left, rect(PAD + 6.0, 66.0, 160.0, 28.0));
        for (id, glyph, x) in [(PREVIOUS, "\u{E76B}", W - PAD - 64.0), (NEXT, "\u{E76C}", W - PAD - 30.0)] {
            ui.button(rect(x, 66.0, 30.0, 28.0), id, 8.0);
            ui.text(glyph, Font::SmallGlyph, Align::Center, rect(x, 66.0, 30.0, 28.0));
        }

        ui.ink(0.5);
        for (i, name) in ["T2", "T3", "T4", "T5", "T6", "T7", "CN"].iter().enumerate() {
            ui.text(name, Font::Small, Align::Center, rect(PAD + i as f32 * CELL, 102.0, CELL, 20.0));
        }
        let first = days(self.year, self.month, 1);
        let next = shift(self.year, self.month, 1);
        let length = days(next.0, next.1, 1) - first;
        let before = shift(self.year, self.month, -1);
        let previous_length = first - days(before.0, before.1, 1);
        let lead = weekday(first);
        let (dx, a) = (self.turned.map_or(0.0, |t| t.1) * SLIDE * self.left(), 1.0 - self.left());
        ui.clip(rect(PAD, TOP, W - 2.0 * PAD, 6.0 * ROW), |ui| {
            for i in 0..42 {
                let n = i - lead; // 0 = the first of this month
                let (label, own) = match n {
                    n if n < 0 => (previous_length + n + 1, false),
                    n if n >= length => (n - length + 1, false),
                    n => (n + 1, true),
                };
                let r = rect(PAD + dx + (i % 7) as f32 * CELL, TOP + (i / 7) as f32 * ROW, CELL, ROW);
                let is_today = own && first + n == now;
                if is_today {
                    ui.color(BLUE, a);
                    ui.fill(rect(r.left + CELL / 2.0 - 15.0, r.top + ROW / 2.0 - 15.0, 30.0, 30.0), 15.0);
                    ui.color([1.0; 3], a);
                } else {
                    ui.ink(a * match (own, i % 7 >= 5) {
                        (false, _) => 0.25,
                        (true, true) => 0.6,
                        (true, false) => 0.95,
                    });
                }
                ui.text(&label.to_string(), if is_today { Font::Bold } else { Font::Body }, Align::Center, r);
            }
        });

        let y = TOP + 6.0 * ROW + 8.0;
        ui.ink(0.12);
        ui.fill(rect(PAD, y, W - 2.0 * PAD, 1.0), 0.0);
        let half = (W - 2.0 * PAD - 6.0) / 2.0;
        for (id, label, x) in [(NOTIFICATIONS, "Thông báo", PAD), (SETTINGS, "Cài đặt ngày giờ", PAD + half + 6.0)] {
            ui.button(rect(x, y + 8.0, half, 30.0), id, 8.0);
            ui.text(label, Font::Body, Align::Center, rect(x, y + 8.0, half, 30.0));
        }
    }

    fn click(&mut self, id: u32) -> Outcome {
        match id {
            PREVIOUS => self.go(-1),
            NEXT => self.go(1),
            NOTIFICATIONS => return Outcome::Do(Action::Press(&[VK_LWIN, VK_N])),
            SETTINGS => return Outcome::Do(Action::Open("ms-settings:dateandtime".into())),
            _ => {
                let now = Calendar::new();
                let by = (now.year * 12 + now.month) - (self.year * 12 + self.month);
                if by != 0 {
                    self.go(by);
                }
            }
        }
        Outcome::Keep
    }

    fn moving(&self) -> bool {
        self.turned.is_some_and(|t| t.0.elapsed().as_secs_f32() < TURN)
    }

    fn wheel(&mut self, up: bool) {
        self.go(if up { -1 } else { 1 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(days(1970, 1, 1), 0);
        assert_eq!(days(2000, 3, 1) - days(2000, 2, 1), 29);
        assert_eq!(days(2100, 3, 1) - days(2100, 2, 1), 28);
        assert_eq!(weekday(days(2026, 12, 22)), 1, "a Tuesday");
        assert_eq!(weekday(days(2024, 2, 29)), 3, "a Thursday");
    }

    #[test]
    fn months_roll_over_the_year() {
        assert_eq!(shift(2026, 12, 1), (2027, 1));
        assert_eq!(shift(2026, 1, -1), (2025, 12));
        assert_eq!(shift(2026, 5, 0), (2026, 5));
    }
}
