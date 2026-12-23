//! Context menus.

use super::{Outcome, View};
use crate::bar::action::Action;
use crate::render::ui::{Align, BLUE, Font, Ui, rect};
use crate::update;

pub const W: f32 = 268.0;
const PAD: f32 = 7.0;
const ROW: f32 = 33.0;
const LINE: f32 = 11.0;

pub enum Item {
    Line,
    /// Glyph (or empty), text, action.
    Row(&'static str, String, Action),
    /// Version and updates: its text follows the updater while the menu is open.
    Update,
}

pub struct Menu(pub Vec<Item>);

impl View for Menu {
    fn size(&self) -> (f32, f32) {
        (W, 2.0 * PAD + self.0.iter().map(|i| if matches!(i, Item::Line) { LINE } else { ROW }).sum::<f32>())
    }

    fn paint(&self, ui: &mut Ui) {
        let mut y = PAD;
        for (id, item) in self.0.iter().enumerate() {
            let (glyph, text) = match item {
                Item::Line => {
                    ui.ink(0.12);
                    ui.fill(rect(PAD + 8.0, y + LINE / 2.0, W - 2.0 * PAD - 16.0, 1.0), 0.0);
                    y += LINE;
                    continue;
                }
                Item::Row(g, t, _) => (*g, t.clone()),
                Item::Update => ("\u{E895}", update::label()),
            };
            ui.button(rect(PAD, y, W - 2.0 * PAD, ROW), id as u32, 11.0);
            if matches!(item, Item::Update) && update::available() {
                ui.color(BLUE, 1.0);
            }
            ui.text(glyph, Font::Glyph, Align::Center, rect(PAD + 6.0, y, 28.0, ROW));
            ui.ink(0.95);
            ui.text(&text, Font::Body, Align::Left, rect(PAD + 42.0, y, W - 2.0 * PAD - 52.0, ROW));
            y += ROW;
        }
    }

    fn click(&mut self, id: u32) -> Outcome {
        match self.0.get(id as usize) {
            Some(Item::Row(_, _, a)) => Outcome::Do(a.clone()),
            Some(Item::Update) => {
                update::advance();
                Outcome::Keep
            }
            _ => Outcome::Keep,
        }
    }
}
