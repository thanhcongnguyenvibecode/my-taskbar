//! Drawing the bar's contents over its glass, in px.

use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::System::SystemInformation::GetLocalTime;

use super::Bar;
use super::layout::*;
use crate::panel::control::battery_glyph;
use crate::render::ui::{Align, BLUE, Font, ORANGE, RED, Ui, rect, text_width};
use crate::system::apps::Icon;
use crate::system::controls::power;
use crate::update;

impl Bar {
    pub(super) fn paint(&self, ui: &Ui) {
        let s = self.s;
        let (top, mid) = (ABOVE * s, (ABOVE + BAR / 2.0) * s);
        for slot in &self.shown {
            let x0 = self.left + slot.x;
            let cx = x0 + slot.w / 2.0;
            let cell = rect(x0, top, slot.w, BAR * s);
            let half = slot.w * ICON / CELL / 2.0;
            let base = icon_base(s);

            // The small buttons: a glow behind, and what is on them swells a little.
            let heat = if self.hot == Some(slot.kind) { self.heat } else { 0.0 };
            if heat > 0.0 {
                ui.ink(0.17 * heat);
                ui.fill(rect(x0 + 1.0 * s, mid - 16.0 * s, slot.w - 2.0 * s, 32.0 * s), 9.0 * s);
            }
            match slot.kind {
                Kind::Start => {
                    ui.ink(0.95);
                    let (near, far) = (half * 0.06, half * 0.68);
                    for (dx, dy) in [(-far, -far), (near, -far), (-far, near), (near, near)] {
                        ui.fill(rect(cx + dx, base - half + dy, far - near, far - near), half * 0.12);
                    }
                }
                // The one in the hand goes over all others.
                Kind::App(i) if self.carried() == Some(i) => {}
                Kind::App(i) => self.paint_app(ui, i, cx + self.apps.get(i).map_or(0.0, |a| a.shift), half, base),
                Kind::Sep => {
                    ui.ink(0.22);
                    ui.fill(rect(cx - 0.5 * s, top + 11.0 * s, s, (BAR - 22.0) * s), 0.0);
                }
                Kind::Chevron => {
                    ui.ink(0.8 + 0.2 * heat);
                    ui.text("\u{E70E}", if heat > 0.0 { Font::Glyph } else { Font::SmallGlyph }, Align::Center, cell);
                }
                Kind::Tray(i) => {
                    if let Some((_, Some(b))) = self.tray.get(i) {
                        let side = (TRAY_ICON * (1.0 + 0.2 * heat) * s).round();
                        ui.image(b, rect((cx - side / 2.0).round(), (mid - side / 2.0).round(), side, side));
                    }
                }
                Kind::Status => {
                    let side = 21.0 * (1.0 + 0.08 * heat) * s;
                    let at = x0 + SPEAKER / 2.0 * s;
                    ui.speaker(rect(at - side / 2.0, mid - side / 2.0, side, side), self.speaker.as_ref().and_then(|v| v.now()));
                    if let Some((percent, plugged)) = power() {
                        let (x, w) = (x0 + (SPEAKER - 4.0) * s, BATTERY * s);
                        ui.ink(0.95);
                        ui.text(&battery_glyph(percent, plugged).to_string(), Font::Glyph, Align::Center, rect(x, top + 5.0 * s, w, 20.0 * s));
                        ui.text(&format!("{percent}%"), Font::Small, Align::Center, rect(x, top + 23.0 * s, w, 15.0 * s));
                    }
                }
                Kind::Clock => {
                    let t = unsafe { GetLocalTime() };
                    ui.ink(0.95);
                    ui.text(&format!("{:02}:{:02}", t.wHour, t.wMinute), Font::Bold, Align::Center, rect(x0, top + 6.0 * s, slot.w, 18.0 * s));
                    ui.ink(0.75);
                    ui.text(&format!("{:02}/{:02}/{}", t.wDay, t.wMonth, t.wYear), Font::Small, Align::Center, rect(x0, top + 23.0 * s, slot.w, 15.0 * s));
                    if update::available() {
                        ui.color(BLUE, 1.0);
                        ui.fill(rect(x0 + slot.w - 9.0 * s, top + 8.0 * s, 6.0 * s, 6.0 * s), 3.0 * s);
                    }
                }
            }
        }
        if let (Some(i), Some(c)) = (self.carried(), &self.carry) {
            self.paint_app(ui, i, self.left + c.at, ICON * 0.56 * s, icon_base(s) - 1.0 * s);
        }
        if let (Some((_, label)), Some(r)) = (&self.tip, self.tip_rect()) {
            ui.ink(0.95);
            ui.text(label, Font::Small, Align::Center, rect(r.left + 8.0 * s, r.top - 0.5 * s, r.right - r.left - 16.0 * s, r.bottom - r.top));
        }
    }

    fn paint_app(&self, ui: &Ui, i: usize, cx: f32, half: f32, base: f32) {
        let s = self.s;
        let Some(a) = self.apps.get(i) else { return };
        let hop = a.bounce.map_or(0.0, |b| (b.elapsed().as_secs_f32() / 0.45 * std::f32::consts::PI).sin().abs() * 11.0 * s);
        let (mut x, mut y, mut side) = (cx - half, base - 2.0 * half - hop, 2.0 * half);
        if self.amount == 0.0 {
            // On whole pixels edges stay crisp; while moving that would make icons jitter.
            (x, y, side) = (x.round(), y.round(), side.round());
        }
        match &a.icon {
            Icon::Known(Some(b)) => ui.image(b, rect(x, y, side, side)),
            Icon::Unknown | Icon::Asked(_) => {}
            Icon::Known(None) => {
                ui.ink(0.25);
                ui.fill(rect(x, y, side, side), half * 0.4);
            }
        }
        if self.unread.contains(&a.id) {
            let r = side * 0.145;
            let (dx, dy) = (x + side - r * 0.8, y + r * 0.8);
            // The rim keeps it apart from an icon that is red itself.
            ui.color([1.0; 3], 0.9);
            ui.fill(rect(dx - r - 1.1 * s, dy - r - 1.1 * s, 2.0 * r + 2.2 * s, 2.0 * r + 2.2 * s), r + 1.1 * s);
            ui.color(RED, 1.0);
            ui.fill(rect(dx - r, dy - r, 2.0 * r, 2.0 * r), r);
        }
        if !a.windows.is_empty() {
            let active = a.windows.contains(&self.foreground);
            if a.windows.iter().any(|h| self.flashing.contains(&(h.0 as isize))) {
                ui.color(ORANGE, 1.0);
            } else {
                ui.ink(if active { 0.95 } else { 0.55 });
            }
            let w = if active { 5.0 } else { 1.7 } * s;
            ui.fill(rect(cx - w, (ABOVE + BAR - 5.6) * s, 2.0 * w, 3.2 * s), 1.6 * s);
        }
    }

    /// The label over the slot under the mouse, a small piece of glass of its own.
    pub(super) fn tip_rect(&self) -> Option<D2D_RECT_F> {
        let s = self.s;
        let (kind, label) = self.tip.as_ref()?;
        let slot = self.shown.iter().find(|x| x.kind == *kind)?;
        let w = (text_width(&self.dw, self.fonts.as_ref()?, label, Font::Small) + 24.0 * s).min(220.0 * s).ceil();
        let width = (self.win.right - self.win.left) as f32;
        let x = (self.left + slot.x + (slot.w - w) / 2.0).clamp(2.0, (width - w - 2.0).max(2.0));
        Some(rect(x, TIP.0 * s, w, TIP.1 * s))
    }
}
