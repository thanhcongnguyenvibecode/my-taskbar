//! Emoji, symbols and faces made of letters, found by their Vietnamese or English names: Windows+. (or ;).

use std::cell::OnceCell;
use std::cmp::Reverse;
use std::path::PathBuf;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::core::Interface;

use super::{EDGE, Field, Outcome, SEARCH, View, neighbour};
use crate::bar::action::Action;
use crate::render::{gpu, signs};
use crate::render::ui::{Align, BLUE, Font, Ui, rect};
use crate::system::insert::What;
use crate::system::choices::Choices;

/// `#` begins a group, with what stands for it and its name; `#=` one of symbols, `#+` one of wide pieces, which have `|` before the name. Then one line
/// for each: itself, its name, other words for it, and after `|` the same in English.
const LIST: &str = include_str!("emoji.txt");

const PAD: f32 = 16.0;
const COLUMNS: usize = 9;
const CELL: f32 = 38.0;
const INNER: f32 = COLUMNS as f32 * CELL;
const W: f32 = INNER + 2.0 * PAD;
const H: f32 = 480.0;
const TOP: f32 = 64.0;
const END: f32 = H - 100.0;
const HEAD: f32 = 28.0;
/// Size of an emoji, with a little room around it.
const TILE: f32 = 30.0;
/// The latest ones, in two rows.
const LATEST: usize = 2 * COLUMNS;

/// Ids below are pieces.
const GROUP: u32 = 5000;
const CLIPS: u32 = 5100;
const WINDOWS: u32 = 5101;
const PICKED: u32 = 5102;

#[derive(Clone, Copy, PartialEq)]
enum Form {
    Emoji,
    Symbol,
    Wide,
}

#[derive(Clone, Copy)]
struct Sign {
    text: &'static str,
    /// The name first.
    words: &'static str,
    form: Form,
    /// Place among the pictures, for emoji.
    at: usize,
}

struct Group {
    sign: &'static str,
    name: &'static str,
    signs: Vec<Sign>,
}

fn groups() -> Vec<Group> {
    let mut all: Vec<Group> = vec![];
    let (mut form, mut at) = (Form::Emoji, 0);
    for l in LIST.lines() {
        if let Some(h) = l.strip_prefix('#') {
            let (f, h) = match h.as_bytes()[0] {
                b'=' => (Form::Symbol, &h[1..]),
                b'+' => (Form::Wide, &h[1..]),
                _ => (Form::Emoji, h),
            };
            form = f;
            let (sign, name) = h.split_once(' ').unwrap_or((h, ""));
            all.push(Group { sign, name, signs: vec![] });
        } else if let Some(g) = all.last_mut() {
            // Faces have spaces in them.
            if let Some((text, words)) = l.split_once(if form == Form::Wide { '|' } else { ' ' }) {
                g.signs.push(Sign { text, words, form, at });
                at += (form == Form::Emoji) as usize;
            }
        }
    }
    all
}

fn emoji(groups: &[Group]) -> Vec<&'static str> {
    groups.iter().flat_map(|g| &g.signs).filter(|s| s.form == Form::Emoji).map(|s| s.text).collect()
}

/// The helper: the pictures of all emoji go out.
pub fn serve(px: u32) {
    let _ = signs::make(&emoji(&groups()), px);
}

/// Have the pictures made before they are needed.
pub fn prepare(bar: HWND, s: f32) {
    signs::prepare(bar, &emoji(&groups()), (TILE * s).round() as u32);
}

/// What a sign answers to, without marks and capitals.
struct Words {
    /// Each a name or other word, the most fitting first in its language.
    all: Vec<(usize, String)>,
    /// With their marks.
    exact: String,
}

impl Words {
    fn of(words: &str) -> Words {
        let all = words.split('|').flat_map(|half| half.split(", ").enumerate()).map(|(i, w)| (i, fold(w))).collect();
        Words { all, exact: words.to_lowercase() }
    }

    /// How badly `query` fits, folded and in words. `typos`: a letter may be wrong.
    fn miss(&self, query: &[&str], typos: bool) -> Option<u32> {
        let whole = query.join(" ");
        let mut miss = 0;
        for q in query {
            miss += self.all.iter().flat_map(|(i, name)| name.split(' ').map(move |w| (*i as u32, w))).filter_map(|(i, w)| {
                let letters = q.chars().count();
                let far = match () {
                    _ if w == *q => 0,
                    _ if w.starts_with(q) => 10,
                    _ if letters > 2 && w.contains(q) => 40,
                    _ if typos && letters > 3 && close(q, w) => 60,
                    _ => return None,
                };
                Some(far + i.min(6))
            }).min()?;
        }
        // All of a name says more than a word in it.
        let begins = |w: &String| w.strip_prefix(&whole).is_some_and(|rest| rest.is_empty() || rest.starts_with(' '));
        let bonus = self.all.iter().map(|(_, w)| if *w == whole { 20 } else if begins(w) { 5 } else { 0 }).max().unwrap_or(0);
        Some(miss + 20 - bonus)
    }
}

/// Small letters without marks.
fn fold(t: &str) -> String {
    use windows::Win32::Globalization::{NormalizationD, NormalizeString};
    let wide: Vec<u16> = t.to_lowercase().replace('đ', "d").encode_utf16().collect();
    let mut out = vec![0; wide.len() * 4 + 16];
    let n = unsafe { NormalizeString(NormalizationD, &wide, Some(&mut out)) }.max(0) as usize;
    String::from_utf16_lossy(&out[..n]).chars().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).collect()
}

/// Is `typed` the beginning of `word` but for one letter: wrong, missing, too many, or two the wrong way round?
fn close(typed: &str, word: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (typed.chars().collect(), word.chars().collect());
    if a[0] != b.first().copied().unwrap_or_default() || b.len() + 1 < a.len() {
        return false;
    }
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let rest = |i: usize, j: usize| a.len() >= i && b.len() >= j && b[j..].starts_with(&a[i..]);
    same == a.len() || rest(same + 1, same + 1) || rest(same, same + 1) || rest(same + 1, same) || (same + 1 < a.len().min(b.len()) && a[same] == b[same + 1] && a[same + 1] == b[same] && rest(same + 2, same + 2))
}

/// Words for the same: who types one is also shown what answers to the others, further down.
const LIKE: [&[&str]; 26] = [
    &["vui", "hanh phuc", "cuoi", "happy", "smile", "laugh", "haha", "joy", "glad", "hehe", "hihi"],
    &["buon", "khoc", "sad", "cry", "unhappy", "huhu", "hic"],
    &["yeu", "tim", "thuong", "love", "heart", "crush", "nguoi yeu", "ny"],
    &["gian", "tuc", "buc", "angry", "mad", "cay cu"],
    &["so", "scared", "fear", "horror", "hoang"],
    &["ngac nhien", "bat ngo", "soc", "wow", "surprised", "shock", "omg", "oa"],
    &["met", "buon ngu", "tired", "sleep", "ngu", "exhausted"],
    &["chuc mung", "an mung", "tiec", "congrats", "congratulations", "celebrate", "party", "sinh nhat", "birthday", "hoan ho"],
    &["tet", "nam moi", "new year", "xuan", "lunar new year"],
    &["giang sinh", "noel", "christmas", "xmas"],
    &["cam on", "thanks", "thank you", "biet on", "tks", "thank"],
    &["xin loi", "sorry", "apologize"],
    &["dong y", "ok", "duoc", "yes", "agree", "good", "tot", "chuan", "dung", "xong", "done"],
    &["khong", "sai", "no", "wrong", "tu choi", "huy", "cancel"],
    &["tien", "money", "giau", "rich", "cash", "gia", "price", "luong", "salary"],
    &["nha", "house", "home", "can ho", "chung cu", "bat dong san", "real estate", "apartment", "bds"],
    &["vi tri", "dia diem", "location", "map", "dia chi", "address", "ban do"],
    &["xay dung", "construction", "thi cong", "cong truong", "build"],
    &["an", "do an", "eat", "food", "doi", "hungry", "com", "ngon"],
    &["uong", "drink", "nhau", "bia", "ruou", "cheers", "do uong"],
    &["du lich", "travel", "vacation", "nghi mat", "holiday", "di choi"],
    &["lam viec", "work", "cong viec", "office", "van phong"],
    &["tang", "tang truong", "up", "growth", "increase", "phat trien"],
    &["nhanh", "fast", "quick", "speed", "toc do"],
    &["chu y", "canh bao", "quan trong", "warning", "important", "attention", "luu y"],
    &["y tuong", "idea", "meo", "tip", "sang tao", "creative"],
];

fn latest_file() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"my-taskbar\emoji.txt")
}

struct Piece {
    /// Before scrolling.
    r: D2D_RECT_F,
    sign: Sign,
}

pub struct Emoji {
    groups: Vec<Group>,
    /// The latest first.
    latest: Vec<Sign>,
    query: Field,
    /// What was taken for which `query` before.
    choices: Choices,
    /// The words of each sign, by its place in the list.
    words: Vec<Words>,
    pieces: Vec<Piece>,
    /// Titles, and where they are.
    heads: Vec<(f32, &'static str)>,
    /// Where each group begins.
    begins: Vec<f32>,
    height: f32,
    top: f32,
    /// Put together with Shift, to go in all at once.
    picked: Vec<Sign>,
    /// Pixels per dip, and size of the pictures.
    s: f32,
    px: u32,
    sheet: OnceCell<ID2D1Bitmap>,
    /// There are no pictures: the font has to do, without colours.
    plain: bool,
}

impl Emoji {
    pub fn new(bar: HWND, s: f32) -> Emoji {
        let (groups, px) = (groups(), (TILE * s).round() as u32);
        signs::prepare(bar, &emoji(&groups), px);
        let words = groups.iter().flat_map(|g| &g.signs).map(|s| Words::of(s.words)).collect();
        // Tests leave those of the user alone.
        let kept = if cfg!(test) { String::new() } else { std::fs::read_to_string(latest_file()).unwrap_or_default() };
        let latest = kept.lines().filter_map(|l| groups.iter().flat_map(|g| &g.signs).find(|s| s.text == l).copied()).take(LATEST).collect();
        let mut e = Emoji { groups, latest, query: Field::default(), choices: Choices::load(), words, pieces: vec![], heads: vec![], begins: vec![], height: 0.0, top: 0.0, picked: vec![], s, px, sheet: OnceCell::new(), plain: false };
        e.arrange();
        e
    }

    fn arrange(&mut self) {
        (self.pieces, self.heads, self.begins, self.height) = (vec![], vec![], vec![], 0.0);
        let q = self.query.text.trim().to_string();
        if q.is_empty() {
            if !self.latest.is_empty() {
                self.head("Vừa dùng");
                self.add(self.latest.clone());
            }
            for i in 0..self.groups.len() {
                self.begins.push(self.height);
                self.head(self.groups[i].name);
                self.add(self.groups[i].signs.clone());
            }
        } else {
            let found = self.find(&q);
            self.add(found);
        }
        self.top = self.top.min(self.last_top());
    }

    fn head(&mut self, name: &'static str) {
        self.heads.push((self.height, name));
        self.height += HEAD;
    }

    fn add(&mut self, signs: Vec<Sign>) {
        let mut column = 0;
        for sign in signs {
            let across = if sign.form == Form::Wide { 3 } else { 1 };
            // A new row after another kind, too.
            if column + across > COLUMNS || column % across != 0 {
                column = 0;
                self.height += CELL;
            }
            self.pieces.push(Piece { r: rect(PAD + column as f32 * CELL, self.height, across as f32 * CELL, CELL), sign });
            column += across;
        }
        self.height += CELL + 4.0;
    }

    fn last_top(&self) -> f32 {
        (self.height - (END - TOP)).max(0.0)
    }

    /// The group that is at the top.
    fn group_now(&self) -> Option<usize> {
        // The last one may be too short to get there.
        if self.last_top() > 0.0 && self.top >= self.last_top() {
            return self.begins.len().checked_sub(1);
        }
        self.begins.iter().rposition(|b| *b <= self.top + 1.0)
    }

    /// What answers to `q`, the best first.
    fn find(&self, q: &str) -> Vec<Sign> {
        let folded = fold(q);
        let query: Vec<&str> = folded.split_whitespace().collect();
        let marked = q.to_lowercase();
        let look = |typos: bool| -> Vec<Sign> {
            // The others of a kind, once the word is there in full.
            let like: Vec<Vec<&str>> = LIKE.iter().filter(|l| l.contains(&folded.as_str())).flat_map(|l| l.iter()).filter(|w| **w != folded).map(|w| w.split(' ').collect()).collect();
            let mut found: Vec<_> = self.groups.iter().flat_map(|g| &g.signs).zip(&self.words).filter_map(|(s, words)| {
                let other = || like.iter().filter_map(|l| words.miss(l, false).filter(|m| *m < 30)).min().map(|m| m + 60);
                let mut miss = words.miss(&query, typos).into_iter().chain(other()).min()?;
                // "phở" is not "phô mai".
                if marked != folded && !words.exact.contains(&marked) {
                    miss += 15;
                }
                // What is in use comes a little earlier.
                if self.latest.iter().any(|l| l.text == s.text) {
                    miss = miss.saturating_sub(6);
                }
                Some(((s.form == Form::Wide, Reverse(self.choices.weight(q, s.text)), miss), *s))
            }).collect();
            found.sort_by_key(|f| f.0);
            found.into_iter().map(|f| f.1).collect()
        };
        let found = look(false);
        if found.is_empty() { look(true) } else { found }
    }

    /// `sign` in the middle of `r`.
    fn paint_sign(&self, ui: &Ui, sign: &Sign, r: D2D_RECT_F) {
        ui.ink(0.95);
        match sign.form {
            Form::Symbol => return ui.text(sign.text, Font::Title, Align::Center, r),
            Form::Wide => return ui.text(sign.text, Font::Small, Align::Center, r),
            Form::Emoji if self.plain => return ui.text(sign.text, Font::Title, Align::Center, r),
            Form::Emoji => {}
        }
        if self.sheet.get().is_none()
            && let Some(b) = signs::load(&emoji(&self.groups), self.px).and_then(|i| gpu::bitmap(ui.c, i.w, i.h, &i.px).ok()?.cast().ok())
        {
            let _ = self.sheet.set(b);
        }
        let Some(b) = self.sheet.get() else { return };
        // On whole pixels of the window, which begins `EDGE` before the panel.
        let whole = |v: f32| ((v + EDGE) * self.s).round() / self.s - EDGE;
        let side = self.px as f32 / self.s;
        ui.part(b, signs::place(sign.at, self.px), rect(whole((r.left + r.right - side) / 2.0), whole((r.top + r.bottom - side) / 2.0), side, side));
    }

    fn paint_picked(&self, ui: &Ui, r: D2D_RECT_F) {
        let wide = |s: &Sign| match s.form {
            Form::Emoji => 25.0,
            Form::Symbol => 18.0,
            Form::Wide => 100.0,
        };
        // The end of it, where it goes on.
        let mut from = self.picked.len();
        let mut all = 0.0;
        while from > 0 && all + wide(&self.picked[from - 1]) <= r.right - r.left {
            from -= 1;
            all += wide(&self.picked[from]);
        }
        let mut x = (r.left + r.right - all) / 2.0;
        for s in &self.picked[from..] {
            self.paint_sign(ui, s, rect(x, r.top, wide(s), r.bottom - r.top));
            x += wide(s);
        }
    }

    fn choose(&mut self, i: usize, more: bool) -> Outcome {
        let Some(sign) = self.pieces.get(i).map(|p| p.sign) else { return Outcome::Keep };
        self.picked.push(sign);
        self.choices.add(&self.query.text, sign.text);
        self.latest.retain(|s| s.text != sign.text);
        self.latest.insert(0, sign);
        self.latest.truncate(LATEST);
        if !cfg!(test) {
            let _ = std::fs::create_dir_all(latest_file().parent().unwrap());
            if let Err(e) = std::fs::write(latest_file(), self.latest.iter().map(|s| format!("{}\n", s.text)).collect::<String>()) {
                eprintln!("emoji: {e}");
            }
        }
        // The list stays as it is meanwhile: nothing moves away from under the mouse.
        if more { Outcome::Keep } else { self.done() }
    }

    fn done(&mut self) -> Outcome {
        Outcome::Do(Action::Insert(What::Text(std::mem::take(&mut self.picked).iter().map(|s| s.text).collect())))
    }
}

impl View for Emoji {
    fn size(&self) -> (f32, f32) {
        (W, H)
    }

    fn radius(&self) -> f32 {
        26.0
    }

    fn paint(&self, ui: &mut Ui) {
        self.query.paint(ui, rect(PAD, 16.0, INNER, 38.0), "Tìm: cười, tim, happy, love…");
        if self.pieces.is_empty() {
            ui.ink(0.6);
            ui.text("Không tìm thấy", Font::Body, Align::Center, rect(PAD, TOP + 100.0, INNER, 30.0));
        }
        ui.clip(rect(0.0, TOP, W, END - TOP), |ui| {
            let y = TOP - self.top;
            for (at, name) in &self.heads {
                if y + at + HEAD > TOP && y + at < END {
                    ui.ink(0.6);
                    ui.text(name, Font::Small, Align::Left, rect(PAD + 6.0, y + at + 4.0, INNER, HEAD - 6.0));
                }
            }
            for (i, p) in self.pieces.iter().enumerate() {
                let r = D2D_RECT_F { top: p.r.top + y, bottom: p.r.bottom + y, ..p.r };
                if r.bottom <= TOP || r.top >= END {
                    continue;
                }
                ui.button(r, i as u32, 11.0);
                if let Some(h) = ui.hits.last_mut() {
                    (h.0.top, h.0.bottom) = (r.top.max(TOP), r.bottom.min(END));
                }
                self.paint_sign(ui, &p.sign, r);
            }
        });

        ui.ink(0.12);
        ui.fill(rect(PAD, END + 2.0, INNER, 1.0), 0.0);
        // What has been put together, or the name of the one under the mouse.
        let line = rect(PAD + 6.0, END + 6.0, INNER - 12.0, 24.0);
        let name = ui.hover.and_then(|i| self.pieces.get(i as usize)).map(|p| p.sign.words.split([',', '|']).next().unwrap_or_default());
        if !self.picked.is_empty() {
            ui.button(line, PICKED, 12.0);
            self.paint_picked(ui, line);
        } else {
            ui.ink(if name.is_some() { 0.9 } else { 0.5 });
            ui.text(name.unwrap_or("Giữ Shift để chọn nhiều"), Font::Small, Align::Center, line);
        }
        let now = self.group_now().filter(|_| self.query.text.trim().is_empty());
        let w = INNER / self.groups.len() as f32;
        for (i, g) in self.groups.iter().enumerate() {
            let r = rect(PAD + i as f32 * w + 1.0, END + 31.0, w - 2.0, 30.0);
            if now == Some(i) {
                ui.color(BLUE, 0.35);
                ui.fill(r, 11.0);
            }
            ui.button(r, GROUP + i as u32, 11.0);
            match g.signs.iter().find(|s| s.text == g.sign) {
                Some(s) => self.paint_sign(ui, s, r),
                None => ui.text(g.sign, Font::Body, Align::Center, r),
            }
        }
        for (i, (id, name)) in [(CLIPS, "Clipboard"), (WINDOWS, "Bảng của Windows")].into_iter().enumerate() {
            let r = rect(PAD + i as f32 * (INNER / 2.0 + 3.0), H - 36.0, INNER / 2.0 - 3.0, 28.0);
            ui.button(r, id, 14.0);
            ui.text(name, Font::Body, Align::Center, r);
        }
    }

    fn click(&mut self, id: u32) -> Outcome {
        match id {
            CLIPS => Outcome::Do(Action::Clips),
            // It has the GIFs, skin colours and the rest of them.
            WINDOWS => Outcome::Do(Action::Insert(What::Windows(VK_OEM_PERIOD))),
            PICKED => self.done(),
            GROUP..CLIPS => {
                self.query.clear();
                self.arrange();
                if let Some(at) = self.begins.get((id - GROUP) as usize) {
                    self.top = at.min(self.last_top());
                }
                Outcome::Keep
            }
            _ => self.choose(id as usize, unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0),
        }
    }

    fn typed(&mut self, c: char) -> bool {
        if !self.query.typed(c, SEARCH) {
            return false;
        }
        self.top = 0.0;
        self.arrange();
        true
    }

    fn step(&mut self, from: Option<u32>, k: VIRTUAL_KEY) -> Option<u32> {
        if !matches!(k, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) || self.pieces.is_empty() {
            return None;
        }
        let to = match from.and_then(|f| self.pieces.get(f as usize)) {
            Some(p) => neighbour(p.r, self.pieces.iter().enumerate().map(|(i, p)| (i as u32, p.r)), k).or(from)?,
            None => self.pieces.iter().position(|p| p.r.top >= self.top)? as u32,
        };
        let r = self.pieces[to as usize].r;
        self.top = self.top.clamp((r.bottom - (END - TOP)).max(0.0), if to == 0 { 0.0 } else { r.top });
        Some(to)
    }

    fn first(&self) -> Option<u32> {
        (!self.picked.is_empty()).then_some(PICKED)
    }

    /// The pictures are there, or cannot be had.
    fn refresh(&mut self) {
        self.plain = signs::load(&emoji(&self.groups), self.px).is_none();
    }

    fn wheel(&mut self, up: bool) {
        self.top = (self.top + if up { -2.0 * CELL } else { 2.0 * CELL }).clamp(0.0, self.last_top());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_whole() {
        let all = groups();
        assert_eq!(all.len(), 10);
        let mut seen = std::collections::HashSet::new();
        for g in &all {
            assert!(!g.name.is_empty() && g.signs.len() > 15, "{}", g.name);
            for s in &g.signs {
                assert!(!s.text.is_empty() && s.text.trim() == s.text && !s.words.is_empty(), "{:?}", s.text);
                assert!(seen.insert(s.text), "twice: {}", s.text);
            }
        }
        let lines = LIST.lines().filter(|l| !l.starts_with('#')).count();
        assert_eq!(seen.len(), lines);
        let wide = &all[9].signs;
        assert!(wide.iter().any(|s| s.text == "(╯°□°)╯︵ ┻━┻" && s.words.starts_with("lật bàn")) && wide.iter().any(|s| s.text == "(－_－) zzZ") && wide.iter().any(|s| s.text == "┬─┬ノ( º _ ºノ)"));
    }

    #[test]
    fn found_without_marks_and_put_in() {
        let mut e = Emoji::new(HWND::default(), 1.0);
        let find = |e: &mut Emoji, q: &str| {
            e.typed('\u{7f}');
            q.chars().for_each(|c| _ = e.typed(c));
            e.pieces.iter().map(|p| p.sign.text).collect::<Vec<_>>()
        };
        assert!(find(&mut e, "tim do").contains(&"❤️"));
        assert!(find(&mut e, "nha").starts_with(&["🏠"]) || find(&mut e, "nha").contains(&"🏠"));
        assert!(find(&mut e, "qwxz").is_empty());
        find(&mut e, "phở");
        assert!(matches!(e.choose(0, true), Outcome::Keep));
        let Outcome::Do(Action::Insert(What::Text(t))) = e.choose(0, false) else { panic!() };
        assert_eq!(t, "🍜🍜");
        // Kept for the next time, once.
        find(&mut e, "");
        assert_eq!((e.latest.len(), e.pieces[0].sign.text), (1, "🍜"));
    }

    #[test]
    fn found_in_both_languages() {
        let e = Emoji::new(HWND::default(), 1.0);
        let first = |q: &str, n: usize| e.find(q).iter().take(n).map(|s| s.text).collect::<Vec<_>>();
        for (q, sign) in [
            ("love", "❤️"), ("cuoi", "😀"), ("cưới", "💍"), ("tim", "❤️"), ("happy", "😀"), ("vui", "😀"), ("sad", "😢"), ("buồn", "😔"), ("house", "🏠"), ("nha", "🏠"), ("home", "🏠"), ("fire", "🔥"), ("lua", "🔥"),
            ("phở", "🍜"), ("ok", "👌"), ("thanks", "🙏"), ("cam on", "🙏"), ("cảm ơn", "🙏"), ("money", "💰"), ("tiền", "💰"), ("birthday", "🎂"), ("sinh nhat", "🎂"), ("li xi", "🧧"), ("location", "📍"),
            ("rocket", "🚀"), ("lol", "😂"), ("check", "✅"), ("euro", "€"), ("mũi tên phải", "➡️"), ("construction", "🏗️"), ("cat", "🐱"), ("meo", "🐱"), ("coffee", "☕"), ("ca phe", "☕"),
        ] {
            assert!(first(q, 6).contains(&sign), "{q}: {:?}", first(q, 6));
        }
        assert_eq!((first("cuoi", 1), first("cưới", 1)), (vec!["😀"], vec!["💍"]));
        // Not yet in full, in another order, with a letter wrong.
        assert!(first("birthd", 4).contains(&"🎂") && first("do tim", 3).contains(&"❤️") && first("rokcet", 3).contains(&"🚀") && first("hapy", 9).contains(&"😀"));
        // The rest of the kind comes too, in the other language or under another word.
        assert!(e.find("bất động sản").iter().any(|s| s.text == "🏠") && e.find("huhu").iter().any(|s| s.text == "😭"));
        assert!(e.find("qwxz").is_empty());
    }

    #[test]
    fn what_was_taken_comes_first() {
        let mut e = Emoji::new(HWND::default(), 1.0);
        "tim".chars().for_each(|c| _ = e.typed(c));
        let sixth = e.pieces[5].sign.text;
        e.choose(5, false);
        e.arrange();
        assert_eq!(e.pieces[0].sign.text, sixth);
    }

    #[test]
    fn arrows_scroll_along() {
        let mut e = Emoji::new(HWND::default(), 1.0);
        let mut at = None;
        for _ in 0..200 {
            at = e.step(at, VK_DOWN);
            let r = e.pieces[at.unwrap() as usize].r;
            assert!(r.top >= e.top - 0.1 && r.bottom <= e.top + (END - TOP) + 0.1, "in sight");
        }
        assert_eq!(e.pieces.last().unwrap().r.top, e.pieces[at.unwrap() as usize].r.top);
        e.click(GROUP + 4);
        assert_eq!(e.group_now(), Some(4));
    }

    /// `cargo test memory_of_emoji -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn memory_of_emoji() {
        use crate::render::gpu::Bench;
        let b = Bench::new();
        b.draw((W, H), |ui| ui.text("Chữ", Font::Body, Align::Left, rect(0.0, 0.0, 99.0, 30.0)));
        println!("device {:.1} MB", Bench::memory());
        let t = std::time::Instant::now();
        signs::make(&emoji(&groups()), 30).unwrap();
        println!("sheet {:.1} MB, {:?}: in the real program that is another process", Bench::memory(), t.elapsed());
        for turn in 0..2 {
            let mut e = Emoji::new(HWND::default(), 1.0);
            b.draw(e.size(), |ui| e.paint(ui));
            println!("{turn}: first page {:.1}", Bench::memory());
            for _ in 0..40 {
                e.wheel(false);
                b.draw(e.size(), |ui| e.paint(ui));
            }
            println!("{turn}: all of it {:.1}", Bench::memory());
            b.trim();
            drop(e);
            println!("{turn}: closed {:.1}", Bench::memory());
        }
    }

    /// `cargo test picture_of_emoji -- --ignored`
    #[test]
    #[ignore]
    fn picture_of_emoji() {
        signs::make(&emoji(&groups()), 45).unwrap();
        let mut e = Emoji::new(HWND::default(), 1.5);
        let shot = |e: &mut Emoji, name: &str, light: bool| {
            // It belongs to what the last picture was drawn with.
            e.sheet = OnceCell::new();
            crate::render::ui::picture(&format!("target/test/{name}.png"), e.size(), 1.5, light, |ui| {
                ui.hover = Some(3);
                e.paint(ui);
            });
        };
        shot(&mut e, "emoji", false);
        // All of it, to see that Windows has a picture for each.
        for i in 0..10 {
            e.click(GROUP + i);
            shot(&mut e, &format!("emoji-{i}"), i % 2 == 1);
        }
        "cuoi".chars().for_each(|c| _ = e.typed(c));
        e.choose(0, true);
        shot(&mut e, "emoji-search", false);
    }
}
