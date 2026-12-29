//! A month at a time, with the lunar date below each day, and above it more about one of them: today, until another is
//! clicked. Click the title to come back to today, scroll to change month.

use std::time::Instant;

use windows::Win32::System::SystemInformation::GetLocalTime;

use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_DOWN, VK_LEFT, VK_LWIN, VK_N, VK_RIGHT, VK_TAB, VK_UP};

use super::lunar::{Lunar, day_name};
use super::{Outcome, View};
use crate::bar::action::Action;
use crate::render::ui::{Align, BLUE, Font, ORANGE, Ui, rect};

const W: f32 = 350.0;
const PAD: f32 = 16.0;
const CELL: f32 = (W - 2.0 * PAD) / 7.0;
const ROW: f32 = 44.0;
/// The month and its arrows.
const HEAD: f32 = 86.0;
const TOP: f32 = HEAD + 60.0;
/// A new month slides in over this many seconds, from this far.
const TURN: f32 = 0.18;
const SLIDE: f32 = 46.0;

const PREVIOUS: u32 = 1;
const NEXT: u32 = 2;
const TODAY: u32 = 3;
const NOTIFICATIONS: u32 = 4;
const SETTINGS: u32 = 5;
const DETAILS: u32 = 6;
/// The first of the 42 days in sight.
const DAY: u32 = 100;

pub struct Calendar {
    year: i32,
    /// 1..=12
    month: i32,
    /// The day the top is about, counted like `days`. Stays when the month changes.
    chosen: i32,
    /// When the month last changed, and towards which side.
    turned: Option<(Instant, f32)>,
    /// Of the 42 days in sight.
    lunar: Vec<Lunar>,
}

fn today() -> (i32, i32, i32) {
    let t = unsafe { GetLocalTime() };
    (t.wYear as i32, t.wMonth as i32, t.wDay as i32)
}

/// Days since 1970-01-01 in the Gregorian calendar.
pub fn days(y: i32, m: i32, d: i32) -> i32 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// The other way round: year, month and day.
fn date(day: i32) -> (i32, i32, i32) {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let m = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * m + 2) / 5 + 1, if m < 10 { m + 3 } else { m - 9 });
    (era * 400 + yoe + (m <= 2) as i32, m, d)
}

fn distance(days: i32) -> String {
    match days {
        0 => "Hôm nay".into(),
        1 => "Ngày mai".into(),
        -1 => "Hôm qua".into(),
        n if n > 0 => format!("Còn {n} ngày"),
        n => format!("{} ngày trước", -n),
    }
}

/// The page about a day on the site the user reads.
fn details(day: i32) -> String {
    let (y, m, d) = date(day);
    format!("https://www.xemlicham.com/am-lich/nam/{y}/thang/{m}/ngay/{d}")
}

/// 0 = Monday.
fn weekday(day: i32) -> i32 {
    (day + 3).rem_euclid(7)
}

/// The first of the days in sight: the Monday on or before the first of the month.
fn first_shown(year: i32, month: i32) -> i32 {
    let first = days(year, month, 1);
    first - weekday(first)
}

fn lunar_page(year: i32, month: i32) -> Vec<Lunar> {
    let from = first_shown(year, month);
    (from..from + 42).map(Lunar::of).collect()
}

/// The day, and on the first of a month which one begins: "1/12", or "1/6N" for the second sixth month ("nhuận").
fn lunar_label(l: &Lunar) -> String {
    match l.day {
        1 => format!("1/{}{}", l.month, if l.leap { "N" } else { "" }),
        d => d.to_string(),
    }
}

fn shift(year: i32, month: i32, by: i32) -> (i32, i32) {
    let n = year * 12 + month - 1 + by;
    (n.div_euclid(12), n.rem_euclid(12) + 1)
}

impl Calendar {
    pub fn new() -> Calendar {
        let (year, month, day) = today();
        Calendar { year, month, chosen: days(year, month, day), turned: None, lunar: lunar_page(year, month) }
    }

    fn go(&mut self, by: i32) {
        (self.year, self.month) = shift(self.year, self.month, by);
        self.turned = Some((Instant::now(), by.signum() as f32));
        self.lunar = lunar_page(self.year, self.month);
    }

    /// Make the top about `day`, and turn to its month.
    fn choose(&mut self, day: i32) {
        self.chosen = day;
        let (y, m, _) = date(day);
        let by = (y * 12 + m) - (self.year * 12 + self.month);
        if by != 0 {
            self.go(by);
        }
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
        let (y, m, d) = date(self.chosen);
        let l = Lunar::of(self.chosen);
        let (x, w) = (PAD + 4.0, W - 2.0 * PAD - 8.0);
        ui.ink(0.95);
        ui.text(&format!("{}, {d:02}/{m:02}/{y}", NAMES[weekday(self.chosen) as usize]), Font::Title, Align::Left, rect(x, 12.0, w, 24.0));
        ui.ink(0.65);
        ui.text(&distance(self.chosen - now), Font::Body, Align::Right, rect(x, 13.0, w, 24.0));
        ui.text(&format!("{}/{}{} âm lịch", l.day, l.month, if l.leap { " nhuận" } else { "" }), Font::Body, Align::Left, rect(x, 38.0, w, 18.0));
        ui.text(&format!("Ngày {}, tháng {}, năm {}", day_name(self.chosen), l.month_name(), l.year_name()), Font::Body, Align::Left, rect(x, 57.0, w + 8.0, 18.0));
        let r = rect(W - PAD - 26.0, 35.0, 26.0, 24.0);
        ui.button(r, DETAILS, 7.0);
        ui.text("\u{E8A7}", Font::SmallGlyph, Align::Center, r);

        ui.button(rect(PAD, HEAD, 170.0, 28.0), TODAY, 8.0);
        ui.text(&format!("Tháng {}, {}", self.month, self.year), Font::Bold, Align::Left, rect(PAD + 6.0, HEAD, 160.0, 28.0));
        for (id, glyph, x) in [(PREVIOUS, "\u{E76B}", W - PAD - 64.0), (NEXT, "\u{E76C}", W - PAD - 30.0)] {
            ui.button(rect(x, HEAD, 30.0, 28.0), id, 8.0);
            ui.text(glyph, Font::SmallGlyph, Align::Center, rect(x, HEAD, 30.0, 28.0));
        }

        ui.ink(0.5);
        for (i, name) in ["T2", "T3", "T4", "T5", "T6", "T7", "CN"].iter().enumerate() {
            ui.text(name, Font::Small, Align::Center, rect(PAD + i as f32 * CELL, HEAD + 36.0, CELL, 20.0));
        }
        let first = days(self.year, self.month, 1);
        let next = shift(self.year, self.month, 1);
        let length = days(next.0, next.1, 1) - first;
        let before = shift(self.year, self.month, -1);
        let previous_length = first - days(before.0, before.1, 1);
        let lead = weekday(first);
        let (dx, a) = (self.turned.map_or(0.0, |t| t.1) * SLIDE * self.left(), 1.0 - self.left());
        ui.clip(rect(PAD, TOP, W - 2.0 * PAD, 6.0 * ROW), |ui| {
            for (i, l) in (0..).zip(&self.lunar) {
                let n = i - lead; // 0 = the first of this month
                let (label, own) = match n {
                    n if n < 0 => (previous_length + n + 1, false),
                    n if n >= length => (n - length + 1, false),
                    n => (n + 1, true),
                };
                let r = rect(PAD + dx + (i % 7) as f32 * CELL, TOP + (i / 7) as f32 * ROW, CELL, ROW);
                let is_today = own && first + n == now;
                let circle = rect(r.left + CELL / 2.0 - 21.0, r.top + 1.0, 42.0, 42.0);
                if is_today {
                    ui.color(BLUE, a);
                    ui.fill(circle, 21.0);
                } else if first + n == self.chosen {
                    ui.color(BLUE, a);
                    ui.outline(circle, 21.0, 1.5);
                }
                if first + n == self.chosen {
                    // Marked well enough: no light under the mouse or the keys on top of that.
                    ui.hits.push((circle, DAY + i as u32));
                } else {
                    ui.button(circle, DAY + i as u32, 21.0);
                }
                if is_today {
                    ui.color([1.0; 3], a);
                } else {
                    // Dim means another month, and nothing else: dimmed weekends looked switched off.
                    ui.ink(a * if own { 0.95 } else { 0.25 });
                }
                ui.text(&label.to_string(), if is_today { Font::Bold } else { Font::Body }, Align::Center, rect(r.left, r.top + 5.0, CELL, 18.0));
                // The first and the full moon stand out: those are the days people look for.
                match (own, matches!(l.day, 1 | 15)) {
                    _ if is_today => ui.color([1.0; 3], 0.85 * a),
                    (true, true) => ui.color(if ui.light { [0.78, 0.33, 0.0] } else { ORANGE }, a),
                    (true, false) => ui.ink(0.55 * a),
                    (false, _) => ui.ink(0.22 * a),
                }
                ui.text(&lunar_label(l), Font::Small, Align::Center, rect(r.left, r.top + 22.0, CELL, 15.0));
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
            DETAILS => return Outcome::Do(Action::Open(details(self.chosen))),
            DAY.. => self.choose(first_shown(self.year, self.month) + (id - DAY) as i32),
            _ => {
                let (y, m, d) = today();
                self.choose(days(y, m, d));
            }
        }
        Outcome::Keep
    }

    /// The arrows pick another day at once, wherever the mouse is; Tab walks the buttons around the days.
    fn step(&mut self, from: Option<u32>, k: VIRTUAL_KEY) -> Option<u32> {
        let by = match k {
            VK_LEFT => -1,
            VK_RIGHT => 1,
            VK_UP => -7,
            VK_DOWN => 7,
            VK_TAB if matches!(from, Some(NEXT | DAY..)) => return Some(NOTIFICATIONS),
            _ => return None,
        };
        let (y, m, _) = date(self.chosen);
        // From a month without the chosen day they start at its first.
        self.choose(if (y, m) == (self.year, self.month) { self.chosen + by } else { days(self.year, self.month, 1) });
        Some(DAY + (self.chosen - first_shown(self.year, self.month)) as u32)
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
    fn dates_and_back() {
        for n in days(1899, 12, 1)..days(2201, 2, 1) {
            let (y, m, d) = date(n);
            assert!(days(y, m, d) == n && (1..=12).contains(&m) && (1..=31).contains(&d), "{n}: {y}-{m}-{d}");
        }
        assert_eq!(date(days(2024, 2, 29)), (2024, 2, 29));
        assert_eq!(details(days(2025, 7, 25)), "https://www.xemlicham.com/am-lich/nam/2025/thang/7/ngay/25");
    }

    #[test]
    fn choosing_a_day_turns_to_its_month() {
        let mut c = Calendar { year: 2026, month: 12, chosen: 0, turned: None, lunar: lunar_page(2026, 12) };
        c.click(DAY + 41); // the grid starts on Monday 30 November
        assert_eq!((date(c.chosen), c.year, c.month), ((2027, 1, 10), 2027, 1));
        c.wheel(true);
        assert_eq!((date(c.chosen), c.month), ((2027, 1, 10), 12), "the month alone changes nothing above");
        assert_eq!((c.step(None, VK_DOWN), date(c.chosen)), (Some(DAY + 1), (2026, 12, 1)), "back in sight first");
        assert_eq!((c.step(Some(NEXT), VK_RIGHT), date(c.chosen)), (Some(DAY + 2), (2026, 12, 2)));
        assert_eq!((c.step(None, VK_UP), date(c.chosen), c.month), (Some(DAY + 30), (2026, 11, 25), 11), "into the month before");
        assert_eq!((c.step(Some(DAY + 30), VK_TAB), date(c.chosen)), (Some(NOTIFICATIONS), (2026, 11, 25)));
    }

    #[test]
    fn lunar_days_match_the_page() {
        let page = lunar_page(2025, 7); // from Monday 30 June
        assert_eq!(page.len(), 42);
        assert_eq!(lunar_label(&page[0]), "6");
        assert_eq!(lunar_label(&page[25]), "1/6N", "25 July 2025");
        assert_eq!(lunar_label(&lunar_page(2027, 2)[5]), "1/1", "Tết, 6 February 2027");
    }

    #[test]
    fn months_roll_over_the_year() {
        assert_eq!(shift(2026, 12, 1), (2027, 1));
        assert_eq!(shift(2026, 1, -1), (2025, 12));
        assert_eq!(shift(2026, 5, 0), (2026, 5));
    }
}
