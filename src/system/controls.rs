//! Volume, brightness and the switches for the control centre. Devices can take their time to answer, so a thread
//! talks to them, and only while the panel is open.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Networking::Connectivity::NetworkInformation;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::*;

use super::brightness::{Screen, Screens, known};
use super::project::{self, Projection};
use super::sound::{self, Device, Playing, Sound};
use super::switches;
use super::wifi::{Nearby, Wifi};

/// Posted to the bar when `State` changed.
pub const WM_CONTROLS: u32 = WM_APP + 3;

/// `None`: this PC has no such device.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct State {
    /// 0..1, muted.
    pub volume: Option<(f32, bool)>,
    /// Those whose brightness can be set.
    pub screens: Vec<Screen>,
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    /// Airplane mode, mobile hotspot, night light.
    pub airplane: Option<bool>,
    pub hotspot: Option<bool>,
    pub night: Option<bool>,
    /// Filled in after `Look::Sound`.
    pub devices: Vec<Device>,
    pub playing: Vec<Playing>,
    /// After `Look::Project` and `Look::Power`.
    pub projection: Option<Projection>,
    pub power_mode: Option<usize>,
    /// After `Look::Wifi`.
    pub nearby: Nearby,
    /// Name of the connection in use, empty when offline.
    pub network: String,
}

/// What to look after besides the rest.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Look {
    Nothing,
    /// `devices` and `playing`.
    Sound,
    Project,
    Power,
    Wifi,
}

#[derive(Clone, PartialEq)]
pub enum Command {
    Volume(f32),
    Mute(bool),
    /// Of the screen with this key.
    Brightness(u64, f32),
    /// Another page is open.
    Look(Look),
    /// Which screens show something, and the power mode: places in their lists.
    Project(usize),
    PowerMode(usize),
    /// These have the key of a device or program.
    Choose(u64),
    Louder(u64, f32),
    Hush(u64, bool),
    Wifi(bool),
    /// To the network of this name, with a new password unless that is empty.
    Join(Vec<u8>, String),
    /// Disconnect from the Wi-Fi network.
    Leave,
    Bluetooth(bool),
    Airplane(bool),
    Hotspot(bool),
    Night(bool),
}

pub struct Controls {
    pub state: Arc<Mutex<State>>,
    send: Sender<Command>,
}

impl Command {
    /// Does `self`, given later, make `o` pointless?
    fn replaces(&self, o: &Command) -> bool {
        match (self, o) {
            (Command::Brightness(a, _), Command::Brightness(b, _)) | (Command::Louder(a, _), Command::Louder(b, _)) => a == b,
            (Command::Hush(..), _) => false,
            _ => std::mem::discriminant(self) == std::mem::discriminant(o),
        }
    }
}

impl Controls {
    /// The thread ends with the returned value.
    pub fn start(notify: HWND) -> Controls {
        let (send, receive) = channel();
        let state = Arc::new(Mutex::new(State::default()));
        let (shared, notify) = (state.clone(), notify.0 as isize);
        std::thread::spawn(move || run(receive, shared, notify));
        Controls { state, send }
    }

    /// Without a device behind it.
    #[cfg(test)]
    pub fn none() -> Controls {
        Controls { state: Default::default(), send: channel().0 }
    }

    pub fn send(&self, c: Command) {
        let _ = self.send.send(c);
    }
}

fn run(receive: Receiver<Command>, shared: Arc<Mutex<State>>, notify: isize) {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let publish = |s: State| {
        let mut old = shared.lock().unwrap();
        if *old != s {
            *old = s;
            let _ = unsafe { PostMessageW(Some(HWND(notify as _)), WM_CONTROLS, WPARAM(0), LPARAM(0)) };
        }
    };
    let mut audio = endpoint().ok();
    let (mut device, mut sound, mut listen) = (sound::current_id(), Sound::default(), Look::Nothing);
    let mut wifi: Option<Wifi> = None;
    // The quick ones first: the panel fills in at once.
    let mut s = State { volume: audio.as_ref().and_then(volume), screens: known(), ..Default::default() };
    publish(s.clone());
    let radios = radios();
    let mut screens = Screens::open();
    loop {
        s.screens = screens.all();
        let now = sound::current_id();
        if now != device {
            (audio, device) = (endpoint().ok(), now);
        }
        s.volume = audio.as_ref().and_then(volume);
        match listen {
            Look::Nothing => {}
            Look::Sound => (s.devices, s.playing) = (sound::devices(), sound.playing()),
            Look::Project => s.projection = Some(project::look()),
            Look::Power => s.power_mode = switches::power_mode(),
            Look::Wifi => {
                wifi = wifi.or_else(Wifi::open);
                s.nearby = wifi.as_mut().map(Wifi::look).unwrap_or_default();
            }
        }
        if listen != Look::Nothing {
            publish(s.clone()); // the rest takes longer
        }
        s.wifi = state_of(&radios, RadioKind::WiFi);
        s.bluetooth = state_of(&radios, RadioKind::Bluetooth);
        s.airplane = switches::airplane();
        s.hotspot = switches::hotspot();
        s.night = switches::night();
        s.network = network();
        publish(s.clone());
        let mut c = match receive.recv_timeout(Duration::from_millis(700)) {
            Ok(c) => c,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => {
                if let Some(w) = &mut wifi {
                    w.finish();
                }
                return;
            }
        };
        let mut hear = |c: &Command| {
            if let Command::Look(at) = c {
                listen = *at;
            }
        };
        hear(&c);
        // While a slider moves only its latest position matters.
        for next in receive.try_iter() {
            if !next.replaces(&c) {
                apply(c, &audio, &radios, &mut screens, &mut wifi);
            }
            hear(&next);
            c = next;
        }
        apply(c, &audio, &radios, &mut screens, &mut wifi);
    }
}

fn apply(c: Command, audio: &Option<IAudioEndpointVolume>, radios: &[Radio], screens: &mut Screens, wifi: &mut Option<Wifi>) {
    unsafe {
        match (c, audio) {
            (Command::Volume(v), Some(a)) => {
                let _ = a.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), std::ptr::null());
                let _ = a.SetMute(false, std::ptr::null());
            }
            (Command::Mute(m), Some(a)) => drop(a.SetMute(m, std::ptr::null())),
            (Command::Brightness(key, b), _) => screens.set(key, b),
            (Command::Project(i), _) => project::choose(i),
            (Command::PowerMode(i), _) => switches::set_power_mode(i),
            (Command::Choose(key), _) => sound::choose(key),
            (Command::Louder(key, v), _) => sound::set(key, v),
            (Command::Hush(key, on), _) => sound::mute(key, on),
            (Command::Wifi(on), _) => set_radio(radios, RadioKind::WiFi, on),
            (Command::Join(ssid, key), _) => {
                if let Some(w) = wifi {
                    w.join(&ssid, &key);
                }
            }
            (Command::Leave, _) => {
                if let Some(w) = wifi {
                    w.leave();
                }
            }
            (Command::Bluetooth(on), _) => set_radio(radios, RadioKind::Bluetooth, on),
            (Command::Airplane(on), _) => drop(switches::set_airplane(on)),
            (Command::Hotspot(on), _) => drop(switches::set_hotspot(on)),
            (Command::Night(on), _) => drop(switches::set_night(on)),
            _ => {}
        }
    }
}

pub fn endpoint() -> Result<IAudioEndpointVolume> {
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        all.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)
    }
}

pub fn volume(a: &IAudioEndpointVolume) -> Option<(f32, bool)> {
    unsafe { Some((a.GetMasterVolumeLevelScalar().ok()?, a.GetMute().ok()?.as_bool())) }
}

fn radios() -> Vec<Radio> {
    Radio::GetRadiosAsync().and_then(|r| r.join()).map(|v| v.into_iter().collect()).unwrap_or_default()
}

fn state_of(radios: &[Radio], kind: RadioKind) -> Option<bool> {
    radios.iter().find(|r| r.Kind() == Ok(kind)).and_then(|r| Some(r.State().ok()? == RadioState::On))
}

fn set_radio(radios: &[Radio], kind: RadioKind, on: bool) {
    for r in radios.iter().filter(|r| r.Kind() == Ok(kind)) {
        let _ = r.SetStateAsync(if on { RadioState::On } else { RadioState::Off }).and_then(|a| a.join());
    }
}

fn network() -> String {
    NetworkInformation::GetInternetConnectionProfile().and_then(|p| p.ProfileName()).map(|n| n.to_string()).unwrap_or_default()
}

/// Battery percentage and whether it is plugged in; `None` without a battery.
pub fn power() -> Option<(u32, bool)> {
    let mut p = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut p) }.ok()?;
    (p.BatteryLifePercent <= 100 && p.BatteryFlag & 128 == 0).then_some((p.BatteryLifePercent as u32, p.ACLineStatus == 1))
}

/// Energy saver is on.
pub fn saving() -> bool {
    let mut p = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut p) }.is_ok() && p.SystemStatusFlag == 1
}
