//! The windows of an app, live, above its icon. The pictures are Windows' own thumbnails, put there by the compositor: they
//! cost no memory here. They lie below what is drawn, which leaves a hole for each.

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use super::{Outcome, View};
use crate::bar::action::Action;
use crate::render::ui::{Align, Font, Ui, rect};

const PAD: f32 = 8.0;
/// Around the picture, inside its card.
const RIM: f32 = 7.0;
const HEAD: f32 = 30.0;
const HIGH: f32 = 132.0;
/// Width of a picture, for windows of any shape.
const WIDE: std::ops::RangeInclusive<f32> = 110.0..=236.0;
/// With many windows pictures get smaller, but no more than this. What does not fit then is left out.
const LEAST: f32 = 0.55;

struct Card {
    window: HWND,
    title: String,
    /// Width by height of the window.
    shape: f32,
    /// Width there is for its picture.
    w: f32,
}

pub struct Preview {
    cards: Vec<Card>,
    high: f32,
}

impl Preview {
    /// `windows`: with title and width by height. `room`: how wide it may get, dip.
    pub fn new(windows: Vec<(HWND, String, f32)>, room: f32) -> Preview {
        let mut widths: Vec<f32> = windows.iter().map(|w| (w.2 * HIGH).clamp(*WIDE.start(), *WIDE.end())).collect();
        let k = fit(&mut widths, room - 2.0 * PAD);
        let cards = windows.into_iter().zip(widths).map(|((window, title, shape), w)| Card { window, title, shape, w }).collect();
        Preview { cards, high: HIGH * k }
    }

    /// Every card with its place.
    fn places(&self) -> impl Iterator<Item = (&Card, D2D_RECT_F)> {
        let mut x = PAD;
        self.cards.iter().map(move |c| {
            let r = rect(x, PAD, c.w + 2.0 * RIM, HEAD + self.high + RIM);
            x = r.right;
            (c, r)
        })
    }
}

/// Make pictures of these widths fit side by side: smaller, then fewer. Returns how much smaller.
fn fit(widths: &mut Vec<f32>, room: f32) -> f32 {
    let rims = |n: usize| n as f32 * 2.0 * RIM;
    let k = ((room - rims(widths.len())) / widths.iter().sum::<f32>()).clamp(LEAST, 1.0);
    widths.iter_mut().for_each(|w| *w *= k);
    while widths.len() > 1 && widths.iter().sum::<f32>() + rims(widths.len()) > room {
        widths.pop();
    }
    k
}

/// Where the picture of a window of this shape goes on its `card`. No larger: next to it one would see right through.
fn picture(card: &D2D_RECT_F, shape: f32) -> D2D_RECT_F {
    let (w, h) = (card.right - card.left - 2.0 * RIM, card.bottom - card.top - HEAD - RIM);
    let (pw, ph) = if shape * h > w { (w, w / shape) } else { (shape * h, h) };
    rect(card.left + RIM + (w - pw) / 2.0, card.top + HEAD + (h - ph) / 2.0, pw, ph)
}

// Ids: card * 2, and one more for its cross.
impl View for Preview {
    fn size(&self) -> (f32, f32) {
        (2.0 * PAD + self.cards.iter().map(|c| c.w + 2.0 * RIM).sum::<f32>(), 2.0 * PAD + HEAD + self.high + RIM)
    }

    fn paint(&self, ui: &mut Ui) {
        for (i, (c, r)) in self.places().enumerate() {
            let id = i as u32 * 2;
            let lit = ui.hover.is_some_and(|h| h / 2 == i as u32);
            ui.hits.push((r, id));
            if lit {
                ui.ink(0.13);
                ui.fill(r, 13.0);
            }
            ui.ink(0.95);
            let room = r.right - r.left - 2.0 * RIM - if lit { 26.0 } else { 4.0 };
            ui.text(&c.title, Font::Small, Align::Left, rect(r.left + RIM + 3.0, r.top + 2.0, room, HEAD - 3.0));
            if lit {
                let cross = rect(r.right - RIM - 22.0, r.top + 4.0, 22.0, 22.0);
                ui.button(cross, id + 1, 8.0);
                ui.text("\u{E711}", Font::SmallGlyph, Align::Center, cross);
            }
            ui.hole(picture(&r, c.shape), 8.0);
        }
    }

    fn thumbs(&self) -> Vec<(HWND, D2D_RECT_F)> {
        self.places().map(|(c, r)| (c.window, picture(&r, c.shape))).collect()
    }

    fn click(&mut self, id: u32) -> Outcome {
        match self.cards.get(id as usize / 2) {
            Some(c) if id % 2 == 0 => Outcome::Do(Action::Raise(c.window)),
            // It stays for the others; the bar notices when the window is gone.
            Some(c) => Outcome::Ask(Action::CloseWindow(c.window)),
            None => Outcome::Keep,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_keep_the_shape_of_the_window() {
        let card = rect(0.0, 0.0, 200.0 + 2.0 * RIM, HEAD + 100.0 + RIM);
        let size = |shape| {
            let r = picture(&card, shape);
            assert!(((r.left + r.right) / 2.0 - card.right / 2.0).abs() < 0.01, "in the middle");
            ((r.right - r.left).round(), (r.bottom - r.top).round())
        };
        assert_eq!((size(2.0), size(0.5), size(4.0)), ((200.0, 100.0), (50.0, 100.0), (200.0, 50.0)));
    }

    #[test]
    fn many_windows_get_smaller_then_fewer() {
        let mut few = vec![200.0; 2];
        assert_eq!((fit(&mut few, 1000.0), few.len()), (1.0, 2));
        let mut some = vec![200.0; 6];
        let k = fit(&mut some, 1000.0);
        assert!(k < 1.0 && k > LEAST && some.len() == 6);
        assert!((some.iter().sum::<f32>() + 12.0 * RIM - 1000.0).abs() < 0.1, "fills the room");
        let mut many = vec![200.0; 30];
        assert_eq!(fit(&mut many, 1000.0), LEAST);
        assert!(many.len() > 5 && many.iter().sum::<f32>() + many.len() as f32 * 2.0 * RIM <= 1000.0);
    }
}
