//! What was copied lately, to be pasted again: Windows+V.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::core::Interface;

use super::{Field, Outcome, SEARCH, View};
use crate::bar::action::Action;
use crate::render::gpu;
use crate::render::ui::{Align, Font, RED, Ui, rect};
use crate::system::clips::{self, Board, Clip, Kind, Reader};
use crate::system::insert::What;
use crate::system::start::{ago, rank};

const W: f32 = 372.0;
const H: f32 = 500.0;
const PAD: f32 = 16.0;
const INNER: f32 = W - 2.0 * PAD;
/// The list is between these.
const TOP: f32 = 106.0;
const END: f32 = H - 54.0;
const GAP: f32 = 6.0;
/// The most a picture takes up, dip.
const PICTURE: (f32, f32) = (INNER - 60.0, 84.0);

/// Ids below are clips, by their place in `shown`.
const REMOVE: u32 = 1000;
const CLEAR: u32 = 2000;
const EMOJI: u32 = 2001;
const WINDOWS: u32 = 2002;
const TURN_ON: u32 = 2003;

pub struct Clips {
    _reader: Reader,
    board: Board,
    query: Field,
    /// Those that answer to `query`.
    shown: Vec<Arc<Clip>>,
    top: f32,
    /// The button that clears all was pressed once.
    sure: bool,
    /// By the address of the clip.
    pictures: RefCell<HashMap<usize, ID2D1Bitmap>>,
}

fn key(c: &Arc<Clip>) -> usize {
    Arc::as_ptr(c) as usize
}

fn height(c: &Clip) -> f32 {
    match &c.kind {
        Kind::Picture(_) => PICTURE.1 + 36.0,
        // One line or two.
        Kind::Text(t) | Kind::Files(t) => if t.chars().count() > 44 || t.contains('\n') { 68.0 } else { 52.0 },
    }
}

impl Clips {
    /// `s`: pixels per dip.
    pub fn new(bar: HWND, s: f32) -> Clips {
        let px = |v: f32| (v * s) as u32;
        Clips { _reader: Reader::start(bar, (px(PICTURE.0), px(PICTURE.1))), board: Board::default(), query: Field::default(), shown: vec![], top: 0.0, sure: false, pictures: Default::default() }
    }

    fn arrange(&mut self) {
        let q = self.query.text.trim();
        let fits = |c: &Clip| match &c.kind {
            Kind::Text(t) | Kind::Files(t) => rank(t, q).is_some(),
            Kind::Picture(_) => rank("ảnh hình", q).is_some(),
        };
        self.shown = self.board.clips.iter().filter(|c| q.is_empty() || fits(c)).cloned().collect();
        self.pictures.borrow_mut().retain(|k, _| self.board.clips.iter().any(|c| key(c) == *k));
        self.top = self.top.min(self.last_top());
    }

    /// Where clip `i` is, before scrolling.
    fn place(&self, i: usize) -> D2D_RECT_F {
        let y: f32 = self.shown[..i].iter().map(|c| height(c) + GAP).sum();
        rect(PAD, TOP + y, INNER, height(&self.shown[i]))
    }

    fn last_top(&self) -> f32 {
        let long: f32 = self.shown.iter().map(|c| height(c) + GAP).sum();
        (long - GAP - (END - TOP)).max(0.0)
    }

    fn picture(&self, ui: &Ui, c: &Arc<Clip>) -> Option<ID2D1Bitmap> {
        let Kind::Picture(p) = &c.kind else { return None };
        let i = p.get()?.as_ref()?;
        let mut all = self.pictures.borrow_mut();
        if !all.contains_key(&key(c)) {
            all.insert(key(c), gpu::bitmap(ui.c, i.w, i.h, &i.px).ok()?.cast().ok()?);
        }
        all.get(&key(c)).cloned()
    }

    fn paint_clip(&self, ui: &mut Ui, i: usize, r: D2D_RECT_F) {
        let (c, id) = (&self.shown[i], i as u32);
        ui.card(r, 14.0);
        ui.button(r, id, 14.0);
        let (x, w) = (r.left + 14.0, INNER - 54.0);
        let note = match &c.kind {
            Kind::Text(t) => {
                ui.lines(t, rect(x, r.top + 8.0, w, height(c) - 32.0));
                ""
            }
            Kind::Files(t) => {
                ui.lines(t, rect(x, r.top + 8.0, w, height(c) - 32.0));
                "Tệp · "
            }
            Kind::Picture(p) => {
                match self.picture(ui, c) {
                    Some(b) => {
                        let size = unsafe { b.GetSize() };
                        let k = (PICTURE.0 / size.width).min(PICTURE.1 / size.height).min(1.0);
                        ui.photo(&b, rect(x, r.top + 10.0, size.width * k, size.height * k), 6.0);
                    }
                    None => {
                        ui.ink(0.6);
                        ui.text(if p.get().is_some() { "Không xem trước được" } else { "" }, Font::Body, Align::Left, rect(x, r.top + 10.0, w, PICTURE.1));
                    }
                }
                "Ảnh · "
            }
        };
        ui.ink(0.55);
        let when = c.at.and_then(|t| t.elapsed().ok()).map(ago).unwrap_or_default();
        ui.text(&format!("{note}{when}"), Font::Small, Align::Left, rect(x, r.bottom - 22.0, w, 16.0));
        // Only next to the mouse, or to where the arrows are.
        let bin = rect(r.right - 36.0, r.top + 8.0, 28.0, 28.0);
        let lit = ui.hover == Some(REMOVE + id);
        if lit || ui.hover == Some(id) {
            ui.button(bin, REMOVE + id, 14.0);
            if lit {
                ui.color(RED, 1.0);
            }
            ui.text("\u{E74D}", Font::SmallGlyph, Align::Center, bin);
        }
    }
}

impl View for Clips {
    fn size(&self) -> (f32, f32) {
        (W, H)
    }

    fn radius(&self) -> f32 {
        26.0
    }

    fn paint(&self, ui: &mut Ui) {
        ui.ink(0.95);
        ui.text("Clipboard", Font::Title, Align::Left, rect(PAD + 4.0, 14.0, 200.0, 32.0));
        if !self.board.clips.is_empty() {
            let r = rect(W - PAD - 104.0, 15.0, 104.0, 30.0);
            ui.button(r, CLEAR, 15.0);
            if self.sure {
                ui.color(RED, 1.0);
            }
            ui.text(if self.sure { "Xóa hết thật?" } else { "Xóa tất cả" }, Font::Body, Align::Center, r);
        }
        self.query.paint(ui, rect(PAD, 56.0, INNER, 38.0), "Tìm trong những gì đã sao chép");

        let middle = rect(PAD + 20.0, TOP + 100.0, INNER - 40.0, 40.0);
        ui.ink(0.6);
        if self.board.known && !self.board.on {
            ui.label("Windows đang không giữ lịch sử clipboard. Bật nó lên thì những gì bạn sao chép sẽ hiện ở đây.", middle);
            let b = rect(PAD + 70.0, TOP + 152.0, INNER - 140.0, 36.0);
            ui.card(b, 18.0);
            ui.button(b, TURN_ON, 18.0);
            ui.text("Mở cài đặt clipboard", Font::Body, Align::Center, b);
        } else if self.board.known && self.shown.is_empty() {
            ui.text(if self.query.text.is_empty() { "Chưa sao chép gì" } else { "Không tìm thấy" }, Font::Body, Align::Center, middle);
        }
        let first = ui.hits.len();
        if self.board.on {
            ui.clip(rect(0.0, TOP, W, END - TOP), |ui| {
                for i in 0..self.shown.len() {
                    let r = self.place(i);
                    let r = D2D_RECT_F { top: r.top - self.top, bottom: r.bottom - self.top, ..r };
                    if r.bottom > TOP && r.top < END {
                        self.paint_clip(ui, i, r);
                    }
                }
            });
            // What is scrolled out of sight cannot be pressed.
            for (r, _) in &mut ui.hits[first..] {
                (r.top, r.bottom) = (r.top.max(TOP), r.bottom.min(END));
            }
        }
        for (i, (id, name)) in [(EMOJI, "Emoji và ký hiệu"), (WINDOWS, "Bảng của Windows")].into_iter().enumerate() {
            let r = rect(PAD + i as f32 * (INNER / 2.0 + 3.0), H - 44.0, INNER / 2.0 - 3.0, 32.0);
            ui.button(r, id, 16.0);
            ui.text(name, Font::Body, Align::Center, r);
        }
    }

    fn click(&mut self, id: u32) -> Outcome {
        let sure = std::mem::take(&mut self.sure);
        Outcome::Do(match id {
            CLEAR if sure => {
                clips::clear();
                self.board.clips.clear();
                self.arrange();
                return Outcome::Keep;
            }
            CLEAR => {
                self.sure = true;
                return Outcome::Keep;
            }
            EMOJI => Action::Emoji,
            // It has the pins, which Windows tells nobody about.
            WINDOWS => Action::Insert(What::Windows(VK_V)),
            TURN_ON => Action::Open("ms-settings:clipboard".into()),
            REMOVE..CLEAR => {
                if let Some(c) = self.shown.get((id - REMOVE) as usize).cloned() {
                    clips::remove(&c);
                    self.board.clips.retain(|o| !Arc::ptr_eq(o, &c));
                    self.arrange();
                }
                return Outcome::Keep;
            }
            _ => match self.shown.get(id as usize) {
                Some(c) => Action::Insert(What::Clip(c.item.clone())),
                None => return Outcome::Keep,
            },
        })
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
        let last = self.shown.len().checked_sub(1)?;
        let to = match (from.map(|f| f as usize), k) {
            (Some(f), VK_DOWN) if f <= last => (f + 1).min(last),
            (Some(f), VK_UP) if f <= last => f.saturating_sub(1),
            (None, VK_DOWN | VK_UP) => 0,
            _ => return None,
        };
        let r = self.place(to);
        self.top = self.top.clamp((r.bottom - END).max(0.0), (r.top - TOP).max(0.0));
        Some(to as u32)
    }

    /// What was copied last.
    fn first(&self) -> Option<u32> {
        Some(0)
    }

    fn wheel(&mut self, up: bool) {
        self.top = (self.top + if up { -74.0 } else { 74.0 }).clamp(0.0, self.last_top());
    }

    fn refresh(&mut self) {
        self.board = clips::board();
        self.arrange();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;
    use std::time::{Duration, SystemTime};
    use windows::Win32::System::Com::*;

    fn some() -> Clips {
        let item = || unsafe { std::mem::transmute_copy(&std::mem::ManuallyDrop::new(windows::Foundation::PropertyValue::CreateInt32(1).unwrap())) };
        let mut c = Clips::new(HWND::default(), 1.0);
        let text = |t: &str| Kind::Text(t.into());
        let photo = OnceLock::new();
        let _ = photo.set(Some(crate::system::tray::Image { w: 160, h: 80, px: [200, 120, 60, 255].repeat(160 * 80) }));
        let all = [text("0912 345 678"), Kind::Picture(photo), text("Căn hộ hai phòng ngủ, 68 m², ban công hướng Đông Nam, bàn giao quý III.\nLiên hệ để xem nhà mẫu."), Kind::Files("Bảng giá.xlsx, Mặt bằng.pdf".into()), text("https://example.com"), text("Cảm ơn anh chị"), text("Báo cáo tuần"), text("Hà Nội")];
        c.board = Board { clips: all.into_iter().enumerate().map(|(i, kind)| Arc::new(Clip { item: item(), kind, at: Some(SystemTime::now() - Duration::from_secs(400 * i as u64)) })).collect(), known: true, on: true };
        c.arrange();
        c
    }

    #[test]
    fn searching_and_walking() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mut c = some();
        "bao".chars().for_each(|x| assert!(c.typed(x)));
        assert_eq!(c.shown.len(), 1);
        assert!(matches!(c.click(0), Outcome::Do(Action::Insert(What::Clip(_)))));
        c.typed('\u{7f}');
        assert_eq!(c.shown.len(), 8);
        // Down to the last one, which comes in sight, and no further.
        let mut at = None;
        (0..20).for_each(|_| at = c.step(at, VK_DOWN));
        assert_eq!((at, c.top), (Some(7), c.last_top()));
        (0..20).for_each(|_| at = c.step(at, VK_UP));
        assert_eq!((at, c.top), (Some(0), 0.0));
        // Asked once more before all is gone.
        assert!(matches!(c.click(CLEAR), Outcome::Keep) && c.sure && c.shown.len() == 8);
    }

    /// `cargo test picture_of_clips -- --ignored`
    #[test]
    #[ignore]
    fn picture_of_clips() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        for (name, light) in [("clips", false), ("clips-light", true)] {
            let c = some();
            crate::render::ui::picture(&format!("target/test/{name}.png"), c.size(), 1.5, light, |ui| {
                ui.hover = Some(2);
                c.paint(ui);
            });
        }
    }
}
