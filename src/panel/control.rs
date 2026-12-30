//! The control centre: every switch of Windows' quick settings, laid out like the one of macOS.

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

use super::{Outcome, View};
use crate::bar::action::Action;
use crate::render::ui::{Align, BLUE, Font, GREEN, ORANGE, Ui, rect};
use crate::system::brightness::{Screen, known};
use crate::system::copied;
use crate::system::controls::{Command, Controls, Look, State, power, saving};
use crate::system::sound::Form;
use crate::system::wifi::{Lock, Network, fits, plain};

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
const BACK: u32 = 21;
const SOUND_SETTINGS: u32 = 22;
/// One for each device, and two for each program that plays something.
const DEVICE: u32 = 200;
const LOUD: u32 = 300;
const HUSH: u32 = 400;
const DISPLAY_SETTINGS: u32 = 23;
const SAVER_SETTINGS: u32 = 24;
/// Ways to project, and power modes.
const PROJECTION: u32 = 30;
const MODE: u32 = 40;
/// On the page with the networks. The first is what Enter presses after typing.
const JOIN: u32 = 0;
const SHOW: u32 = 25;
const LEAVE: u32 = 26;
const LOCATION: u32 = 27;
const NETWORK_SETTINGS: u32 = 28;
/// One for each network.
const NETWORK: u32 = 500;

// The page with the sound devices.
const HEAD: f32 = 52.0;
const LABEL: f32 = 28.0;
const LINE: f32 = 40.0;
const TRACK: f32 = 50.0;
/// One of a few on the other pages.
const CHOICE: f32 = 44.0;
/// What opens below a network.
const BELOW: f32 = 46.0;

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

#[derive(Clone, Copy)]
enum Page {
    /// The devices, scrolled by this much.
    Sound(f32),
    Project,
    Power,
    /// The networks, scrolled by this much.
    Wifi(f32),
}

/// What is open below a network.
#[derive(Clone, Copy, PartialEq)]
enum Below {
    /// A place for its password.
    Key,
    Leave,
}

pub struct Control {
    controls: Controls,
    /// What is shown.
    now: State,
    /// Of the apps on the bar, by exe.
    icons: Vec<(String, ID2D1Bitmap)>,
    /// Shown instead of all the switches.
    page: Option<Page>,
    /// A slider for each, while the panel is open.
    screens: Vec<Screen>,
    below: Option<(Vec<u8>, Below)>,
    /// The password as typed so far, and whether it can be read.
    key: String,
    plain: bool,
}

impl Control {
    pub fn new(notify: HWND, icons: Vec<(String, ID2D1Bitmap)>) -> Control {
        Control { controls: Controls::start(notify), now: State::default(), icons, page: None, screens: known().into_iter().take(SCREENS).collect(), below: None, key: String::new(), plain: false }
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
    fn set(&mut self, c: Command) {
        change(&mut self.now, &c);
        // Here too: if the device does not follow, that is news.
        change(&mut self.controls.state.lock().unwrap(), &c);
        self.controls.send(c);
    }
}

fn change(s: &mut State, c: &Command) {
    match *c {
        Command::Look(_) => {}
        // Shown once it is so: the screens take a moment, and may refuse.
        Command::Project(_) => {}
        Command::Leave => {}
        Command::Join(ref ssid, _) => (s.nearby.joining, s.nearby.failed) = (Some(ssid.clone()), None),
        Command::PowerMode(i) => s.power_mode = Some(i),
        Command::Choose(key) => s.devices.iter_mut().for_each(|d| d.chosen = d.key == key),
        Command::Louder(key, v) => s.playing.iter_mut().filter(|p| p.key == key).for_each(|p| (p.level, p.muted) = (v, false)),
        Command::Hush(key, on) => s.playing.iter_mut().filter(|p| p.key == key).for_each(|p| p.muted = on),
        Command::Volume(v) => s.volume = Some((v, false)),
        Command::Mute(m) => s.volume = s.volume.map(|v| (v.0, m)),
        Command::Brightness(key, b) => s.screens.iter_mut().filter(|d| d.key == key).for_each(|d| d.level = b),
        Command::Wifi(on) => s.wifi = Some(on),
        Command::Bluetooth(on) => s.bluetooth = Some(on),
        Command::Airplane(on) => s.airplane = Some(on),
        Command::Hotspot(on) => s.hotspot = Some(on),
        Command::Night(on) => s.night = Some(on),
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

/// The top of a page: back, and what it is about.
fn head(ui: &mut Ui, title: &str) {
    ui.button(rect(PAD - 4.0, 12.0, 34.0, 34.0), BACK, 17.0);
    ui.text("\u{E72B}", Font::Glyph, Align::Center, rect(PAD - 4.0, 12.0, 34.0, 34.0));
    ui.text(title, Font::Title, Align::Left, rect(PAD + 40.0, 12.0, 240.0, 34.0));
}

/// One of several, with a mark if it is the one. Leaves room for a symbol at the left, and its colour set.
fn choice(ui: &mut Ui, y: f32, id: u32, name: &str, chosen: bool, usable: bool) {
    let r = rect(PAD, y + 1.0, INNER, LINE - 2.0);
    if chosen {
        ui.card(r, 14.0);
        let mark = rect(W - PAD - 32.0, y + LINE / 2.0 - 10.0, 20.0, 20.0);
        ui.color(BLUE, 1.0);
        ui.fill(mark, 10.0);
        ui.color([1.0; 3], 1.0);
        ui.text("\u{E73E}", Font::SmallGlyph, Align::Center, mark);
    }
    if usable {
        ui.button(r, id, 14.0);
    }
    ui.ink(if usable { 0.95 } else { 0.35 });
    ui.text(name, if chosen { Font::Bold } else { Font::Body }, Align::Left, rect(PAD + 46.0, y, INNER - 86.0, LINE));
}

/// This screen and the other one, as `project::Projection` has them; the ones that show something are filled.
fn screens(ui: &Ui, x: f32, mid: f32, how: usize, ink: f32) {
    // The same picture on both: one behind the other. Otherwise next to each other.
    let (first, second) = if how == 1 { (rect(x + 1.0, mid - 7.0, 17.0, 11.0), rect(x + 8.0, mid - 2.0, 17.0, 11.0)) } else { (rect(x, mid - 5.0, 12.0, 10.0), rect(x + 14.0, mid - 5.0, 12.0, 10.0)) };
    for (r, on) in [(first, how != 3 && how != 1), (second, how != 0)] {
        ui.ink(ink);
        if on { ui.fill(r, 2.5) } else { ui.outline(r, 2.5, 1.2) }
    }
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
    track(ui, (x, mid, w), id, at);
}

fn track(ui: &mut Ui, (x, mid, w): (f32, f32, f32), id: u32, at: Option<f32>) {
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

impl Control {
    /// Height of all that can be scrolled on this page.
    fn long(&self) -> f32 {
        if let Some(Page::Wifi(_)) = self.page {
            return self.place(self.now.nearby.networks.len()) + 6.0;
        }
        LABEL + self.now.devices.len() as f32 * LINE + 10.0 + LABEL + self.now.playing.len().max(1) as f32 * TRACK + 8.0
    }

    /// Where it is seen.
    fn window(&self) -> D2D_RECT_F {
        let foot = self.foot();
        rect(0.0, HEAD, W, foot - HEAD)
    }

    /// What `paint` draws below the head, scrolled by `top`.
    fn scrolled(&self, ui: &mut Ui, top: f32, paint: impl FnOnce(&mut Ui)) {
        let window = self.window();
        let first = ui.hits.len();
        ui.clip(window, paint);
        // What is scrolled out of sight cannot be pressed.
        let mut n = 0;
        ui.hits.retain_mut(|(r, _)| {
            n += 1;
            if n > first {
                (r.top, r.bottom) = (r.top.max(window.top), r.bottom.min(window.bottom));
            }
            r.bottom > r.top
        });
        let (long, high) = (self.long(), window.bottom - window.top);
        if long > high {
            ui.ink(0.3);
            ui.fill(rect(W - 7.0, HEAD + top / long * high, 3.0, high / long * high), 1.5);
        }
    }

    fn paint_sound(&self, ui: &mut Ui, top: f32) {
        head(ui, "Âm thanh");
        self.scrolled(ui, top, |ui| {
            let label = |ui: &Ui, y: f32, t: &str| {
                ui.ink(0.6);
                ui.text(t, Font::Small, Align::Left, rect(PAD + 6.0, y, INNER, LABEL - 4.0));
            };
            let mut y = HEAD - top;
            label(ui, y, "Phát ra ở");
            y += LABEL;
            for (i, d) in self.now.devices.iter().enumerate() {
                let glyph = match d.form {
                    Form::Speaker => "\u{E7F5}",
                    Form::Headphones => "\u{E7F6}",
                    Form::Screen => "\u{E7F4}",
                };
                choice(ui, y, DEVICE + i as u32, &d.name, d.chosen, true);
                ui.text(glyph, Font::Glyph, Align::Center, rect(PAD + 8.0, y, 28.0, LINE));
                y += LINE;
            }
            y += 10.0;
            label(ui, y, "Âm lượng từng ứng dụng");
            y += LABEL;
            if self.now.playing.is_empty() {
                ui.ink(0.6);
                ui.text("Chưa có ứng dụng nào phát âm thanh", Font::Body, Align::Center, rect(PAD, y, INNER, TRACK));
            }
            for (i, p) in self.now.playing.iter().enumerate() {
                let icon = rect(PAD + 4.0, y + 7.0, 36.0, 36.0);
                ui.button(icon, HUSH + i as u32, 11.0);
                match self.icons.iter().find(|x| !p.exe.is_empty() && x.0 == p.exe) {
                    Some((_, b)) => ui.image(b, rect(icon.left + 6.0, icon.top + 6.0, 24.0, 24.0)),
                    None => ui.text(if p.exe.is_empty() { "\u{E770}" } else { "\u{ECAA}" }, Font::Glyph, Align::Center, icon),
                }
                let level = if p.muted { 0.0 } else { p.level };
                let (x, w) = (PAD + 50.0, INNER - 62.0);
                ui.ink(if p.muted { 0.5 } else { 0.95 });
                ui.text(&p.name, Font::Body, Align::Left, rect(x, y + 5.0, w - 70.0, 18.0));
                ui.ink(0.6);
                let value = if p.muted { "Tắt tiếng".into() } else { format!("{}%", (level * 100.0).round()) };
                ui.text(&value, Font::Small, Align::Right, rect(x + w - 66.0, y + 5.0, 66.0, 18.0));
                track(ui, (x, y + 34.0, w), LOUD + i as u32, Some(level));
                y += TRACK;
            }
        });
        self.foot_link(ui, SOUND_SETTINGS, "Cài đặt âm thanh của Windows");
    }

    /// Leads to what only Windows' settings have.
    fn foot_link(&self, ui: &mut Ui, id: u32, name: &str) {
        let y = self.foot();
        ui.ink(0.12);
        ui.fill(rect(PAD, y, INNER, 1.0), 0.0);
        ui.button(rect(PAD, y + 6.0, INNER, 36.0), id, 18.0);
        ui.text(name, Font::Body, Align::Center, rect(PAD, y + 6.0, INNER, 36.0));
    }

    /// Where network `i` is, before scrolling.
    fn place(&self, i: usize) -> f32 {
        let open = self.now.nearby.networks.iter().take(i).any(|n| self.open(n).is_some());
        i as f32 * CHOICE + if open { BELOW } else { 0.0 }
    }

    fn open(&self, n: &Network) -> Option<Below> {
        self.below.as_ref().filter(|b| b.0 == n.ssid).map(|b| b.1)
    }

    fn paint_wifi(&self, ui: &mut Ui, top: f32) {
        head(ui, "Wi-Fi");
        let s = &self.now;
        let on = s.wifi == Some(true);
        let switch = rect(W - PAD - 46.0, 16.0, 46.0, 26.0);
        if on {
            ui.color(BLUE, 1.0);
        } else {
            ui.ink(0.22);
        }
        ui.fill(switch, 13.0);
        ui.color([1.0; 3], 1.0);
        ui.fill(rect(if on { switch.right - 24.0 } else { switch.left + 2.0 }, 18.0, 22.0, 22.0), 11.0);
        if s.wifi.is_some() {
            ui.hits.push((switch, WIFI));
        }

        let middle = rect(PAD, HEAD + 40.0, INNER, 40.0);
        ui.ink(0.6);
        if !on {
            ui.text("Wi-Fi đang tắt", Font::Body, Align::Center, middle);
        } else if s.nearby.blocked {
            ui.label("Windows chỉ cho xem các mạng xung quanh khi Vị trí được bật, cả cho ứng dụng trên máy tính.", middle);
            let b = rect(PAD + 58.0, HEAD + 92.0, INNER - 116.0, 36.0);
            ui.card(b, 18.0);
            ui.button(b, LOCATION, 18.0);
            ui.ink(0.95);
            ui.text("Mở cài đặt vị trí", Font::Body, Align::Center, b);
        } else if s.nearby.networks.is_empty() {
            ui.text("Đang tìm mạng…", Font::Body, Align::Center, middle);
        } else {
            self.scrolled(ui, top, |ui| {
                for (i, n) in s.nearby.networks.iter().enumerate() {
                    self.paint_network(ui, HEAD + self.place(i) - top, NETWORK + i as u32, n);
                }
            });
        }
        self.foot_link(ui, NETWORK_SETTINGS, "Cài đặt Wi-Fi của Windows");
    }

    fn paint_network(&self, ui: &mut Ui, y: f32, id: u32, n: &Network) {
        let (r, open) = (rect(PAD, y + 1.0, INNER, CHOICE - 2.0), self.open(n));
        if open.is_some() {
            ui.card(rect(PAD, y + 1.0, INNER, CHOICE + BELOW - 4.0), 14.0);
        } else if n.connected {
            ui.card(r, 14.0);
        }
        ui.button(r, id, 14.0);
        let glyph = |ui: &Ui, t: &str, font, x: f32| ui.text(t, font, Align::Center, rect(x, y, 28.0, CHOICE));
        // The whole sign faintly behind it: a weak one is hardly more than a dot.
        ui.ink(0.25);
        glyph(ui, "\u{E701}", Font::Glyph, PAD + 8.0);
        ui.ink(0.95);
        glyph(ui, ["\u{E872}", "\u{E873}", "\u{E874}", "\u{E701}"][n.bars.clamp(1, 4) as usize - 1], Font::Glyph, PAD + 8.0);
        if n.connected {
            let mark = rect(W - PAD - 32.0, y + CHOICE / 2.0 - 10.0, 20.0, 20.0);
            ui.color(BLUE, 1.0);
            ui.fill(mark, 10.0);
            ui.color([1.0; 3], 1.0);
            ui.text("\u{E73E}", Font::SmallGlyph, Align::Center, mark);
        } else if !matches!(n.lock, Lock::Open(..)) {
            ui.ink(0.55);
            glyph(ui, "\u{E72E}", Font::SmallGlyph, W - PAD - 36.0);
        }

        let near = &self.now.nearby;
        let failed = near.failed.as_ref().filter(|f| f.0 == n.ssid).map(|f| f.1);
        let note = match () {
            _ if near.joining.as_ref() == Some(&n.ssid) => "Đang kết nối…",
            _ if n.connected => "Đã kết nối",
            _ if open == Some(Below::Key) && !plain(&self.key) => "Mật khẩu có dấu: hãy tắt bộ gõ tiếng Việt",
            _ if failed == Some(true) => "Không vào được, có thể sai mật khẩu",
            _ if failed == Some(false) => "Không kết nối được",
            _ if open == Some(Below::Key) => "Mật khẩu có ít nhất 8 ký tự",
            _ if n.saved() => "Đã lưu",
            _ => "",
        };
        let (x, w) = (PAD + 46.0, INNER - 86.0);
        ui.ink(0.95);
        let font = if n.connected { Font::Bold } else { Font::Body };
        ui.text(&n.name, font, Align::Left, if note.is_empty() { rect(x, y, w, CHOICE) } else { rect(x, y + 4.0, w, 20.0) });
        ui.ink(0.6);
        ui.text(note, Font::Small, Align::Left, rect(x, y + 23.0, w, 16.0));

        let y = y + CHOICE;
        match open {
            None => {}
            Some(Below::Leave) => {
                let b = rect(PAD + 8.0, y, INNER - 16.0, 34.0);
                ui.card(b, 17.0);
                ui.button(b, LEAVE, 17.0);
                ui.ink(0.95);
                ui.text("Ngắt kết nối", Font::Body, Align::Center, b);
            }
            Some(Below::Key) => {
                let field = rect(PAD + 8.0, y, INNER - 104.0, 34.0);
                ui.ink(0.10);
                ui.fill(field, 17.0);
                let at = rect(field.left + 14.0, y, INNER - 104.0 - 50.0, 34.0);
                if self.key.is_empty() {
                    ui.ink(0.55);
                    ui.text("Mật khẩu", Font::Body, Align::Left, at);
                } else {
                    // The end of it, where the typing goes on.
                    let count = self.key.chars().count();
                    let shown: String = if self.plain { self.key.chars().skip(count.saturating_sub(16)).collect() } else { "•".repeat(count.min(20)) };
                    ui.ink(0.95);
                    ui.text(&format!("{shown}|"), Font::Body, Align::Left, at);
                }
                let eye = rect(field.right - 34.0, y + 2.0, 30.0, 30.0);
                ui.ink(if self.plain { 0.95 } else { 0.55 });
                ui.text("\u{E7B3}", Font::SmallGlyph, Align::Center, eye);
                ui.button(eye, SHOW, 15.0);
                let b = rect(field.right + 6.0, y, INNER - 16.0 - (field.right - field.left) - 6.0, 34.0);
                let ready = fits(&self.key);
                if ready {
                    ui.color(BLUE, 1.0);
                    ui.fill(b, 17.0);
                } else {
                    ui.card(b, 17.0);
                }
                ui.button(b, JOIN, 17.0);
                if ready {
                    ui.color([1.0; 3], 1.0);
                } else {
                    ui.ink(0.45);
                }
                ui.text("Kết nối", Font::Body, Align::Center, b);
            }
        }
    }

    /// Network `i` was pressed.
    fn press(&mut self, i: usize) -> Outcome {
        let Some(n) = self.now.nearby.networks.get(i).cloned() else { return Outcome::Keep };
        self.key.clear();
        self.plain = false;
        if self.below.take_if(|b| b.0 == n.ssid).is_some() {
            return Outcome::Keep;
        }
        self.below = None;
        let wrong = self.now.nearby.failed.as_ref().is_some_and(|f| f.0 == n.ssid && f.1);
        let below = match n.lock {
            _ if n.connected => Below::Leave,
            Lock::Key(..) if !n.saved() || wrong => Below::Key,
            // Only Windows' own list can ask for what this one needs.
            Lock::Other if !n.saved() => return Outcome::Do(Action::Open("ms-availablenetworks:".into())),
            _ => return self.toggle(Command::Join(n.ssid, String::new())),
        };
        self.below = Some((n.ssid, below));
        self.reach(i);
        Outcome::Keep
    }

    /// Scroll so that all of network `i` is in sight.
    fn reach(&mut self, i: usize) {
        let (y, r) = (self.place(i), self.window());
        if let Some(Page::Wifi(top)) = &mut self.page {
            *top = top.max(y + CHOICE + BELOW - (r.bottom - r.top)).min(y);
        }
    }

    fn typing(&self) -> bool {
        matches!((self.page, &self.below), (Some(Page::Wifi(_)), Some((_, Below::Key))))
    }

    fn paint_project(&self, ui: &mut Ui) {
        head(ui, "Chiếu");
        let p = self.now.projection;
        for (i, name) in ["Chỉ màn hình máy này", "Nhân đôi", "Mở rộng", "Chỉ màn hình thứ hai"].into_iter().enumerate() {
            let y = HEAD + 6.0 + i as f32 * CHOICE;
            let usable = p.is_some_and(|p| p.usable[i]);
            choice(ui, y, PROJECTION + i as u32, name, p.is_some_and(|p| p.now == Some(i)), usable);
            screens(ui, PAD + 9.0, y + LINE / 2.0, i, if usable { 0.95 } else { 0.35 });
        }
        if p.is_some_and(|p| p.usable.iter().filter(|u| **u).count() < 2) {
            ui.ink(0.6);
            ui.label("Cắm thêm màn hình để dùng các chế độ khác", rect(PAD, HEAD + 14.0 + 4.0 * CHOICE, INNER, 32.0));
        }
        self.foot_link(ui, DISPLAY_SETTINGS, "Cài đặt màn hình của Windows");
    }

    fn paint_power(&self, ui: &mut Ui) {
        head(ui, "Chế độ nguồn");
        for (i, (glyph, name)) in [("\u{E8BE}", "Tiết kiệm điện nhất"), ("\u{EC49}", "Cân bằng"), ("\u{EC4A}", "Hiệu suất cao nhất")].into_iter().enumerate() {
            let y = HEAD + 6.0 + i as f32 * CHOICE;
            let now = self.now.power_mode;
            choice(ui, y, MODE + i as u32, name, now == Some(i), now.is_some());
            ui.text(glyph, Font::Glyph, Align::Center, rect(PAD + 8.0, y, 28.0, LINE));
        }
        let note = match power() {
            _ if self.now.power_mode.is_none() => "Gói nguồn đang dùng không có các chế độ này. Chọn gói Cân bằng trong Windows để bật.",
            Some((_, false)) => "Đang dùng pin",
            Some((_, true)) => "Đang cắm sạc",
            None => "",
        };
        ui.ink(0.6);
        ui.label(note, rect(PAD, HEAD + 14.0 + 3.0 * CHOICE, INNER, 32.0));
        self.foot_link(ui, SAVER_SETTINGS, if power().is_some() { "Tiết kiệm pin của Windows" } else { "Cài đặt nguồn của Windows" });
    }
}

impl View for Control {
    fn size(&self) -> (f32, f32) {
        (W, self.foot() + 54.0)
    }

    fn radius(&self) -> f32 {
        34.0
    }

    fn paint(&self, ui: &mut Ui) {
        match self.page {
            Some(Page::Sound(top)) => return self.paint_sound(ui, top),
            Some(Page::Project) => return self.paint_project(ui),
            Some(Page::Power) => return self.paint_power(ui),
            Some(Page::Wifi(top)) => return self.paint_wifi(ui, top),
            None => {}
        }
        let s = &self.now;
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
        ui.speaker(rect(speaker.left + 5.0, speaker.top + 5.0, 20.0, 20.0), s.volume);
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
        if let Some(i) = id.checked_sub(NETWORK) {
            return self.press(i as usize);
        }
        let s = &self.now;
        let nth = |from: u32| id.checked_sub(from).map(|i| i as usize);
        if let Some(p) = nth(HUSH).and_then(|i| s.playing.get(i)) {
            return self.toggle(Command::Hush(p.key, !p.muted));
        }
        if let Some(d) = nth(DEVICE).and_then(|i| s.devices.get(i)) {
            return self.toggle(Command::Choose(d.key));
        }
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
            // The saver itself Windows lets no program switch.
            SAVER => return self.turn(Page::Power, Look::Power),
            SAVER_SETTINGS => Action::Open(if power().is_some() { "ms-settings:batterysaver" } else { "ms-settings:powersleep" }.into()),
            DISPLAY_SETTINGS => Action::Open("ms-settings:display".into()),
            PROJECTION..MODE => return self.toggle(Command::Project((id - PROJECTION) as usize)),
            MODE..50 => return self.toggle(Command::PowerMode((id - MODE) as usize)),
            VPN => Action::Open("ms-settings:network-vpn".into()),
            PROJECT => return self.turn(Page::Project, Look::Project),
            // Windows lets no other program connect to a wireless screen.
            CAST => Action::Press(&[VK_LWIN, VK_K]),
            SHARE => Action::Open("ms-settings:crossdevice".into()),
            CAPTIONS => Action::Press(&[VK_LWIN, VK_LCONTROL, VK_L]),
            ACCESS => Action::Open("ms-settings:easeofaccess".into()),
            NETWORKS if s.wifi.is_some() => return self.turn(Page::Wifi(0.0), Look::Wifi),
            NETWORKS => Action::Open("ms-settings:network-status".into()),
            NETWORK_SETTINGS => Action::Open("ms-settings:network-wifi".into()),
            LOCATION => Action::Open("ms-settings:privacy-location".into()),
            JOIN if self.typing() && fits(&self.key) && s.nearby.joining.is_none() => {
                let ssid = self.below.as_ref().map(|b| b.0.clone()).unwrap_or_default();
                return self.toggle(Command::Join(ssid, self.key.clone()));
            }
            SHOW => {
                self.plain = !self.plain;
                return Outcome::Keep;
            }
            LEAVE => {
                self.below = None;
                return self.toggle(Command::Leave);
            }
            DEVICES => Action::Open("ms-settings:bluetooth".into()),
            OUTPUT => {
                return self.turn(Page::Sound(0.0), Look::Sound);
            }
            BACK => {
                (self.page, self.below, self.plain) = (None, None, false);
                self.key.clear();
                return self.toggle(Command::Look(Look::Nothing));
            }
            SOUND_SETTINGS => Action::Open("ms-settings:sound".into()),
            BATTERY => Action::Open("ms-settings:powersleep".into()),
            SETTINGS => Action::Open("ms-settings:".into()),
            _ => return Outcome::Keep,
        })
    }

    fn slides(&self, id: u32) -> bool {
        id == VOLUME || self.screen(id).is_some() || (LOUD..HUSH).contains(&id)
    }

    fn slide(&mut self, id: u32, at: f32) {
        if let Some(p) = id.checked_sub(LOUD).and_then(|i| self.now.playing.get(i as usize)) {
            return self.set(Command::Louder(p.key, at));
        }
        match self.screen(id) {
            Some(d) => self.set(Command::Brightness(d.key, at)),
            None => self.set(Command::Volume(at)),
        }
    }

    fn position(&self, id: u32) -> f32 {
        let s = &self.now;
        if let Some(p) = id.checked_sub(LOUD).and_then(|i| s.playing.get(i as usize)) {
            return p.level;
        }
        match self.screen(id) {
            Some(d) => s.screens.iter().find(|n| n.key == d.key).unwrap_or(d).level,
            None => s.volume.map_or(0.0, |v| v.0),
        }
    }

    fn refresh(&mut self) {
        let before = std::mem::replace(&mut self.now, self.controls.state.lock().unwrap().clone());
        self.follow(before.nearby.failed);
        let most = self.most();
        if let Some(Page::Sound(top) | Page::Wifi(top)) = &mut self.page {
            *top = top.min(most);
        }
    }

    fn typed(&mut self, c: char) -> bool {
        if !self.typing() {
            return false;
        }
        match c {
            '\u{8}' => drop(self.key.pop()),
            '\u{7f}' => self.key.clear(), // Ctrl+Backspace
            // Ctrl+V
            '\u{16}' => self.key.extend(copied().unwrap_or_default().trim().chars().take(63)),
            c if c.is_control() => return false,
            c => self.key.push(c),
        }
        // Windows takes no longer ones.
        self.key = self.key.chars().take(63).collect();
        true
    }

    fn wheel(&mut self, up: bool) {
        let most = self.most();
        match &mut self.page {
            Some(Page::Sound(top) | Page::Wifi(top)) => return *top = (*top + if up { -LINE } else { LINE }).clamp(0.0, most),
            Some(_) => return,
            None => {}
        }
        self.slide(VOLUME, (self.position(VOLUME) + if up { 0.02 } else { -0.02 }).clamp(0.0, 1.0));
    }
}

impl Control {
    /// Close what is open below a network once it is of no use, and ask for the password if the one Windows had is wrong.
    fn follow(&mut self, failed: Option<(Vec<u8>, bool)>) {
        let near = &self.now.nearby;
        let find = |ssid: &[u8]| near.networks.iter().position(|n| n.ssid == ssid);
        if let Some((ssid, below)) = &self.below
            && let Some(i) = find(ssid)
            && near.networks[i].connected == (*below == Below::Key)
        {
            self.below = None;
            self.key.clear();
        }
        if near.failed != failed
            && self.below.is_none()
            && let Some((ssid, true)) = &near.failed
            && let Some(i) = find(ssid)
            && matches!(near.networks[i].lock, Lock::Key(..))
        {
            self.below = Some((ssid.clone(), Below::Key));
            self.reach(i);
        }
    }

    /// The furthest this page can be scrolled.
    fn most(&self) -> f32 {
        let r = self.window();
        (self.long() - (r.bottom - r.top)).max(0.0)
    }

    fn turn(&mut self, to: Page, look: Look) -> Outcome {
        self.page = Some(to);
        self.toggle(Command::Look(look))
    }

    fn toggle(&mut self, c: Command) -> Outcome {
        self.set(c);
        Outcome::Keep
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::ui::picture;
    use crate::system::sound::{Device, Playing};
    use crate::system::wifi::sample;

    /// Both pages, as pictures in target\test. `cargo test pictures -- --ignored`
    #[test]
    #[ignore]
    fn pictures() {
        let mut c = Control::new(HWND::default(), vec![]);
        std::thread::sleep(std::time::Duration::from_millis(1500));
        c.refresh();
        c.screens = vec![Screen { key: 1, name: "DELL P2723D".into(), level: 0.75 }];
        let shot = |c: &Control, name: &str, light: bool| {
            let (w, h) = c.size();
            picture(&format!("target/test/{name}.png"), (w, h), 2.0, light, |ui| c.paint(ui));
        };
        shot(&c, "control-main", false);
        c.page = Some(Page::Sound(0.0));
        let device = |key, name: &str, form| Device { key, name: name.into(), form, chosen: key == 2 };
        c.now.devices = vec![device(1, "Speakers (Realtek(R) Audio)", Form::Speaker), device(2, "Speakers (UGREEN HiTune Max5c)", Form::Headphones), device(3, "Realtek Digital Output (Realtek(R) Audio)", Form::Screen)];
        let app = |name: &str, level, muted| Playing { key: 0, name: name.into(), exe: name.into(), level, muted };
        c.now.playing = vec![app("Google Chrome", 0.8, false), app("Zalo", 1.0, true), Playing { exe: String::new(), ..app("Âm thanh hệ thống", 0.4, false) }];
        shot(&c, "control-sound", false);
        c.wheel(false);
        c.wheel(false);
        c.wheel(false);
        shot(&c, "control-sound-end", true);
        c.page = Some(Page::Project);
        c.now.projection = Some(crate::system::project::look());
        shot(&c, "control-project", false);
        c.now.projection = Some(crate::system::project::Projection { now: Some(2), usable: [true; 4] });
        shot(&c, "control-project-two", true);
        c.page = Some(Page::Power);
        c.now.power_mode = Some(1);
        shot(&c, "control-power", false);
        c.now.power_mode = crate::system::switches::power_mode();
        shot(&c, "control-power-here", false);
        c.page = Some(Page::Wifi(0.0));
        shot(&c, "control-wifi-off", false);
        c.now.wifi = Some(true);
        c.now.nearby.networks = networks();
        shot(&c, "control-wifi", false);
        c.click(NETWORK + 2);
        shot(&c, "control-wifi-key", false);
        "mat khau 123".chars().for_each(|x| assert!(c.typed(x)));
        c.now.nearby.failed = Some((b"Quan ca phe".to_vec(), true));
        shot(&c, "control-wifi-typed", true);
        c.click(NETWORK);
        shot(&c, "control-wifi-leave", false);
        c.click(NETWORK + 8);
        c.click(SHOW);
        "mật khẩu".chars().for_each(|x| assert!(c.typed(x)));
        shot(&c, "control-wifi-end", false);
        c.now.nearby.blocked = true;
        shot(&c, "control-wifi-blocked", false);
        picture("target/test/speaker.png", (180.0, 36.0), 4.0, false, |ui| {
            for (i, now) in [None, Some((0.3, true)), Some((0.0, false)), Some((0.3, false)), Some((0.9, false))].into_iter().enumerate() {
                ui.speaker(rect(8.0 + 36.0 * i as f32, 7.0, 21.0, 21.0), now);
            }
        });
    }

    fn networks() -> Vec<Network> {
        let key = Lock::Key("WPA2PSK", "AES");
        let mut all = vec![
            sample("Nha Cong 5G", 4, key, true, true),
            sample("Nha Cong", 3, key, true, false),
            sample("Quan ca phe", 3, key, false, false),
            sample("San bay mien phi", 2, Lock::Open("open", "none"), false, false),
            sample("Cong ty", 2, Lock::Other, false, false),
        ];
        all.extend((1..5).map(|i| sample(&format!("Hang xom {i}"), 1, key, false, false)));
        all
    }

    #[test]
    fn passwords_for_networks() {
        let mut c = Control::new(HWND::default(), vec![]);
        // Nothing here may reach the real device.
        c.controls = Controls::none();
        c.page = Some(Page::Wifi(0.0));
        c.now.wifi = Some(true);
        c.now.nearby.networks = networks();
        assert!(!c.typed('x'));
        c.click(NETWORK + 2);
        "12345678".chars().for_each(|x| assert!(c.typed(x)));
        assert!(!c.typed('\r'));
        c.click(JOIN);
        assert_eq!(c.now.nearby.joining.as_deref(), Some(&b"Quan ca phe"[..]));
        // Refused: what was typed stays, to be corrected.
        c.now.nearby.joining = None;
        c.now.nearby.failed = Some((b"Quan ca phe".to_vec(), true));
        c.follow(None);
        assert!(c.typing() && c.key == "12345678");
        // Connected: nothing is left of it.
        c.now.nearby.networks[0].connected = false;
        c.now.nearby.failed = None;
        c.now.nearby.networks[2].connected = true;
        c.follow(None);
        assert!(!c.typing() && c.key.is_empty());
        // The password Windows had is wrong: asked for.
        c.now.nearby.failed = Some((b"Nha Cong".to_vec(), true));
        c.follow(None);
        assert!(c.typing());
        // A saved one needs none.
        c.now.nearby.failed = None;
        c.click(NETWORK);
        assert!(!c.typing() && c.now.nearby.joining.as_deref() == Some(&b"Nha Cong 5G"[..]));
        // The last one: all of it comes in sight.
        c.click(NETWORK + 8);
        assert!(matches!(c.page, Some(Page::Wifi(top)) if top > 0.0 && top <= c.most()));
    }

    #[test]
    fn battery_glyphs() {
        assert_eq!(battery_glyph(0, false), '\u{E850}');
        assert_eq!(battery_glyph(99, false), '\u{E859}');
        assert_eq!(battery_glyph(100, false), '\u{E83F}');
        assert_eq!(battery_glyph(55, true), '\u{E85F}');
        assert_eq!(battery_glyph(100, true), '\u{EA93}');
    }
}
