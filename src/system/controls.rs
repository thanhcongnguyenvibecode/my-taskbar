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
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::*;

use super::switches;

/// Posted to the bar when `State` changed.
pub const WM_CONTROLS: u32 = WM_APP + 3;

/// `None`: this PC has no such device.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct State {
    /// 0..1, muted.
    pub volume: Option<(f32, bool)>,
    /// 0..1.
    pub brightness: Option<f32>,
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    /// Airplane mode, mobile hotspot, night light.
    pub airplane: Option<bool>,
    pub hotspot: Option<bool>,
    pub night: Option<bool>,
    /// Name of the connection in use, empty when offline.
    pub network: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Command {
    Volume(f32),
    Mute(bool),
    Brightness(f32),
    Wifi(bool),
    Bluetooth(bool),
    Airplane(bool),
    Hotspot(bool),
    Night(bool),
}

pub struct Controls {
    pub state: Arc<Mutex<State>>,
    send: Sender<Command>,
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
    let audio = endpoint().ok();
    // The quick ones first: the panel fills in at once.
    let mut s = State { volume: audio.as_ref().and_then(volume), brightness: brightness(), ..Default::default() };
    publish(s.clone());
    let radios = radios();
    loop {
        s.volume = audio.as_ref().and_then(volume);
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
            Err(RecvTimeoutError::Disconnected) => return,
        };
        // While a slider moves only its latest position matters.
        for next in receive.try_iter() {
            if std::mem::discriminant(&next) != std::mem::discriminant(&c) {
                apply(c, &audio, &radios, &mut s);
            }
            c = next;
        }
        apply(c, &audio, &radios, &mut s);
    }
}

fn apply(c: Command, audio: &Option<IAudioEndpointVolume>, radios: &[Radio], s: &mut State) {
    unsafe {
        match (c, audio) {
            (Command::Volume(v), Some(a)) => {
                let _ = a.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), std::ptr::null());
                let _ = a.SetMute(false, std::ptr::null());
            }
            (Command::Mute(m), Some(a)) => drop(a.SetMute(m, std::ptr::null())),
            (Command::Brightness(b), _) => {
                if set_brightness(b).is_ok() {
                    s.brightness = Some(b);
                }
            }
            (Command::Wifi(on), _) => set_radio(radios, RadioKind::WiFi, on),
            (Command::Bluetooth(on), _) => set_radio(radios, RadioKind::Bluetooth, on),
            (Command::Airplane(on), _) => drop(switches::set_airplane(on)),
            (Command::Hotspot(on), _) => drop(switches::set_hotspot(on)),
            (Command::Night(on), _) => drop(switches::set_night(on)),
            _ => {}
        }
    }
}

fn endpoint() -> Result<IAudioEndpointVolume> {
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        all.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)
    }
}

fn volume(a: &IAudioEndpointVolume) -> Option<(f32, bool)> {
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

/// The built-in screen's brightness, through its driver. Fails on desktop PCs.
fn lcd(code: u32, input: &[u8], out: &mut [u8]) -> Result<u32> {
    unsafe {
        let h = CreateFileW(w!(r"\\.\LCD"), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None)?;
        let mut n = 0;
        let r = DeviceIoControl(h, code, Some(input.as_ptr() as _), input.len() as u32, Some(out.as_mut_ptr() as _), out.len() as u32, Some(&mut n), None);
        let _ = CloseHandle(h);
        r.map(|_| n)
    }
}

const QUERY_BRIGHTNESS: u32 = 0x23_0498;
const SET_BRIGHTNESS: u32 = 0x23_049C;

/// DISPLAY_BRIGHTNESS: which value counts (1 = battery, 2 = mains, 3 = both), the battery one, the mains one, in %.
pub fn brightness() -> Option<f32> {
    let mut b = [0u8; 3];
    let n = lcd(QUERY_BRIGHTNESS, &[], &mut b).ok()?;
    let on_mains = power().is_none_or(|p| p.1);
    (n == 3).then(|| (if on_mains { b[2] } else { b[1] }) as f32 / 100.0)
}

fn set_brightness(v: f32) -> Result<()> {
    // Never fully dark.
    let v = (v.clamp(0.0, 1.0) * 100.0).round().max(3.0) as u8;
    lcd(SET_BRIGHTNESS, &[3, v, v], &mut []).map(drop)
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
