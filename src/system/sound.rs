//! Where the sound goes, and how loud each program is: what Windows shows as "Sound output". Only for the thread of
//! `controls`, while that page is open.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_FileDescription;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::IShellItem2;
use windows::core::*;

use super::apps::{exe_of_process, shell_item, store_name};
use super::switches;

#[derive(Clone, PartialEq, Debug)]
pub struct Device {
    /// Tells it from the others.
    pub key: u64,
    pub name: String,
    pub form: Form,
    /// The one in use.
    pub chosen: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Form {
    Speaker,
    Headphones,
    Screen,
}

/// All that one program plays.
#[derive(Clone, PartialEq, Debug)]
pub struct Playing {
    pub key: u64,
    pub name: String,
    /// In lower case; empty for the sounds of Windows itself.
    pub exe: String,
    /// 0..1.
    pub level: f32,
    pub muted: bool,
}

#[derive(Default)]
pub struct Sound {
    /// By exe: they take a moment to find out.
    names: HashMap<String, String>,
}

fn key(t: &str) -> u64 {
    let mut h = DefaultHasher::new();
    t.hash(&mut h);
    h.finish()
}

fn take(p: PWSTR) -> String {
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

fn all() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn current() -> Result<IMMDevice> {
    unsafe { all()?.GetDefaultAudioEndpoint(eRender, eMultimedia) }
}

/// Changes when another device is in use.
pub fn current_id() -> String {
    current().and_then(|d| unsafe { d.GetId() }).map(take).unwrap_or_default()
}

/// The id of every device that is there, with the device.
fn found() -> Result<Vec<(String, IMMDevice)>> {
    unsafe {
        let list = all()?.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        (0..list.GetCount()?).map(|i| list.Item(i).and_then(|d| Ok((take(d.GetId()?), d)))).collect()
    }
}

pub fn devices() -> Vec<Device> {
    const NAME: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
    let now = current_id();
    let device = |(id, d): (String, IMMDevice)| unsafe {
        let p = d.OpenPropertyStore(STGM_READ).ok()?;
        let form = p.GetValue(&PKEY_AudioEndpoint_FormFactor).ok().and_then(|v| u32::try_from(&v).ok()).unwrap_or_default();
        let is = |f: EndpointFormFactor| f.0 as u32 == form;
        let form = match () {
            _ if is(Headphones) || is(Headset) => Form::Headphones,
            _ if is(DigitalAudioDisplayDevice) => Form::Screen,
            _ => Form::Speaker,
        };
        Some(Device { key: key(&id), name: p.GetValue(&NAME).ok()?.to_string(), form, chosen: id == now })
    };
    found().unwrap_or_default().into_iter().filter_map(device).collect()
}

/// Have the sound come out of the device `chosen`.
pub fn choose(chosen: u64) {
    if let Some((id, _)) = found().unwrap_or_default().into_iter().find(|d| key(&d.0) == chosen) {
        let _ = switches::set_output(&id);
    }
}

/// The volume of everything that plays, or did, with its exe and process.
fn sessions() -> Result<Vec<(String, u32, ISimpleAudioVolume)>> {
    unsafe {
        let list = current()?.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)?.GetSessionEnumerator()?;
        let mut out = vec![];
        for i in 0..list.GetCount()? {
            let Ok(c) = list.GetSession(i).and_then(|c| c.cast::<IAudioSessionControl2>()) else { continue };
            if c.GetState() == Ok(AudioSessionStateExpired) {
                continue;
            }
            let system = c.IsSystemSoundsSession() == S_OK;
            let pid = c.GetProcessId().unwrap_or_default();
            let exe = if system { String::new() } else { exe_of_process(pid).unwrap_or_default().to_lowercase() };
            if system || !exe.is_empty() {
                out.push((exe, pid, c.cast()?));
            }
        }
        Ok(out)
    }
}

impl Sound {
    /// By name, Windows itself last: an order that does not change while one of them is being set.
    pub fn playing(&mut self) -> Vec<Playing> {
        let mut out: Vec<Playing> = vec![];
        for (exe, pid, v) in sessions().unwrap_or_default() {
            if out.iter().any(|p| p.exe == exe) {
                continue;
            }
            let (level, muted) = unsafe { (v.GetMasterVolume().unwrap_or(1.0), v.GetMute().is_ok_and(|m| m.as_bool())) };
            let name = self.names.entry(exe.clone()).or_insert_with(|| name_of(&exe, pid)).clone();
            out.push(Playing { key: key(&exe), name, exe, level, muted });
        }
        out.sort_by_key(|p| (p.exe.is_empty(), p.name.to_lowercase()));
        out
    }
}

/// Every session of the program `of`: some have more than one.
fn each(of: u64, f: impl Fn(&ISimpleAudioVolume)) {
    sessions().unwrap_or_default().iter().filter(|s| key(&s.0) == of).for_each(|s| f(&s.2));
}

pub fn set(of: u64, level: f32) {
    each(of, |v| unsafe {
        let _ = v.SetMasterVolume(level.clamp(0.0, 1.0), std::ptr::null());
        let _ = v.SetMute(false, std::ptr::null());
    });
}

pub fn mute(of: u64, on: bool) {
    each(of, |v| drop(unsafe { v.SetMute(on, std::ptr::null()) }));
}

/// What a program calls itself.
fn name_of(exe: &str, pid: u32) -> String {
    if exe.is_empty() {
        return "Âm thanh hệ thống".into();
    }
    if let Some(name) = store_name(pid) {
        return name;
    }
    let said = shell_item::<IShellItem2>(exe).and_then(|i| unsafe { i.GetString(&PKEY_FileDescription) }).map(take).unwrap_or_default();
    if said.trim().is_empty() { Path::new(exe).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default() } else { said }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chooses the device that is in use already. `cargo test real_sound -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_sound() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let t = std::time::Instant::now();
        println!("{:#?}\n{:#?}\n{:?}", devices(), Sound::default().playing(), t.elapsed());
        let now = current_id();
        println!("choosing it again: {:?}", switches::set_output(&now));
        assert_eq!(current_id(), now);
    }
}
