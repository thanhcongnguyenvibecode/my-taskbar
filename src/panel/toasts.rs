//! Notifications: one card each, below one another.

use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;

use super::{Outcome, View};
use crate::bar::action::Action;
use crate::render::ui::{Align, Font, Fonts, Ui, rect, text_height};
use crate::system::toasts::{Press, Toast};

const W: f32 = 364.0;
const PAD: f32 = 14.0;
const ICON: f32 = 38.0;
const TEXT_X: f32 = PAD + ICON + 12.0;
const TEXT_W: f32 = W - TEXT_X - PAD;
const VERB_H: f32 = 30.0;
/// Room for three lines; the rest ends in an ellipsis.
const BODY_MAX: f32 = 54.0;

struct Card {
    toast: Toast,
    icon: Option<ID2D1Bitmap>,
    photo: Option<ID2D1Bitmap>,
    /// Height of the photo above the text, with the gap below it.
    above: f32,
    body: f32,
    height: f32,
}

pub struct Toasts {
    cards: Vec<Card>,
    dw: IDWriteFactory,
}

// Ids: card * 16 + part.
const OPEN: u32 = 0;
const CLOSE: u32 = 1;
const VERB: u32 = 2;
const MAX_VERBS: usize = 3;

impl Toasts {
    pub fn new(toasts: Vec<(Toast, Option<ID2D1Bitmap>, Option<ID2D1Bitmap>)>, dw: &IDWriteFactory, fonts: &Fonts) -> Toasts {
        let cards = toasts
            .into_iter()
            .map(|(toast, icon, photo)| {
                let above = photo.as_ref().map_or(0.0, |p| unsafe { p.GetSize() }.height * (W - 2.0 * PAD) / unsafe { p.GetSize() }.width + 10.0);
                let body = if toast.body.is_empty() { 0.0 } else { text_height(dw, fonts, &toast.body, Font::Body, TEXT_W, BODY_MAX) };
                let verbs = if toast.verbs.is_empty() { 0.0 } else { VERB_H + 10.0 };
                Card { height: above + (PAD + 36.0 + body).max(PAD + ICON) + verbs + PAD, toast, icon, photo, above, body }
            })
            .collect();
        Toasts { cards, dw: dw.clone() }
    }
}

impl View for Toasts {
    fn size(&self) -> (f32, f32) {
        (W, self.cards.iter().map(|c| c.height).sum())
    }

    fn radius(&self) -> f32 {
        24.0
    }

    fn paint(&self, ui: &mut Ui) {
        let mut y = 0.0;
        for (i, c) in self.cards.iter().enumerate() {
            let id = i as u32 * 16;
            let t = &c.toast;
            if i > 0 {
                ui.ink(0.12);
                ui.fill(rect(PAD, y, W - 2.0 * PAD, 1.0), 0.0);
            }
            // The whole card opens it. No highlight: it would flood the glass.
            ui.hits.push((rect(0.0, y, W, c.height), id + OPEN));
            if let Some(p) = &c.photo {
                ui.photo(p, rect(PAD, y + PAD, W - 2.0 * PAD, c.above - 10.0), 12.0);
            }
            let end = y + c.height;
            y += c.above;
            let icon = rect(PAD, y + PAD, ICON, ICON);
            match &c.icon {
                Some(b) => ui.image(b, icon),
                None => {
                    ui.card(icon, 11.0);
                    ui.ink(0.95);
                    ui.text("\u{EA8F}", Font::Glyph, Align::Center, icon);
                }
            }
            ui.ink(0.6);
            ui.text(&t.app, Font::Small, Align::Left, rect(TEXT_X, y + PAD - 2.0, TEXT_W - 30.0, 16.0));
            let (title, body) = if t.title.is_empty() { (&t.body, None) } else { (&t.title, Some(&t.body)) };
            ui.ink(0.95);
            ui.text(title, Font::Bold, Align::Left, rect(TEXT_X, y + PAD + 14.0, TEXT_W, 19.0));
            if let Some(body) = body {
                ui.ink(0.85);
                ui.paragraph(&self.dw, body, Font::Body, rect(TEXT_X, y + PAD + 34.0, TEXT_W, c.body));
            }
            let close = rect(W - PAD - 20.0, y + 8.0, 24.0, 24.0);
            ui.button(close, id + CLOSE, 12.0);
            ui.ink(0.7);
            ui.text("\u{E711}", Font::SmallGlyph, Align::Center, close);
            let n = t.verbs.len().min(MAX_VERBS);
            let w = (W - 2.0 * PAD - 8.0 * (n.max(1) - 1) as f32) / n.max(1) as f32;
            for (k, verb) in t.verbs.iter().take(n).enumerate() {
                let r = rect(PAD + k as f32 * (w + 8.0), end - PAD - VERB_H, w, VERB_H);
                ui.card(r, VERB_H / 2.0);
                ui.button(r, id + VERB + k as u32, VERB_H / 2.0);
                ui.text(verb, Font::Body, Align::Center, rect(r.left + 8.0, r.top, w - 16.0, VERB_H));
            }
            y = end;
        }
    }

    fn click(&mut self, id: u32) -> Outcome {
        if let Some(c) = self.cards.get(id as usize / 16) {
            c.toast.press(match id % 16 {
                OPEN => Press::Open,
                CLOSE => Press::Dismiss,
                n => Press::Verb((n - VERB) as usize),
            });
            // Whatever was done with it, the user knows about it now.
            return Outcome::Ask(Action::Seen(c.toast.id.clone()));
        }
        Outcome::Keep
    }
}
