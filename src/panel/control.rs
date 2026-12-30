//! The control centre: every switch of Windows' quick settings, laid out like the one of macOS.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

use super::{Outcome, View};
use crate::bar::action::Action;
use crate::render::ui::{Align, BLUE, Font, GREEN, ORANGE, Ui, rect};
use crate::system::brightness::{Screen, known};
use crate::system::controls::{Command, Controls, State, power, saving};

const W: f32 = 348.0;
const PAD: f32 = 16.0;
const GAP: f32 = 10.0;
const INNER: f32 = W - 2.0 * PAD;
const PILL: f32 = (INNER - GAP) / 2.0;
const PILL_H: f32 = 58.0;
const SLIDER_H: f32 = 66.0;
/// The round buttons: five in a row, each with its name below.
const ROUND: f32 = 46.0;
const COLUMN: f32 = INNER / 5.0;
const ROW: f32 = 74.0;

const DISPLAY_Y: f32 = PAD + PILL_H + GAP;
/// More screens than this would not fit.
const SCREENS: usize = 3;

const WIFI: u32 = 1;
const BLUETOOTH: u32 = 2;
const VOLUME: u32 = 3;
const MUTE: u32 = 5;
const NETWORKS: u32 = 6;
const DEVICES: u32 = 7;
const SETTINGS: u32 = 8;
const BATTERY: u32 = 9;
const OUTPUT: u32 = 10;
const AIRPLANE: u32 = 11;
const HOTSPOT: u32 = 12;
const NIGHT: u32 = 13;
const SAVER: u32 = 14;
const VPN: u32 = 15;
const PROJECT: u32 = 16;
const CAST: u32 = 17;
const SHARE: u32 = 18;
const CAPTIONS: u32 = 19;
const ACCESS: u32 = 20;
/// One for each screen from here on.
const BRIGHTNESS: u32 = 100;

/// The round buttons in order: id, glyph, name, colour while on.
const ROUNDS: [(u32, &str, &str, [f32; 3]); 10] = [
    (AIRPLANE, "\u{E709}", "Máy bay", ORANGE),
    (HOTSPOT, "\u{E88A}", "Phát Wi-Fi", GREEN),
    (NIGHT, "\u{F08C}", "Ban đêm", ORANGE),
    (SAVER, "\u{E8BE}", "Tiết kiệm", GREEN),
    (VPN, "\u{E705}", "VPN", BLUE),
    (PROJECT, "\u{EBC6}", "Chiếu", BLUE),
    (CAST, "\u{EC15}", "Truyền", BLUE),
    (SHARE, "\u{F3E2}", "Chia sẻ", BLUE),
    (CAPTIONS, "\u{E7F0}", "Phụ đề", BLUE),
    (ACCESS, "\u{E776}", "Trợ năng", BLUE),
];

pub struct Control {
    controls: Controls,
    /// A slider for each, while the panel is open.
    screens: Vec<Screen>,
}

impl Control {
    pub fn new(notify: HWND) -> Control {
        Control { controls: Controls::start(notify), screens: known().into_iter().take(SCREENS).collect() }
    }

    fn state(&self) -> State {
        self.controls.state.lock().unwrap().clone()
    }

    fn sound(&self) -> f32 {
        DISPLAY_Y + self.screens.len() as f32 * (SLIDER_H + GAP)
    }

    fn rounds(&self) -> f32 {
        self.sound() + SLIDER_H + 14.0
    }

    fn foot(&self) -> f32 {
        self.rounds() + 2.0 * ROW
    }

    fn screen(&self, id: u32) -> Option<&Screen> {
        self.screens.get(id.checked_sub(BRIGHTNESS)? as usize)
    }

    /// Show the change now; the device follows.
    fn set(&self, c: Command) {
        let mut s = self.controls.state.lock().unwrap();
        match c {
            Command::Volume(v) => s.volume = Some((v, false)),
            Command::Mute(m) => s.volume = s.volume.map(|v| (v.0, m)),
            Command::Brightness(key, b) => s.screens.iter_mut().filter(|d| d.key == key).for_each(|d| d.level = b),
            Command::Wifi(on) => s.wifi = Some(on),
            Command::Bluetooth(on) => s.bluetooth = Some(on),
            Command::Airplane(on) => s.airplane = Some(on),
            Command::Hotspot(on) => s.hotspot = Some(on),
            Command::Night(on) => s.night = Some(on),
        }
        drop(s);
        self.controls.send(c);
    }
}

/// A round icon, filled with `color` while on.
fn disc(ui: &Ui, x: f32, y: f32, side: f32, glyph: &str, on: Option<[f32; 3]>, usable: bool) {
    let r = rect(x, y, side, side);
    match on {
        Some(c) => {
            ui.color(c, 1.0);
            ui.fill(r, side / 2.0);
            ui.color([1.0; 3], 1.0);
        }
        None => {
            ui.card(r, side / 2.0);
            ui.ink(if usable { 0.95 } else { 0.35 });
        }
    }
    ui.text(glyph, Font::Glyph, Align::Center, r);
}

/// Wi-Fi or Bluetooth: the icon and name switch it, the arrow leads to its devices.
fn pill(ui: &mut Ui, x: f32, (id, more): (u32, u32), glyph: &str, name: &str, state: Option<bool>, detail: &str) {
    let y = PAD;
    ui.card(rect(x, y, PILL, PILL_H), PILL_H / 2.0);
    if state.is_some() {
        ui.button(rect(x, y, PILL - 30.0, PILL_H), id, PILL_H / 2.0);
    }
    disc(ui, x + 10.0, y + 10.0, 38.0, glyph, (state == Some(true)).then_some(BLUE), state.is_some());
    ui.ink(0.95);
    ui.text(name, Font::Bold, Align::Left, rect(x + 56.0, y + 11.0, PILL - 84.0, 18.0));
    ui.ink(0.6);
    let words = match state {
        None if detail.is_empty() => "Không có",
        None => detail,
        Some(false) => "Tắt",
        Some(true) if detail.is_empty() => "Bật",
        Some(true) => detail,
    };
    ui.text(words, Font::Small, Align::Left, rect(x + 56.0, y + 29.0, PILL - 84.0, 16.0));
    let arrow = rect(x + PILL - 30.0, y + 16.0, 24.0, 26.0);
    ui.button(arrow, more, 12.0);
    ui.text("\u{E76C}", Font::SmallGlyph, Align::Center, arrow);
}

/// Name, then a thin track with a glass knob between a small and a large symbol. `left` and `right` leave room at
/// the ends of the track.
fn slider(ui: &mut Ui, y: f32, id: u32, name: &str, (left, right): (f32, f32), at: Option<f32>) {
    ui.card(rect(PAD, y, INNER, SLIDER_H), 22.0);
    ui.ink(0.95);
    ui.text(name, Font::Bold, Align::Left, rect(PAD + 16.0, y + 8.0, 190.0, 18.0));
    ui.ink(0.6);
    let value = at.map_or("Không hỗ trợ".into(), |v| format!("{}%", (v * 100.0).round()));
    ui.text(&value, Font::Small, Align::Right, rect(W - PAD - 116.0, y + 8.0, 100.0, 18.0));
    let (x, w, mid) = (PAD + left, INNER - left - right, y + 44.0);
    ui.ink(0.20);
    ui.fill(rect(x, mid - 3.0, w, 6.0), 3.0);
    let Some(v) = at else { return };
    const KNOB: (f32, f32) = (26.0, 18.0);
    let kx = x + (w - KNOB.0) * v;
    if ui.light {
        ui.color(BLUE, 1.0);
    } else {
        ui.color([1.0; 3], 0.95);
    }
    ui.fill(rect(x, mid - 3.0, kx - x + KNOB.0 / 2.0, 6.0), 3.0);
    // A soft shadow lifts the knob off the track.
    ui.color([0.0; 3], 0.16);
    ui.fill(rect(kx - 1.0, mid - KNOB.1 / 2.0, KNOB.0 + 2.0, KNOB.1 + 2.0), KNOB.1 / 2.0 + 1.0);
    ui.color(if ui.hover == Some(id) { [1.0; 3] } else { [0.94; 3] }, 1.0);
    ui.fill(rect(kx, mid - KNOB.1 / 2.0, KNOB.0, KNOB.1), KNOB.1 / 2.0);
    ui.hits.push((rect(x, mid - 13.0, w, 26.0), id));
}

pub fn battery_glyph(percent: u32, plugged: bool) -> char {
    // One glyph per 10 %: E850.. on battery, E85A.. charging.
    let n = percent.min(100) / 10;
    char::from_u32(match (plugged, n) {
        (false, 10) => 0xE83F,
        (true, 10) => 0xEA93,
        (false, n) => 0xE850 + n,
        (true, n) => 0xE85A + n,
    })
    .unwrap()
}

impl View for Control {
    fn size(&self) -> (f32, f32) {
        (W, self.foot() + 54.0)
    }

    fn radius(&self) -> f32 {
        34.0
    }

    fn paint(&self, ui: &mut Ui) {
        let s = self.state();
        let online = s.wifi == Some(true) && !s.network.is_empty();
        if s.wifi.is_none() && !s.network.is_empty() {
            pill(ui, PAD, (WIFI, NETWORKS), "\u{E839}", "Mạng dây", None, &s.network);
        } else {
            pill(ui, PAD, (WIFI, NETWORKS), "\u{E701}", "Wi-Fi", s.wifi, if online { &s.network } else { "" });
        }
        pill(ui, PAD + PILL + GAP, (BLUETOOTH, DEVICES), "\u{E702}", "Bluetooth", s.bluetooth, "");

        for (i, d) in self.screens.iter().enumerate() {
            let (y, id) = (DISPLAY_Y + i as f32 * (SLIDER_H + GAP), BRIGHTNESS + i as u32);
            slider(ui, y, id, &d.name, (42.0, 20.0), Some(self.position(id)));
            ui.ink(0.8);
            ui.text("\u{E706}", Font::Glyph, Align::Center, rect(PAD + 8.0, y + 29.0, 30.0, 30.0));
        }

        let sound = self.sound();
        let muted = s.volume.is_some_and(|v| v.1);
        slider(ui, sound, VOLUME, "Âm thanh", (42.0, 48.0), s.volume.map(|v| if muted { 0.0 } else { v.0 }));
        let speaker = rect(PAD + 8.0, sound + 29.0, 30.0, 30.0);
        if s.volume.is_some() {
            ui.button(speaker, MUTE, 15.0);
        }
        ui.ink(0.8);
        ui.text(if muted { "\u{E74F}" } else { "\u{E767}" }, Font::Glyph, Align::Center, speaker);
        let output = rect(W - PAD - 40.0, sound + 29.0, 30.0, 30.0);
        ui.button(output, OUTPUT, 15.0);
        ui.text("\u{E7F5}", Font::Glyph, Align::Center, output);

        for (i, (id, glyph, name, color)) in ROUNDS.into_iter().enumerate() {
            let (x, y) = (PAD + (i % 5) as f32 * COLUMN, self.rounds() + (i / 5) as f32 * ROW);
            // The rest open a Windows panel or page.
            let state = match id {
                AIRPLANE => s.airplane,
                HOTSPOT => s.hotspot,
                NIGHT => s.night,
                SAVER => Some(saving()),
                _ => Some(false),
            };
            let left = x + (COLUMN - ROUND) / 2.0;
            disc(ui, left, y, ROUND, glyph, (state == Some(true)).then_some(color), state.is_some());
            ui.button(rect(left, y, ROUND, ROUND), id, ROUND / 2.0);
            ui.ink(0.75);
            ui.text(name, Font::Small, Align::Center, rect(x, y + ROUND + 3.0, COLUMN, 16.0));
        }

        let y = self.foot();
        if let Some((percent, plugged)) = power() {
            ui.button(rect(PAD, y, 190.0, 38.0), BATTERY, 19.0);
            ui.text(&battery_glyph(percent, plugged).to_string(), Font::Glyph, Align::Center, rect(PAD + 8.0, y, 30.0, 38.0));
            let words = if plugged { "đang cắm sạc" } else { "đang dùng pin" };
            ui.text(&format!("{percent}%, {words}"), Font::Body, Align::Left, rect(PAD + 44.0, y, 146.0, 38.0));
        } else {
            ui.ink(0.6);
            ui.text("\u{E7E8}", Font::Glyph, Align::Center, rect(PAD + 8.0, y, 30.0, 38.0));
            ui.text("Đang cắm nguồn điện", Font::Body, Align::Left, rect(PAD + 44.0, y, 180.0, 38.0));
        }
        disc(ui, W - PAD - 38.0, y, 38.0, "\u{E713}", None, true);
        ui.button(rect(W - PAD - 38.0, y, 38.0, 38.0), SETTINGS, 19.0);
    }

    fn click(&mut self, id: u32) -> Outcome {
        let s = self.state();
        Outcome::Do(match id {
            WIFI => return self.toggle(Command::Wifi(s.wifi != Some(true))),
            BLUETOOTH => return self.toggle(Command::Bluetooth(s.bluetooth != Some(true))),
            MUTE => return self.toggle(Command::Mute(!s.volume.is_some_and(|v| v.1))),
            // What this PC does not let us switch leads to its page, which says why.
            AIRPLANE => match s.airplane {
                Some(on) => return self.toggle(Command::Airplane(!on)),
                None => Action::Open("ms-settings:network-airplanemode".into()),
            },
            HOTSPOT => match s.hotspot {
                Some(on) => return self.toggle(Command::Hotspot(!on)),
                None => Action::Open("ms-settings:network-mobilehotspot".into()),
            },
            NIGHT => match s.night {
                Some(on) => return self.toggle(Command::Night(!on)),
                None => Action::Open("ms-settings:nightlight".into()),
            },
            // Windows has no way for programs to switch this one.
            SAVER => Action::Open("ms-settings:batterysaver".into()),
            VPN => Action::Open("ms-settings:network-vpn".into()),
            PROJECT => Action::Press(&[VK_LWIN, VK_P]),
            CAST => Action::Press(&[VK_LWIN, VK_K]),
            SHARE => Action::Open("ms-settings:crossdevice".into()),
            CAPTIONS => Action::Press(&[VK_LWIN, VK_LCONTROL, VK_L]),
            ACCESS => Action::Open("ms-settings:easeofaccess".into()),
            NETWORKS => Action::Open(if s.wifi.is_some() { "ms-settings:network-wifi" } else { "ms-settings:network-status" }.into()),
            DEVICES => Action::Open("ms-settings:bluetooth".into()),
            OUTPUT => Action::Press(&[VK_LWIN, VK_LCONTROL, VK_V]),
            BATTERY => Action::Open("ms-settings:powersleep".into()),
            SETTINGS => Action::Open("ms-settings:".into()),
            _ => return Outcome::Keep,
        })
    }

    fn slides(&self, id: u32) -> bool {
        id == VOLUME || self.screen(id).is_some()
    }

    fn slide(&mut self, id: u32, at: f32) {
        match self.screen(id) {
            Some(d) => self.set(Command::Brightness(d.key, at)),
            None => self.set(Command::Volume(at)),
        }
    }

    fn position(&self, id: u32) -> f32 {
        let s = self.state();
        match self.screen(id) {
            Some(d) => s.screens.iter().find(|n| n.key == d.key).unwrap_or(d).level,
            None => s.volume.map_or(0.0, |v| v.0),
        }
    }

    fn wheel(&mut self, up: bool) {
        self.slide(VOLUME, (self.position(VOLUME) + if up { 0.02 } else { -0.02 }).clamp(0.0, 1.0));
    }
}

impl Control {
    fn toggle(&self, c: Command) -> Outcome {
        self.set(c);
        Outcome::Keep
    }
}

#[cfg(test)]
mod tests {
    use super::battery_glyph;

    #[test]
    fn battery_glyphs() {
        assert_eq!(battery_glyph(0, false), '\u{E850}');
        assert_eq!(battery_glyph(99, false), '\u{E859}');
        assert_eq!(battery_glyph(100, false), '\u{E83F}');
        assert_eq!(battery_glyph(55, true), '\u{E85F}');
        assert_eq!(battery_glyph(100, true), '\u{EA93}');
    }
}
