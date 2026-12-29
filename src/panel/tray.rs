//! The tray icons that are not on the bar. Every click goes on to the app; the panel closes when that takes the focus.

use std::cell::OnceCell;
use std::sync::Arc;

use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_DOWN, VK_UP};
use windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONUP;
use windows::core::Interface;

use super::{EDGE, Outcome, View};
use crate::render::gpu;
use crate::render::ui::{Align, Font, Ui, rect};
use crate::system::tray::{self, Icon};

const COLUMNS: usize = 5;
const CELL: f32 = 42.0;
const PAD: f32 = 10.0;
const ICON: f32 = 20.0;
/// The name of the icon under the mouse, above them all: the icons are nearer to the bar, where the mouse comes from.
const NAME: f32 = 28.0;
const W: f32 = 2.0 * PAD + COLUMNS as f32 * CELL;

pub struct Tray {
    icons: Vec<(Icon, OnceCell<Option<ID2D1Bitmap>>)>,
    /// Pixels per dip, to draw small pictures pixel by pixel.
    s: f32,
}

impl Tray {
    pub fn new(s: f32) -> Tray {
        let mut t = Tray { icons: vec![], s };
        t.refresh();
        t
    }
}

fn height(icons: usize) -> f32 {
    2.0 * PAD + icons.div_ceil(COLUMNS).max(1) as f32 * CELL + NAME
}

/// How large to draw a picture `px` wide, in pixels: many are only made for 16, and blur when stretched.
fn side(px: u32, s: f32) -> f32 {
    (px as f32).clamp((16.0 * s).round(), (ICON * s).round())
}

impl View for Tray {
    fn size(&self) -> (f32, f32) {
        (W, height(self.icons.len()))
    }

    fn paint(&self, ui: &mut Ui) {
        let (s, name) = (self.s, rect(PAD + 6.0, PAD, W - 2.0 * PAD - 12.0, NAME - 5.0));
        // On whole pixels of the window, which begins `EDGE` before the panel.
        let whole = |v: f32| ((v + EDGE) * s).round() / s - EDGE;
        for (i, (icon, bitmap)) in self.icons.iter().enumerate() {
            let r = rect(PAD + (i % COLUMNS) as f32 * CELL, PAD + NAME + (i / COLUMNS) as f32 * CELL, CELL, CELL);
            ui.button(r, i as u32, 11.0);
            let Some(image) = &icon.image else { continue };
            if let Some(b) = bitmap.get_or_init(|| gpu::bitmap(ui.c, image.w, image.h, &image.px).ok()?.cast().ok()) {
                let side = side(image.w, s) / s;
                ui.image(b, rect(whole(r.left + (CELL - side) / 2.0), whole(r.top + (CELL - side) / 2.0), side, side));
            }
        }
        let tip = ui.hover.and_then(|i| self.icons.get(i as usize)).map(|i| i.0.tip.as_str()).filter(|t| !t.is_empty());
        ui.ink(if tip.is_some() { 0.95 } else { 0.5 });
        ui.text(tip.unwrap_or("Icon ẩn"), Font::Body, Align::Center, name);
    }

    /// Enter.
    fn click(&mut self, id: u32) -> Outcome {
        self.mouse(id, WM_LBUTTONUP, false);
        Outcome::Keep
    }

    fn mouse(&mut self, id: u32, up: u32, double: bool) -> bool {
        if let Some((icon, _)) = self.icons.get(id as usize) {
            icon.click(up, double);
        }
        true
    }

    fn step(&mut self, from: Option<u32>, k: VIRTUAL_KEY) -> Option<u32> {
        let (at, row) = (from?, COLUMNS as u32);
        match k {
            VK_UP => Some(at.checked_sub(row).unwrap_or(at)),
            VK_DOWN => Some(if at + row < self.icons.len() as u32 { at + row } else { at }),
            _ => None,
        }
    }

    fn refresh(&mut self) {
        let mut old = std::mem::take(&mut self.icons);
        // Same picture: keep the bitmap.
        let same = |a: &Icon, b: &Icon| matches!((&a.image, &b.image), (Some(a), Some(b)) if Arc::ptr_eq(a, b));
        self.icons = tray::split().1.into_iter().map(|i| {
            let bitmap = old.iter_mut().find(|o| same(&o.0, &i)).map(|o| std::mem::take(&mut o.1)).unwrap_or_default();
            (i, bitmap)
        }).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows() {
        assert_eq!(height(1), height(5));
        assert_eq!(height(9) - height(5), CELL);
    }

    #[test]
    fn small_pictures_stay_sharp() {
        assert_eq!((side(16, 1.0), side(32, 1.0), side(8, 1.0)), (16.0, 20.0, 16.0));
        assert_eq!((side(24, 1.5), side(64, 1.5)), (24.0, 30.0));
    }
}
