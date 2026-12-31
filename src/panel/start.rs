//! The Start panel, arranged like the one of Windows: search, pinned apps, recent files, all apps by group, the user
//! and power. Whatever the state, `arrange` lays everything out as `Piece`s; painting, clicks and arrows only use those.

use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::core::Interface;

use super::menu::Item;
use super::{Outcome, View};
use crate::bar::action::Action;
use crate::render::gpu;
use crate::render::ui::{Align, BLUE, Font, RED, Ui, rect};
use crate::system::choices::Choices;
use crate::system::find::{self, Finder, Found};
use crate::system::start::{self, Entry, GROUPS, Lists};
use crate::system::verbs;

const PAD: f32 = 32.0;
const COLS: usize = 8;
const CELL: f32 = 84.0;
const ROW: f32 = 92.0;
pub const ICON: f32 = 36.0;
const INNER: f32 = COLS as f32 * CELL;
pub const W: f32 = INNER + 2.0 * PAD;
const SEARCH: f32 = 40.0;
const TOP: f32 = 18.0 + SEARCH + 12.0;
const BODY: f32 = 540.0;
const FOOT: f32 = 62.0;
const HEAD: f32 = 44.0;
/// Recent files.
const LINE: f32 = 54.0;
const LINES: usize = 3;
/// While searching: what was found on the left, and what can be done with the one that is chosen on the right.
const LIST: f32 = 396.0;
const ENTRY: f32 = 46.0;
const SIDE: D2D_RECT_F = D2D_RECT_F { left: PAD + LIST + 16.0, top: TOP + 2.0, right: PAD + INNER, bottom: TOP + BODY - 10.0 };
/// One thing that can be done, and the first of them, which is to open it.
const ACT: f32 = 32.0;
const FIRST: f32 = 36.0;
/// Pictures.
const TILE: (f32, f32) = (LIST / 3.0, 126.0);
pub const PHOTO: f32 = 100.0;
const PHOTO_HIGH: f32 = 80.0;
/// Programs from outside the Start menu that one search shows.
const OTHERS: usize = 12;
/// Groups.
const CARD: f32 = 148.0;
const CARDS: usize = 4;
/// Scrolling takes this many seconds.
const TURN: f32 = 0.18;

// Smaller ids are places in `pieces`.
const USER: u32 = 1_000_000;
const POWER: u32 = 1_000_001;
/// The arrow of a piece, which chooses it; and what can be done with the chosen one.
const PICK: u32 = 600_000;
const ACTS: u32 = 500_000;
/// The large picture of the chosen one, to be dragged like the small one.
const LARGE: u32 = 499_999;

enum Look {
    Title(String),
    Link(String),
    App(Arc<Entry>),
    Recent(Arc<Entry>, String),
    /// Something found, with where it is; empty for an app.
    Row(Arc<Entry>, String),
    /// A file by what is in it.
    Photo(Arc<Entry>),
    Card,
    /// An app in a group's card.
    Icon(Arc<Entry>),
    /// What else is in the group, as tiny icons.
    Rest(Vec<Arc<Entry>>),
    Caption(String),
}

#[derive(Clone)]
enum To {
    Open(Arc<Entry>),
    AllPins,
    AllRecent,
    Listing,
    Group(usize),
    Home,
}

struct Piece {
    /// From the top left of the scrolled contents.
    r: D2D_RECT_F,
    look: Look,
    to: Option<To>,
}

struct Act {
    glyph: &'static str,
    text: String,
    action: Action,
    /// Goes above it.
    title: Option<&'static str>,
}

pub struct Start {
    bar: HWND,
    /// While searching: what the right side is about, and what that offers.
    chosen: Option<Arc<Entry>>,
    /// Something else was typed: begin with the first one again.
    anew: bool,
    acts: Vec<Act>,
    lists: Lists,
    query: String,
    /// What was opened for which `query` before.
    choices: Choices,
    finder: Finder,
    found: Found,
    /// All of `query` is selected: what is typed next replaces it.
    selected: bool,
    all_pins: bool,
    all_recent: bool,
    /// All apps by name instead of by group.
    listing: bool,
    /// The group being looked into.
    group: Option<usize>,
    pieces: Vec<Piece>,
    height: f32,
    top: f32,
    /// When it last scrolled, and how far.
    turned: Option<(Instant, f32)>,
    /// By `launch`. Only for what has been in sight.
    icons: RefCell<HashMap<String, ID2D1Bitmap>>,
    /// The same for pictures. Only for what is found now: they are larger.
    photos: RefCell<HashMap<String, ID2D1Bitmap>>,
}

impl Start {
    /// `px`: size of the icons. `photo`: of the pictures.
    pub fn new(bar: HWND, px: i32, photo: i32) -> Start {
        let mut s = Start { bar, chosen: None, anew: false, acts: vec![], lists: start::lists(), query: String::new(), choices: Choices::load(), finder: Finder::new(bar, px, photo), found: Found::default(), selected: false, all_pins: false, all_recent: false, listing: false, group: None, pieces: vec![], height: 0.0, top: 0.0, turned: None, icons: Default::default(), photos: Default::default() };
        s.arrange();
        s
    }

    fn arrange(&mut self) {
        let mut out = Pieces(vec![], 0.0);
        let l = &self.lists;
        let q = self.query.trim();
        let recent = |(e, at): &(Arc<Entry>, Option<std::time::SystemTime>)| (e.clone(), at.map_or("Mới thêm".into(), |t| start::ago(t.elapsed().unwrap_or_default())));
        if !q.is_empty() {
            // What was opened for this before comes first, wherever it is from.
            let rated = |of: &[Arc<Entry>]| of.iter().filter_map(|e| Some(((Reverse(self.choices.weight(q, &e.launch)), start::rank_app(&e.name, q)?), e.clone()))).collect::<Vec<_>>();
            let folder = |e: &Entry| Path::new(&e.launch).parent().map(|p| p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()).unwrap_or_default();
            let mut found: Vec<_> = rated(&l.all).into_iter().map(|(at, e)| (at, e, String::new())).collect();
            let (known, mut others): (Vec<_>, Vec<_>) = rated(&l.others).into_iter().partition(|f| f.0.0.0 > 0);
            found.extend(known.into_iter().map(|(at, e)| (at, folder(&e), e)).map(|(at, note, e)| (at, e, note)));
            found.sort_by_key(|f| f.0);
            out.rows(found.into_iter().map(|f| (f.1, f.2)).collect());
            // Below the apps, however well they match: many are installers and tools.
            others.sort_by_key(|f| f.0);
            if !others.is_empty() {
                out.head("Chương trình khác", None);
                out.rows(others.into_iter().take(OTHERS).map(|(_, e)| { let note = folder(&e); (e, note) }).collect());
            }
            // Files used lately are known at once. The rest comes from the index a moment later, below them, so that nothing
            // moves away from under the mouse. Until then what was found for the letters before is narrowed down.
            let mut had: HashSet<&str> = l.others.iter().map(|e| e.launch.as_str()).collect();
            let mut files: Vec<_> = l.recent.iter().filter(|r| r.1.is_some() && start::rank(&r.0.name, q).is_some() && had.insert(&r.0.launch)).map(recent).collect();
            files.extend(self.found.files.iter().filter(|e| start::rank(&e.name, q).is_some() && had.insert(&e.launch)).map(|e| (e.clone(), folder(e))));
            let (photos, files): (Vec<_>, Vec<_>) = files.into_iter().partition(|f| find::is_picture(&f.0.launch));
            let photos: Vec<_> = photos.into_iter().map(|p| p.0).take(find::PICTURES).collect();
            if !photos.is_empty() {
                out.head("Ảnh và video", None);
                out.photos(photos);
            }
            if !files.is_empty() {
                out.head("Tệp và thư mục", None);
                out.rows(files);
            }
            // Without apps the first line is what Enter opens, so the title goes after it in the list, not on screen.
            if matches!(out.0.first(), Some(Piece { look: Look::Title(_), .. })) {
                out.0.swap(0, 1);
            }
        } else if let Some(g) = self.group {
            out.head(GROUPS[g], Some(("\u{2039} Quay lại", To::Home)));
            out.apps(self.members(g).iter());
        } else {
            let pins: Vec<_> = l.pins.iter().flatten().filter_map(|p| l.all.iter().find(|e| e.launch == *p)).collect();
            let more = |open: bool| if open { "Thu gọn" } else { "Hiện tất cả" };
            if !pins.is_empty() {
                let few = 2 * COLS;
                out.head("Đã ghim", (pins.len() > few).then(|| (more(self.all_pins), To::AllPins)));
                let shown = if self.all_pins { pins.len() } else { few };
                out.apps(pins.into_iter().take(shown));
            }
            if !l.recent.is_empty() {
                let few = 2 * LINES;
                out.head("Gần đây", (l.recent.len() > few).then(|| (more(self.all_recent), To::AllRecent)));
                out.recent(l.recent.iter().take(if self.all_recent { usize::MAX } else { few }).map(recent).collect());
            }
            if !l.all.is_empty() {
                out.head("Tất cả", Some((if self.listing { "Xem: Danh sách" } else { "Xem: Nhóm" }, To::Listing)));
            }
            if self.listing {
                out.apps(l.all.iter());
            } else {
                let groups = (0..GROUPS.len()).map(|g| (g, self.members(g))).filter(|g| !g.1.is_empty());
                out.groups(groups.collect());
            }
        }
        (self.pieces, self.height) = (out.0, out.1);
        self.top = self.top.min(self.last_top());
        self.choose_again();
    }

    /// After a change of what was found: stay with what was chosen, or begin with the first.
    fn choose_again(&mut self) {
        let found = || self.pieces.iter().filter(|_| !self.query.trim().is_empty()).filter_map(entry_of);
        let anew = std::mem::take(&mut self.anew);
        let next = found().find(|e| !anew && self.chosen.as_ref().is_some_and(|c| c.launch == e.launch)).or_else(|| found().next()).cloned();
        self.choose(next);
        let photos = || self.pieces.iter().filter_map(|p| if let Look::Photo(e) = &p.look { Some(e) } else { None });
        let wanted: Vec<_> = self.chosen.iter().chain(photos()).cloned().collect();
        self.photos.borrow_mut().retain(|path, _| wanted.iter().any(|p| p.launch == *path));
        if wanted.iter().any(|p| p.picture.get().is_none()) {
            self.finder.show(wanted);
        }
    }

    fn choose(&mut self, e: Option<Arc<Entry>>) {
        let same = matches!((&self.chosen, &e), (Some(a), Some(b)) if a.launch == b.launch);
        self.chosen = e;
        if same {
            return;
        }
        self.acts.clear();
        if let Some(e) = &self.chosen {
            self.acts.push(Act { glyph: "", text: "Mở".into(), action: Action::Open(e.launch.clone()), title: None });
            verbs::ask_soon(self.bar, e.launch.clone(), self.is_app(e));
        }
    }

    /// `e` is opened. Files are left out: they come in after the programs, and would move those.
    fn remember(&mut self, e: &Entry) {
        if self.is_app(e) || self.lists.others.iter().any(|o| o.launch == e.launch) {
            self.choices.add(&self.query, &e.launch);
        }
    }

    fn is_app(&self, e: &Entry) -> bool {
        self.lists.all.iter().any(|a| a.launch == e.launch)
    }

    /// Where the chosen one is among the pieces.
    fn chosen_at(&self) -> Option<u32> {
        let c = self.chosen.as_ref()?;
        self.pieces.iter().position(|p| entry_of(p).is_some_and(|e| e.launch == c.launch)).map(|i| i as u32)
    }

    /// Where each of `acts` is.
    fn places(&self) -> Vec<D2D_RECT_F> {
        let mut y = SIDE.top + 158.0;
        self.acts.iter().enumerate().map(|(i, a)| {
            if a.title.is_some() {
                y += 24.0;
            }
            let r = rect(SIDE.left + 12.0, y, SIDE.right - SIDE.left - 24.0, if i == 0 { FIRST } else { ACT });
            y = r.bottom + if i == 0 { 8.0 } else { 0.0 };
            r
        }).collect()
    }

    /// The right side while searching.
    fn paint_side(&self, ui: &mut Ui) {
        let Some(e) = &self.chosen else { return };
        ui.card(SIDE, 18.0);
        let (x, w) = (SIDE.left + 12.0, SIDE.right - SIDE.left - 24.0);
        let file = !self.is_app(e);
        if file {
            ui.hits.push((rect(x, SIDE.top + 8.0, w, 94.0), LARGE));
        }
        match self.photo(ui, e) {
            Some(b) => {
                let size = unsafe { b.GetSize() };
                let (wide, high) = if find::is_picture(&e.launch) { (w, 86.0) } else { (68.0, 68.0) };
                let k = (wide / size.width).min(high / size.height);
                let (pw, ph) = (size.width * k, size.height * k);
                let at = rect(x + (w - pw) / 2.0, SIDE.top + 12.0 + (86.0 - ph) / 2.0, pw, ph);
                if find::is_picture(&e.launch) { ui.photo(&b, at, 6.0) } else { ui.image(&b, at) }
            }
            // Until the large one is there.
            None => self.draw_icon(ui, e, x + (w - ICON) / 2.0, SIDE.top + 12.0 + (86.0 - ICON) / 2.0, ICON),
        }
        ui.ink(0.95);
        ui.heading(&e.name, rect(x, SIDE.top + 104.0, w, 36.0));
        // Unless the name needs the room.
        if !file && e.name.chars().count() < 30 {
            ui.ink(0.6);
            ui.text("Ứng dụng", Font::Small, Align::Center, rect(x, SIDE.top + 126.0, w, 16.0));
        }
        for (i, (a, r)) in self.acts.iter().zip(self.places()).enumerate() {
            let id = ACTS + i as u32;
            if let Some(t) = a.title {
                ui.ink(0.6);
                ui.text(t, Font::Small, Align::Left, rect(r.left + 8.0, r.top - 20.0, w, 18.0));
            }
            if i == 0 {
                ui.color(BLUE, 1.0);
                ui.fill(r, FIRST / 2.0);
                ui.button(r, id, FIRST / 2.0);
                ui.color([1.0; 3], 1.0);
                ui.text(&a.text, Font::Bold, Align::Center, r);
                continue;
            }
            ui.button(r, id, 10.0);
            if matches!(&a.action, Action::Verb(_, v) if v == "uninstall") {
                ui.color(RED, 1.0);
            }
            ui.text(a.glyph, Font::Glyph, Align::Center, rect(r.left + 4.0, r.top, 28.0, ACT));
            ui.text(&a.text, Font::Body, Align::Left, rect(r.left + 40.0, r.top, w - 46.0, ACT));
        }
    }

    /// The apps of a group, pinned ones first: only three or four show on its card.
    fn members(&self, g: usize) -> Vec<Arc<Entry>> {
        let mut m: Vec<_> = self.lists.all.iter().filter(|e| e.group == g).cloned().collect();
        m.sort_by_key(|e| !self.lists.pins.as_ref().is_some_and(|p| p.contains(&e.launch)));
        m
    }

    fn last_top(&self) -> f32 {
        (self.height - BODY).max(0.0)
    }

    fn scroll(&mut self, to: f32) {
        let to = to.clamp(0.0, self.last_top());
        if to != self.top {
            // Go on from wherever the last move has got to.
            self.turned = Some((Instant::now(), to - self.top + self.left()));
            self.top = to;
        }
    }

    /// Still to slide, slowing down towards the end.
    fn left(&self) -> f32 {
        self.turned.map_or(0.0, |t| t.1 * (1.0 - t.0.elapsed().as_secs_f32() / TURN).max(0.0).powi(3))
    }

    fn icon(&self, ui: &Ui, e: &Entry) -> Option<ID2D1Bitmap> {
        let mut icons = self.icons.borrow_mut();
        if !icons.contains_key(&e.launch) {
            let i = e.icon.get()?.as_ref()?;
            // Every search brings other files.
            if icons.len() >= 300 {
                icons.clear();
            }
            icons.insert(e.launch.clone(), gpu::bitmap(ui.c, i.w, i.h, &i.px).ok()?.cast().ok()?);
        }
        icons.get(&e.launch).cloned()
    }

    fn photo(&self, ui: &Ui, e: &Entry) -> Option<ID2D1Bitmap> {
        let mut photos = self.photos.borrow_mut();
        if !photos.contains_key(&e.launch) {
            let i = e.picture.get()?.as_ref()?;
            photos.insert(e.launch.clone(), gpu::bitmap(ui.c, i.w, i.h, &i.px).ok()?.cast().ok()?);
        }
        photos.get(&e.launch).cloned()
    }

    fn draw_icon(&self, ui: &Ui, e: &Entry, x: f32, y: f32, side: f32) {
        match self.icon(ui, e) {
            Some(b) => ui.image(&b, rect(x, y, side, side)),
            None => {
                ui.ink(0.12);
                ui.fill(rect(x, y, side, side), side * 0.25);
            }
        }
    }

    fn draw(&self, ui: &Ui, p: &Piece, r: D2D_RECT_F) {
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        ui.ink(0.95);
        match &p.look {
            Look::Title(t) => ui.text(t, Font::Bold, Align::Left, r),
            Look::Link(t) => ui.text(t, Font::Body, Align::Center, r),
            Look::Caption(t) => ui.text(t, Font::Body, Align::Center, r),
            Look::App(e) => {
                self.draw_icon(ui, e, r.left + (w - ICON) / 2.0, r.top + 9.0, ICON);
                ui.ink(0.95);
                ui.label(&e.name, rect(r.left + 3.0, r.top + 50.0, w - 6.0, 32.0));
            }
            Look::Recent(e, note) => {
                self.draw_icon(ui, e, r.left + 8.0, r.top + 9.0, 32.0);
                ui.ink(0.95);
                ui.text(&e.name, Font::Body, Align::Left, rect(r.left + 50.0, r.top + 7.0, w - 56.0, 18.0));
                ui.ink(0.6);
                ui.text(note, Font::Small, Align::Left, rect(r.left + 50.0, r.top + 25.0, w - 56.0, 16.0));
            }
            Look::Row(e, note) => {
                self.draw_icon(ui, e, r.left + 10.0, r.top + (h - 28.0) / 2.0, 28.0);
                ui.ink(0.95);
                let room = w - 50.0 - 40.0;
                if note.is_empty() {
                    ui.text(&e.name, Font::Body, Align::Left, rect(r.left + 50.0, r.top, room, h));
                } else {
                    ui.text(&e.name, Font::Body, Align::Left, rect(r.left + 50.0, r.top + 5.0, room, 18.0));
                    ui.ink(0.6);
                    ui.text(note, Font::Small, Align::Left, rect(r.left + 50.0, r.top + 22.0, room, 16.0));
                }
            }
            Look::Photo(e) => {
                let (x, y) = (r.left + (w - PHOTO) / 2.0, r.top + 5.0);
                match self.photo(ui, e) {
                    Some(b) => {
                        // All of it, however wide or high: a logo cut off is hard to tell.
                        let size = unsafe { b.GetSize() };
                        let k = (PHOTO / size.width).min(PHOTO_HIGH / size.height);
                        let (pw, ph) = (size.width * k, size.height * k);
                        ui.photo(&b, rect(x + (PHOTO - pw) / 2.0, y + (PHOTO_HIGH - ph) / 2.0, pw, ph), 6.0);
                    }
                    None => {
                        ui.ink(0.06);
                        ui.fill(rect(x, y, PHOTO, PHOTO_HIGH), 8.0);
                        self.draw_icon(ui, e, r.left + (w - ICON) / 2.0, y + (PHOTO_HIGH - ICON) / 2.0, ICON);
                    }
                }
                if find::is_video(&e.launch) {
                    let at = rect(x + 4.0, y + PHOTO_HIGH - 24.0, 20.0, 20.0);
                    ui.color([0.0; 3], 0.6);
                    ui.fill(at, 10.0);
                    ui.color([1.0; 3], 0.95);
                    ui.text("\u{E768}", Font::SmallGlyph, Align::Center, at);
                }
                ui.ink(0.95);
                ui.label(&e.name, rect(r.left + 4.0, r.top + 88.0, w - 8.0, 32.0));
            }
            Look::Card => ui.card(r, 16.0),
            Look::Icon(e) => self.draw_icon(ui, e, r.left + (w - 32.0) / 2.0, r.top + (h - 32.0) / 2.0, 32.0),
            Look::Rest(some) => {
                for (i, e) in some.iter().enumerate() {
                    let at = |i: usize| (i as f32 - 0.5) * 18.0 - 7.5;
                    self.draw_icon(ui, e, r.left + w / 2.0 + at(i % 2), r.top + h / 2.0 + at(i / 2), 15.0);
                }
            }
        }
    }
}

/// Pieces laid out so far, and where the next one goes.
struct Pieces(Vec<Piece>, f32);

impl Pieces {
    fn add(&mut self, r: D2D_RECT_F, look: Look, to: Option<To>) {
        self.0.push(Piece { r, look, to });
    }

    fn head(&mut self, title: &str, link: Option<(&str, To)>) {
        self.add(rect(8.0, self.1, 300.0, HEAD), Look::Title(title.into()), None);
        if let Some((text, to)) = link {
            self.add(rect(INNER - 124.0, self.1 + 7.0, 120.0, 30.0), Look::Link(text.into()), Some(to));
        }
        self.1 += HEAD;
    }

    fn apps<'a>(&mut self, all: impl Iterator<Item = &'a Arc<Entry>>) {
        let mut n = 0;
        for e in all {
            let (x, y) = ((n % COLS) as f32 * CELL, self.1 + (n / COLS) as f32 * ROW);
            self.add(rect(x + 2.0, y + 2.0, CELL - 4.0, ROW - 4.0), Look::App(e.clone()), Some(To::Open(e.clone())));
            n += 1;
        }
        self.1 += n.div_ceil(COLS) as f32 * ROW + 6.0;
    }

    fn recent(&mut self, all: Vec<(Arc<Entry>, String)>) {
        let (n, w) = (all.len(), INNER / LINES as f32);
        for (i, (e, note)) in all.into_iter().enumerate() {
            let (x, y) = ((i % LINES) as f32 * w, self.1 + (i / LINES) as f32 * LINE);
            self.add(rect(x + 2.0, y + 2.0, w - 4.0, LINE - 4.0), Look::Recent(e.clone(), note), Some(To::Open(e)));
        }
        self.1 += n.div_ceil(LINES) as f32 * LINE + 6.0;
    }

    fn rows(&mut self, all: Vec<(Arc<Entry>, String)>) {
        for (e, note) in all {
            self.add(rect(0.0, self.1 + 1.0, LIST, ENTRY - 2.0), Look::Row(e.clone(), note), Some(To::Open(e)));
            self.1 += ENTRY;
        }
        self.1 += 6.0;
    }

    fn photos(&mut self, all: Vec<Arc<Entry>>) {
        let (n, (w, h)) = (all.len(), TILE);
        let across = (LIST / w).round() as usize;
        for (i, e) in all.into_iter().enumerate() {
            let (x, y) = ((i % across) as f32 * w, self.1 + (i / across) as f32 * h);
            self.add(rect(x + 2.0, y + 2.0, w - 4.0, h - 4.0), Look::Photo(e.clone()), Some(To::Open(e)));
        }
        self.1 += n.div_ceil(across) as f32 * h + 6.0;
    }

    fn groups(&mut self, all: Vec<(usize, Vec<Arc<Entry>>)>) {
        const HIGH: f32 = CARD + 38.0;
        const TILE: f32 = (CARD - 16.0) / 2.0;
        let (n, gap) = (all.len(), (INNER - CARDS as f32 * CARD) / (CARDS - 1) as f32);
        for (i, (g, apps)) in all.into_iter().enumerate() {
            let (x, y) = ((i % CARDS) as f32 * (CARD + gap), self.1 + (i / CARDS) as f32 * HIGH);
            self.add(rect(x, y, CARD, CARD), Look::Card, None);
            let tile = |k: usize| rect(x + 8.0 + (k % 2) as f32 * TILE + 3.0, y + 8.0 + (k / 2) as f32 * TILE + 3.0, TILE - 6.0, TILE - 6.0);
            let single = if apps.len() > 4 { 3 } else { apps.len() };
            for (k, e) in apps[..single].iter().enumerate() {
                self.add(tile(k), Look::Icon(e.clone()), Some(To::Open(e.clone())));
            }
            if apps.len() > single {
                self.add(tile(3), Look::Rest(apps[single..].iter().take(4).cloned().collect()), Some(To::Group(g)));
            }
            self.add(rect(x + 4.0, y + CARD + 3.0, CARD - 8.0, 26.0), Look::Caption(GROUPS[g].into()), Some(To::Group(g)));
        }
        self.1 += n.div_ceil(CARDS) as f32 * HIGH;
    }
}

/// What was found that this piece stands for.
fn entry_of(p: &Piece) -> Option<&Arc<Entry>> {
    if let Look::Row(e, _) | Look::Photo(e) = &p.look { Some(e) } else { None }
}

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

impl Start {
    /// Choose something else of what was found.
    fn pick(&mut self, e: Option<Arc<Entry>>) {
        if e.is_some() {
            self.choose(e);
            self.choose_again(); // for its picture
        }
    }
}

impl View for Start {
    fn size(&self) -> (f32, f32) {
        (W, TOP + BODY + FOOT)
    }

    fn radius(&self) -> f32 {
        26.0
    }

    fn paint(&self, ui: &mut Ui) {
        ui.card(rect(PAD, 18.0, INNER, SEARCH), SEARCH / 2.0);
        ui.ink(0.6);
        ui.text("\u{E721}", Font::Glyph, Align::Center, rect(PAD + 10.0, 18.0, 28.0, SEARCH));
        let hint = self.query.is_empty();
        ui.ink(if hint { 0.55 } else { 0.95 });
        let text = if hint { "Tìm ứng dụng, tệp và thư mục" } else { &format!("{}|", self.query) };
        let at = rect(PAD + 46.0, 18.0, INNER - 64.0, SEARCH);
        if self.selected {
            ui.selected(&self.query, Font::Body, at);
        } else {
            ui.text(text, Font::Body, Align::Left, at);
        }

        if self.pieces.is_empty() {
            ui.ink(0.6);
            let text = match () {
                _ if self.lists.all.is_empty() => "Đang đọc danh sách ứng dụng…",
                // Too short a wait to say so.
                _ if self.found.query != self.query.trim() => "",
                _ => "Không tìm thấy",
            };
            ui.text(text, Font::Body, Align::Center, rect(PAD, TOP, INNER, BODY));
        }
        let top = self.top - self.left();
        ui.clip(rect(0.0, TOP, W, BODY), |ui| {
            for (i, p) in self.pieces.iter().enumerate() {
                let at = rect(PAD + p.r.left, TOP + p.r.top - top, p.r.right - p.r.left, p.r.bottom - p.r.top);
                if at.bottom <= TOP || at.top >= TOP + BODY {
                    continue;
                }
                let (id, picked) = (i as u32, entry_of(p).is_some_and(|e| self.chosen.as_ref().is_some_and(|c| c.launch == e.launch)));
                if picked {
                    ui.card(at, 12.0);
                }
                if p.to.is_some() {
                    // Only the part in sight can be pressed; the light is cut off by the clip anyway.
                    ui.button(at, id, 12.0);
                    if let Some(hit) = ui.hits.last_mut() {
                        (hit.0.top, hit.0.bottom) = (at.top.max(TOP), at.bottom.min(TOP + BODY));
                    }
                }
                self.draw(ui, p, at);
                if entry_of(p).is_some() && (picked || ui.hover == Some(id) || ui.hover == Some(PICK + id)) {
                    let arrow = if matches!(p.look, Look::Photo(_)) { rect(at.right - 28.0, at.top + 2.0, 26.0, 26.0) } else { rect(at.right - 34.0, at.top + (at.bottom - at.top - 28.0) / 2.0, 28.0, 28.0) };
                    if arrow.top >= TOP && arrow.bottom <= TOP + BODY {
                        ui.button(arrow, PICK + id, 14.0);
                        ui.ink(0.7);
                        ui.text("\u{E76C}", Font::SmallGlyph, Align::Center, arrow);
                    }
                }
            }
        });
        self.paint_side(ui);
        if self.last_top() > 0.0 {
            ui.ink(0.3);
            ui.fill(rect(if self.chosen.is_some() { PAD + LIST + 6.0 } else { W - 11.0 }, TOP + top / self.height * BODY, 3.0, BODY / self.height * BODY), 1.5);
        }

        let y = TOP + BODY;
        ui.ink(0.12);
        ui.fill(rect(PAD, y, INNER, 1.0), 0.0);
        if let Some(u) = &self.lists.user {
            ui.button(rect(PAD, y + 9.0, 240.0, 44.0), USER, 14.0);
            match self.icon(ui, u) {
                Some(b) => ui.disc(&b, PAD + 24.0, y + 31.0, 16.0),
                None => ui.text("\u{E77B}", Font::Glyph, Align::Center, rect(PAD + 8.0, y + 9.0, 32.0, 44.0)),
            }
            ui.ink(0.95);
            ui.text(&u.name, Font::Body, Align::Left, rect(PAD + 50.0, y + 9.0, 184.0, 44.0));
        }
        ui.button(rect(PAD + INNER - 44.0, y + 9.0, 44.0, 44.0), POWER, 14.0);
        ui.text("\u{E7E8}", Font::Glyph, Align::Center, rect(PAD + INNER - 44.0, y + 9.0, 44.0, 44.0));
    }

    fn click(&mut self, id: u32) -> Outcome {
        let to = match id {
            USER => return Outcome::Do(Action::Open("ms-settings:yourinfo".into())),
            POWER => return Outcome::Ask(Action::PowerMenu),
            PICK..USER => {
                let e = self.pieces.get((id - PICK) as usize).and_then(entry_of).cloned();
                self.pick(e);
                return Outcome::Keep;
            }
            ACTS..PICK => {
                let Some(a) = self.acts.get((id - ACTS) as usize).map(|a| a.action.clone()) else { return Outcome::Keep };
                if id == ACTS && let Some(e) = self.chosen.clone() {
                    self.remember(&e);
                }
                // What becomes of pins is seen here.
                let stay = matches!(a, Action::ToggleStartPin(_) | Action::StartPinFirst(_) | Action::ToggleBarPin(..));
                return if stay { Outcome::Ask(a) } else { Outcome::Do(a) };
            }
            _ => self.pieces.get(id as usize).and_then(|p| p.to.clone()),
        };
        match to {
            Some(To::Open(e)) => {
                self.remember(&e);
                return Outcome::Do(Action::Open(e.launch.clone()));
            }
            Some(To::AllPins) => self.all_pins ^= true,
            Some(To::AllRecent) => self.all_recent ^= true,
            Some(To::Listing) => self.listing ^= true,
            Some(To::Group(g)) => (self.group, self.top, self.turned) = (Some(g), 0.0, None),
            Some(To::Home) => self.group = None,
            None => {}
        }
        self.arrange();
        Outcome::Keep
    }

    fn file(&self, id: u32) -> Option<String> {
        let e = match id {
            LARGE => self.chosen.clone()?,
            _ => match self.pieces.get(id as usize)?.to.clone()? {
                To::Open(e) => e,
                _ => return None,
            },
        };
        // Not an app, which has no file to give.
        (!self.is_app(&e) && Path::new(&e.launch).is_absolute()).then(|| e.launch.clone())
    }

    fn menu(&self, id: u32) -> Option<Action> {
        let id = if (PICK..USER).contains(&id) { id - PICK } else { id };
        let Some(To::Open(e)) = self.pieces.get(id as usize)?.to.clone() else { return None };
        Some(if self.is_app(&e) { Action::AppMenu(e.launch.clone()) } else { Action::FileMenu(e.launch.clone()) })
    }

    fn typed(&mut self, c: char) -> bool {
        if c == '\u{1}' {
            // Ctrl+A
            self.selected = !self.query.is_empty();
            return self.selected;
        }
        if c.is_control() && !matches!(c, '\u{8}' | '\u{7f}') {
            return false;
        }
        if std::mem::take(&mut self.selected) {
            self.query.clear();
        }
        match c {
            '\u{8}' => drop(self.query.pop()),
            '\u{7f}' => self.query.clear(), // Ctrl+Backspace
            // More would not fit in the box.
            c if self.query.chars().count() < 60 => self.query.push(c),
            _ => {}
        }
        (self.top, self.turned) = (0.0, None);
        self.finder.ask(self.query.trim());
        self.anew = true;
        self.arrange();
        true
    }

    fn step(&mut self, from: Option<u32>, k: VIRTUAL_KEY) -> Option<u32> {
        if !matches!(k, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) {
            return None;
        }
        self.selected = false;
        let from = match from {
            // Up and down on the right side, and back to the left.
            Some(id @ ACTS..PICK) => {
                return match k {
                    VK_LEFT => self.chosen_at(),
                    VK_UP => Some(id.max(ACTS + 1) - 1),
                    VK_DOWN => Some((id + 1).min(ACTS + self.acts.len().max(1) as u32 - 1)),
                    _ => Some(id),
                };
            }
            Some(id @ PICK..USER) => Some(id - PICK),
            from => from,
        };
        let all = || self.pieces.iter().enumerate().filter(|(_, p)| p.to.is_some()).map(|(i, p)| (i as u32, p.r));
        let to = match from.and_then(|i| self.pieces.get(i as usize)) {
            Some(p) => match neighbour(p.r, all(), k) {
                None if k == VK_RIGHT && self.chosen.is_some() => return Some(ACTS),
                to => to.or(from)?,
            },
            None => all().find(|(_, r)| r.top >= self.top)?.0,
        };
        let r = self.pieces[to as usize].r;
        // With the title above it, when there is one.
        let least = r.bottom + 8.0 - BODY;
        self.scroll(self.top.clamp(least, (r.top - HEAD).max(least)));
        if let Some(e) = entry_of(&self.pieces[to as usize]).cloned() {
            self.pick(Some(e));
        }
        Some(to)
    }

    fn wheel(&mut self, up: bool) {
        self.scroll(self.top + if up { -ROW } else { ROW });
    }

    fn refresh(&mut self) {
        (self.lists, self.found) = (start::lists(), find::found());
        self.arrange();
    }

    fn refresh_at(&mut self, hover: Option<u32>) -> Option<u32> {
        // More was found: what was under the mouse or the arrow keys may have moved.
        let was = hover.and_then(|h| self.pieces.get(h as usize)).and_then(entry_of).map(|e| e.launch.clone());
        self.refresh();
        let now = was.and_then(|l| self.pieces.iter().position(|p| entry_of(p).is_some_and(|e| e.launch == l)));
        now.map(|i| i as u32).or(hover)
    }

    fn offer(&mut self, of: &str, [others, pins, recent, last]: [Vec<Item>; 4]) {
        if self.chosen.as_ref().is_none_or(|c| c.launch != of) {
            return;
        }
        self.acts.truncate(1);
        // Files opened lately get the room that is left. What removes the app keeps its distance.
        let room = SIDE.bottom - SIDE.top - 158.0 - FIRST - 8.0 - 48.0 - 10.0 - (others.len() + pins.len() + last.len()) as f32 * ACT;
        let few = (room / ACT).max(0.0) as usize;
        for (rows, title) in [(others, None), (pins, None), (recent.into_iter().take(few).collect(), Some("Mở gần đây")), (last, Some(""))] {
            let rows = rows.into_iter().filter_map(|i| if let Item::Row(glyph, text, action) = i { Some((glyph, text, action)) } else { None });
            self.acts.extend(rows.enumerate().map(|(i, (glyph, text, action))| Act { glyph, text, action, title: title.filter(|_| i == 0) }));
        }
    }

    fn moving(&self) -> bool {
        self.turned.is_some_and(|t| t.0.elapsed().as_secs_f32() < TURN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_a_selects_what_was_typed() {
        let mut s = Start::new(HWND::default(), 36, 100);
        assert!(!s.typed('\u{1}'), "nothing to select");
        let mut after = |keys: &str| {
            s.query.clear();
            keys.chars().for_each(|c| _ = s.typed(c));
            (s.query.clone(), s.selected)
        };
        assert_eq!(after("zalo\u{1}"), ("zalo".into(), true));
        assert_eq!(after("zalo\u{1}\u{8}"), ("".into(), false));
        assert_eq!(after("zalo\u{1}w"), ("w".into(), false));
        assert_eq!(after("zalo\u{1}\r"), ("zalo".into(), true), "Enter opens, it does not type");
        assert_eq!(after("zalo\u{8}"), ("zal".into(), false));
    }

    #[test]
    fn arrows_go_to_the_nearest_piece() {
        // Two rows of three, and a wide piece below.
        let mut all: Vec<_> = (0..6).map(|i| (i, rect((i % 3) as f32 * 80.0, (i / 3) as f32 * 90.0, 80.0, 90.0))).collect();
        all.push((6, rect(0.0, 180.0, 240.0, 50.0)));
        let go = |from: usize, k| neighbour(all[from].1, all.iter().copied(), k);
        assert_eq!(go(0, VK_RIGHT), Some(1));
        assert_eq!(go(2, VK_RIGHT), None, "no jump to another row");
        assert_eq!(go(1, VK_DOWN), Some(4));
        assert_eq!(go(3, VK_DOWN), Some(6));
        assert_eq!(go(6, VK_UP), Some(4));
        assert_eq!(go(0, VK_UP), None);
    }

    fn searching(apps: &[(&str, &str)], q: &str) -> Start {
        let mut s = Start::new(HWND::default(), 72, 200);
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let mut icons = crate::system::icons::Icons::new(72, false);
        let mut large = crate::system::icons::Icons::new(200, false);
        s.lists.all = apps.iter().map(|(name, launch)| {
            let e = Entry { name: name.to_string(), launch: launch.to_string(), ..Default::default() };
            let _ = (e.icon.set(icons.read(launch)), e.picture.set(large.read(launch)));
            Arc::new(e)
        }).collect();
        q.chars().for_each(|c| _ = s.typed(c));
        s
    }

    const SOME: [(&str, &str); 4] = [("Notepad", r"C:\Windows\System32\notepad.exe"), ("Narrator", r"C:\Windows\System32\narrator.exe"), ("Nén tệp", r"C:\Windows\explorer.exe"), ("Registry", r"C:\Windows\regedit.exe")];

    fn offers(s: &mut Start, of: &str) {
        let row = |glyph, text: &str, verb: &str| Item::Row(glyph, text.into(), Action::Verb(of.into(), verb.into()));
        let recent = (1..=5).map(|i| row("\u{E8A5}", &format!("Ghi chú {i}.txt"), "x")).collect();
        s.offer(of, [vec![row("\u{E7EF}", "Chạy với quyền quản trị", "runas"), row("\u{E838}", "Mở vị trí tệp", "x")], vec![Item::Row("\u{E718}", "Ghim vào Start".into(), Action::ToggleStartPin(of.into())), row("\u{E77A}", "Bỏ ghim khỏi thanh", "x")], recent, vec![row("\u{E74D}", "Gỡ cài đặt", "uninstall")]]);
    }

    #[test]
    fn what_is_offered_belongs_to_what_is_chosen() {
        let mut s = searching(&SOME, "n");
        let first = s.chosen.clone().unwrap().launch.clone();
        assert_eq!((s.chosen_at(), s.acts.len()), (Some(0), 1));
        offers(&mut s, "something else");
        assert_eq!(s.acts.len(), 1, "late news about another app");
        offers(&mut s, &first);
        assert!(s.acts.len() > 6 && s.places().last().unwrap().bottom <= SIDE.bottom, "all of it fits");
        // Right to what can be done, down, back.
        assert_eq!(s.step(Some(0), VK_RIGHT), Some(ACTS));
        assert_eq!((s.step(Some(ACTS), VK_DOWN), s.step(Some(ACTS), VK_UP)), (Some(ACTS + 1), Some(ACTS)));
        assert_eq!(s.step(Some(ACTS + 1), VK_LEFT), Some(0));
        assert!(matches!(s.click(ACTS + 3), Outcome::Ask(Action::ToggleStartPin(_))), "the panel stays");
        // Another one: nothing of the first may be left, least of all what removes it.
        assert_eq!(s.step(Some(0), VK_DOWN), Some(1));
        assert!(s.chosen.as_ref().unwrap().launch != first && s.acts.len() == 1);
        assert!(matches!(s.click(PICK), Outcome::Keep));
        assert_eq!(s.chosen.as_ref().unwrap().launch, first);
        // The mouse alone chooses nothing, and pressing opens at once.
        assert!(matches!(s.click(1), Outcome::Do(Action::Open(_))));
        assert_eq!((s.file(0), s.file(LARGE)), (None, None), "an app is not a file");
        s.lists.all.clear();
        assert_eq!((s.file(0), s.file(LARGE)), (Some(first.clone()), Some(first)));
        s.typed('\u{7f}');
        assert!(s.chosen.is_none() && s.acts.is_empty(), "no longer searching");
    }

    #[test]
    fn what_was_opened_comes_first() {
        let mut s = searching(&SOME, "n");
        let first = |s: &Start| s.chosen.as_ref().unwrap().name.clone();
        assert_eq!(first(&s), "Notepad");
        s.click(1);
        s.typed('\u{7f}');
        s.typed('n');
        assert_eq!(first(&s), "Narrator");
        // One from outside the Start menu as well.
        s.lists.others = vec![Arc::new(Entry { name: "Nen anh".into(), launch: r"C:\Tools\Nen\Nen anh.exe".into(), ..Default::default() })];
        s.typed('\u{7f}');
        "nen".chars().for_each(|c| _ = s.typed(c));
        assert_eq!(first(&s), "Nén tệp");
        let e = s.lists.others[0].clone();
        s.remember(&e);
        s.arrange();
        assert_eq!(entry_of(&s.pieces[0]).unwrap().name, "Nen anh");
        assert_eq!(s.pieces.iter().filter(|p| entry_of(p).is_some_and(|x| x.launch == e.launch)).count(), 1);
        s.typed('\u{7f}');
        "nt".chars().for_each(|c| _ = s.typed(c));
        assert_eq!(first(&s), "Nén tệp");
    }

    /// `cargo test picture_of_a_search -- --ignored`
    #[test]
    #[ignore]
    fn picture_of_a_search() {
        let mut s = searching(&SOME, "n");
        let of = s.chosen.clone().unwrap().launch.clone();
        offers(&mut s, &of);
        let file = |name: &str| (Arc::new(Entry { name: name.into(), launch: format!(r"C:\Users\An\Downloads\{name}"), ..Default::default() }), "Downloads".to_string());
        let mut out = Pieces(std::mem::take(&mut s.pieces), s.height);
        out.head("Ảnh và video", None);
        out.photos(["Nền.png", "Bản vẽ.psd", "Nhà mẫu.mp4", "n1.jpg"].map(|n| file(n).0).into());
        out.head("Tệp và thư mục", None);
        out.rows(vec![file("Nội dung.docx"), file("Ngân sách 2027.xlsx")]);
        (s.pieces, s.height) = (out.0, out.1);
        for (name, light) in [("search", false), ("search-light", true)] {
            // Those of the first picture are of no use to the second.
            (s.icons, s.photos) = Default::default();
            crate::render::ui::picture(&format!("target/test/{name}.png"), s.size(), 1.5, light, |ui| {
                ui.hover = Some(1);
                s.paint(ui);
            });
        }
    }
}
