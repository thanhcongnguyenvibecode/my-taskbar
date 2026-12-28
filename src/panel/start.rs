//! The Start panel, arranged like the one of Windows: search, pinned apps, recent files, all apps by group, the user
//! and power. Whatever the state, `arrange` lays everything out as `Piece`s; painting, clicks and arrows only use those.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::core::Interface;

use super::{Outcome, View};
use crate::bar::action::Action;
use crate::render::gpu;
use crate::render::ui::{Align, Font, Ui, rect};
use crate::system::find::{self, Finder, Found};
use crate::system::start::{self, Entry, GROUPS, Lists};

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
/// Pictures.
const TILE: (f32, f32) = (INNER / 6.0, 126.0);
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

enum Look {
    Title(String),
    Link(String),
    App(Arc<Entry>),
    Recent(Arc<Entry>, String),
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

pub struct Start {
    lists: Lists,
    query: String,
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
        let mut s = Start { lists: start::lists(), query: String::new(), finder: Finder::new(bar, px, photo), found: Found::default(), selected: false, all_pins: false, all_recent: false, listing: false, group: None, pieces: vec![], height: 0.0, top: 0.0, turned: None, icons: Default::default(), photos: Default::default() };
        s.arrange();
        s
    }

    fn arrange(&mut self) {
        let mut out = Pieces(vec![], 0.0);
        let l = &self.lists;
        let q = self.query.trim();
        let recent = |(e, at): &(Arc<Entry>, Option<std::time::SystemTime>)| (e.clone(), at.map_or("Mới thêm".into(), |t| start::ago(t.elapsed().unwrap_or_default())));
        if !q.is_empty() {
            let mut found: Vec<_> = l.all.iter().filter_map(|e| Some((start::rank(&e.name, q)?, e))).collect();
            found.sort_by_key(|f| f.0);
            out.apps(found.into_iter().map(|f| f.1));
            // Below the apps, however well they match: many are installers and tools.
            let mut others: Vec<_> = l.others.iter().filter_map(|e| Some((start::rank(&e.name, q)?, e))).collect();
            others.sort_by_key(|f| f.0);
            let folder = |e: &Entry| Path::new(&e.launch).parent().map(|p| p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()).unwrap_or_default();
            if !others.is_empty() {
                out.head("Chương trình khác", None);
                out.recent(others.into_iter().take(OTHERS).map(|(_, e)| (e.clone(), folder(e))).collect());
            }
            // Files used lately are known at once. The rest comes from the index a moment later, below them, so that nothing
            // moves away from under the mouse. Until then what was found for the letters before is narrowed down.
            let mut had: HashSet<&str> = l.others.iter().map(|e| e.launch.as_str()).collect();
            let mut files: Vec<_> = l.recent.iter().filter(|r| r.1.is_some() && start::rank(&r.0.name, q).is_some() && had.insert(&r.0.launch)).map(recent).collect();
            files.extend(self.found.files.iter().filter(|e| start::rank(&e.name, q).is_some() && had.insert(&e.launch)).map(|e| (e.clone(), folder(e))));
            let (photos, files): (Vec<_>, Vec<_>) = files.into_iter().partition(|f| find::is_picture(&f.0.launch));
            let photos: Vec<_> = photos.into_iter().map(|p| p.0).take(find::PICTURES).collect();
            self.photos.borrow_mut().retain(|path, _| photos.iter().any(|p| p.launch == *path));
            if photos.iter().any(|p| p.picture.get().is_none()) {
                self.finder.show(photos.clone());
            }
            if !photos.is_empty() {
                out.head("Ảnh và video", None);
                out.photos(photos);
            }
            if !files.is_empty() {
                out.head("Tệp và thư mục", None);
                out.recent(files);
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

    fn photos(&mut self, all: Vec<Arc<Entry>>) {
        let (n, (w, h)) = (all.len(), TILE);
        let across = (INNER / w) as usize;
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
                if p.to.is_some() {
                    // Only the part in sight can be pressed; the light is cut off by the clip anyway.
                    ui.button(at, i as u32, 12.0);
                    if let Some(hit) = ui.hits.last_mut() {
                        (hit.0.top, hit.0.bottom) = (at.top.max(TOP), at.bottom.min(TOP + BODY));
                    }
                }
                self.draw(ui, p, at);
            }
        });
        if self.last_top() > 0.0 {
            ui.ink(0.3);
            ui.fill(rect(W - 11.0, TOP + top / self.height * BODY, 3.0, BODY / self.height * BODY), 1.5);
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
            _ => self.pieces.get(id as usize).and_then(|p| p.to.clone()),
        };
        match to {
            Some(To::Open(e)) => return Outcome::Do(Action::Open(e.launch.clone())),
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

    fn menu(&self, id: u32) -> Option<Action> {
        let Some(To::Open(e)) = self.pieces.get(id as usize)?.to.clone() else { return None };
        let app = self.lists.all.iter().any(|a| a.launch == e.launch);
        Some(if app { Action::AppMenu(e.launch.clone()) } else { Action::FileMenu(e.launch.clone()) })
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
        self.arrange();
        true
    }

    fn step(&mut self, from: Option<u32>, k: VIRTUAL_KEY) -> Option<u32> {
        if !matches!(k, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) {
            return None;
        }
        self.selected = false;
        let all = || self.pieces.iter().enumerate().filter(|(_, p)| p.to.is_some()).map(|(i, p)| (i as u32, p.r));
        let to = match from.and_then(|i| self.pieces.get(i as usize)) {
            Some(p) => neighbour(p.r, all(), k).or(from)?,
            None => all().find(|(_, r)| r.top >= self.top)?.0,
        };
        let r = self.pieces[to as usize].r;
        // With the title above it, when there is one.
        let least = r.bottom + 8.0 - BODY;
        self.scroll(self.top.clamp(least, (r.top - HEAD).max(least)));
        Some(to)
    }

    fn wheel(&mut self, up: bool) {
        self.scroll(self.top + if up { -ROW } else { ROW });
    }

    fn refresh(&mut self) {
        (self.lists, self.found) = (start::lists(), find::found());
        self.arrange();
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
}
