//! The Vietnamese lunar calendar, worked out from the new moons and the sun at UTC+7. Windows only knows the Chinese one
//! (UTC+8), which in some years has Tết on another day. After Hồ Ngọc Đức's algorithm, itself after Meeus,
//! "Astronomical Algorithms".

use std::f64::consts::{PI, TAU};

/// Hours ahead of UTC, as a part of a day.
const ZONE: f64 = 7.0 / 24.0;
/// Days are counted from 1970-01-01 outside, in Julian days in here.
const EPOCH: i32 = 2_440_588;
/// The new moon numbered 0, early in 1900, and the time from one to the next.
const FIRST: f64 = 2_415_021.076998695;
const MONTH: f64 = 29.530588853;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lunar {
    pub day: i32,
    pub month: i32,
    /// The second of two months with the same number.
    pub leap: bool,
    pub year: i32,
}

impl Lunar {
    /// Of a day counted from 1970-01-01.
    pub fn of(day: i32) -> Lunar {
        let day = day + EPOCH;
        let k = ((day as f64 - FIRST) / MONTH).floor() as i32;
        // The real new moon can be most of a day off the even count, to either side.
        let start = (k..=k + 1).rev().map(new_moon).find(|s| *s <= day).unwrap_or_else(|| new_moon(k - 1));
        // The month with the winter solstice is always the 11th: count from the last one.
        let guess = 1970 + (start - EPOCH).div_euclid(365);
        let year = (guess - 1..=guess + 1).rev().find(|y| eleventh(*y) <= start).unwrap_or(guess - 2);
        let (from, to) = (eleventh(year), eleventh(year + 1));
        let mut n = ((start - from) as f64 / MONTH).round() as i32;
        let mut leap = false;
        if to - from > 365 {
            // Thirteen months: the first one in which the sun enters no new sign repeats the number before it.
            let first = ((from as f64 - FIRST) / MONTH).round() as i32;
            let extra = (1..13).find(|i| sign(new_moon(first + i)) == sign(new_moon(first + i + 1))).unwrap_or(13);
            leap = n == extra;
            n -= (n >= extra) as i32;
        }
        Lunar { day: day - start + 1, month: (n + 10) % 12 + 1, leap, year: year + (n >= 2) as i32 }
    }

    /// Such as "Bính Ngọ".
    pub fn year_name(&self) -> String {
        name(self.year + 6, self.year + 8)
    }

    /// A leap month has the name of the one before it.
    pub fn month_name(&self) -> String {
        name(self.year * 12 + self.month + 3, self.month + 1)
    }
}

/// Of a day counted from 1970-01-01: the names of days repeat every 60, whatever the month.
pub fn day_name(day: i32) -> String {
    name(day + EPOCH + 9, day + EPOCH + 1)
}

/// Stem and branch, counted on from Giáp Tý.
fn name(stem: i32, branch: i32) -> String {
    const STEMS: [&str; 10] = ["Giáp", "Ất", "Bính", "Đinh", "Mậu", "Kỷ", "Canh", "Tân", "Nhâm", "Quý"];
    const BRANCHES: [&str; 12] = ["Tý", "Sửu", "Dần", "Mão", "Thìn", "Tỵ", "Ngọ", "Mùi", "Thân", "Dậu", "Tuất", "Hợi"];
    format!("{} {}", STEMS[stem.rem_euclid(10) as usize], BRANCHES[branch.rem_euclid(12) as usize])
}

/// First day of the month that has the winter solstice of `year` in it.
fn eleventh(year: i32) -> i32 {
    let last = EPOCH + super::calendar::days(year, 12, 31);
    let k = ((last as f64 - FIRST) / MONTH).floor() as i32;
    // The one before or after can be it when the moon is new around the solstice or New Year.
    (k - 1..=k + 1).rev().map(new_moon).find(|s| *s <= last && sign(*s) < 9).unwrap_or_else(|| new_moon(k - 1))
}

/// The day of the `k`th new moon in Vietnam.
fn new_moon(k: i32) -> i32 {
    let k = k as f64;
    let t = k / 1236.85;
    let (t2, t3) = (t * t, t * t * t);
    let mean = 2_415_020.75933 + 29.53058868 * k + 0.0001178 * t2 - 0.000000155 * t3 + 0.00033 * (166.56 + 132.87 * t - 0.009173 * t2).to_radians().sin();
    let sun = (359.2242 + 29.10535608 * k - 0.0000333 * t2 - 0.00000347 * t3).to_radians();
    let moon = (306.0253 + 385.81691806 * k + 0.0107306 * t2 + 0.00001236 * t3).to_radians();
    let node = (21.2964 + 390.67050646 * k - 0.0016528 * t2 - 0.00000239 * t3).to_radians();
    let shift = (0.1734 - 0.000393 * t) * sun.sin() + 0.0021 * (2.0 * sun).sin() - 0.4068 * moon.sin() + 0.0161 * (2.0 * moon).sin() - 0.0004 * (3.0 * moon).sin()
        + 0.0104 * (2.0 * node).sin() - 0.0051 * (sun + moon).sin() - 0.0074 * (sun - moon).sin() + 0.0004 * (2.0 * node + sun).sin()
        - 0.0004 * (2.0 * node - sun).sin() - 0.0006 * (2.0 * node + moon).sin() + 0.0010 * (2.0 * node - moon).sin() + 0.0005 * (2.0 * moon + sun).sin();
    // Between the even time of the formula and that of clocks.
    let late = if t < -11.0 { 0.001 + 0.000839 * t + 0.0002261 * t2 - 0.00000845 * t3 - 0.000000081 * t * t3 } else { -0.000278 + 0.000265 * t + 0.000262 * t2 };
    (mean + shift - late + 0.5 + ZONE).floor() as i32
}

/// Which twelfth of its way the sun is in as `day` begins in Vietnam; 0 starts at the spring equinox, 9 at the winter solstice.
fn sign(day: i32) -> i32 {
    let t = (day as f64 - 0.5 - ZONE - 2_451_545.0) / 36525.0;
    let t2 = t * t;
    let around = (357.52910 + 35999.05030 * t - 0.0001559 * t2 - 0.00000048 * t * t2).to_radians();
    let mean = 280.46645 + 36000.76983 * t + 0.0003032 * t2;
    let off = (1.914600 - 0.004817 * t - 0.000014 * t2) * around.sin() + (0.019993 - 0.000101 * t) * (2.0 * around).sin() + 0.000290 * (3.0 * around).sin();
    ((mean + off).to_radians().rem_euclid(TAU) / PI * 6.0) as i32
}

#[cfg(test)]
mod tests {
    use super::super::calendar::days;
    use super::*;

    fn of(y: i32, m: i32, d: i32) -> Lunar {
        Lunar::of(days(y, m, d))
    }

    #[test]
    fn new_years_of_vietnam() {
        let known = [
            (1985, 1, 21), (1990, 1, 27), (1995, 1, 31), (2000, 2, 5), (2001, 1, 24), (2002, 2, 12), (2003, 2, 1), (2004, 1, 22), (2005, 2, 9), (2006, 1, 29),
            (2007, 2, 17), (2008, 2, 7), (2009, 1, 26), (2010, 2, 14), (2011, 2, 3), (2012, 1, 23), (2013, 2, 10), (2014, 1, 31), (2015, 2, 19), (2016, 2, 8),
            (2017, 1, 28), (2018, 2, 16), (2019, 2, 5), (2020, 1, 25), (2021, 2, 12), (2022, 2, 1), (2023, 1, 22), (2024, 2, 10), (2025, 1, 29), (2026, 2, 17),
            (2027, 2, 6), (2028, 1, 26), (2029, 2, 13), (2030, 2, 2),
        ];
        for (y, m, d) in known {
            assert_eq!(of(y, m, d), Lunar { day: 1, month: 1, leap: false, year: y });
            let eve = Lunar::of(days(y, m, d) - 1);
            assert_eq!((eve.month, eve.year), (12, y - 1), "eve of {y}");
        }
    }

    #[test]
    fn leap_months() {
        // Every year with thirteen months, and which one came twice.
        let known = [(2001, 4), (2004, 2), (2006, 7), (2009, 5), (2012, 4), (2014, 9), (2017, 6), (2020, 4), (2023, 2), (2025, 6), (2028, 5)];
        let mut found: Vec<_> = (days(2001, 1, 24)..days(2030, 1, 1)).map(Lunar::of).filter(|l| l.leap).map(|l| (l.year, l.month)).collect();
        found.dedup();
        assert_eq!(found, known);
        assert_eq!(of(1985, 3, 21), Lunar { day: 1, month: 2, leap: true, year: 1985 }, "China had none until 1984 had its tenth twice");
    }

    #[test]
    fn days_follow_each_other() {
        let mut last = of(1900, 1, 1);
        for day in days(1900, 1, 2)..days(2200, 1, 1) {
            let l = Lunar::of(day);
            if l.day != 1 {
                assert_eq!(l, Lunar { day: last.day + 1, ..last }, "day {day}");
            } else {
                assert!(last.day == 29 || last.day == 30, "day {day}: {last:?}");
                let next = (last.month % 12 + 1, false, last.year + (last.month == 12) as i32);
                assert!((l.month, l.leap, l.year) == next || (l.month, l.leap, l.year) == (last.month, true, last.year) && !last.leap, "day {day}: {last:?} then {l:?}");
            }
            last = l;
        }
    }

    #[test]
    fn names() {
        let today = of(2026, 12, 28);
        assert_eq!((today.day, today.month, today.year_name().as_str()), (20, 11, "Bính Ngọ"));
        assert_eq!(of(2024, 9, 17), Lunar { day: 15, month: 8, leap: false, year: 2024 }, "mid-autumn");
        assert_eq!(of(2024, 9, 17).year_name(), "Giáp Thìn");
        // As on xemlicham.com, the second one in a leap month.
        for (y, m, d, day, month) in [(2026, 12, 29, "Đinh Sửu", "Canh Tý"), (2025, 7, 25, "Ất Mùi", "Quý Mùi")] {
            assert_eq!((day_name(days(y, m, d)).as_str(), of(y, m, d).month_name().as_str()), (day, month));
        }
    }
}
