//! The volume for the button on the bar. Unlike `controls` it is there all the time, so it only wakes up when Windows
//! says that the volume or the device has changed, whoever changed it.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::*;

use super::controls::{endpoint, volume};

/// Posted to the bar when `Speaker::now` changed.
pub const WM_SPEAKER: u32 = WM_APP + 15;

enum Ask {
    Set(f32),
    /// Louder or quieter by this.
    Turn(f32),
    Mute,
    /// Something changed; `true`: maybe the device.
    Look(bool),
}

pub struct Speaker {
    state: Arc<Mutex<Option<(f32, bool)>>>,
    send: Sender<Ask>,
}

impl Speaker {
    pub fn start(bar: HWND) -> Speaker {
        let (send, receive) = channel();
        let state = Arc::new(Mutex::new(None));
        let (shared, heard, bar) = (state.clone(), send.clone(), bar.0 as isize);
        std::thread::spawn(move || run(receive, heard, shared, bar));
        Speaker { state, send }
    }

    /// 0..1, and whether it is muted. `None`: nothing to hear with.
    pub fn now(&self) -> Option<(f32, bool)> {
        *self.state.lock().unwrap()
    }

    pub fn set(&self, level: f32) {
        let _ = self.send.send(Ask::Set(level));
    }

    pub fn turn(&self, by: f32) {
        let _ = self.send.send(Ask::Turn(by));
    }

    pub fn mute(&self) {
        let _ = self.send.send(Ask::Mute);
    }
}

#[implement(IAudioEndpointVolumeCallback, IMMNotificationClient)]
struct Ear(Sender<Ask>);

impl IAudioEndpointVolumeCallback_Impl for Ear_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        let _ = self.0.send(Ask::Look(false));
        Ok(())
    }
}

impl IMMNotificationClient_Impl for Ear_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> Result<()> {
        if flow == eRender && role == eMultimedia {
            let _ = self.0.send(Ask::Look(true));
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

fn run(receive: Receiver<Ask>, heard: Sender<Ask>, shared: Arc<Mutex<Option<(f32, bool)>>>, bar: isize) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(all) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return };
        let ear = ComObject::new(Ear(heard));
        let _ = all.RegisterEndpointNotificationCallback(&ear.to_interface::<IMMNotificationClient>());
        let on_volume: IAudioEndpointVolumeCallback = ear.to_interface();
        let mut device: Option<IAudioEndpointVolume> = None;
        let mut next = Some(Ask::Look(true));
        while let Some(ask) = next {
            if let Ask::Look(true) = ask {
                if let Some(old) = device.take() {
                    let _ = old.UnregisterControlChangeNotify(&on_volume);
                }
                device = endpoint().ok();
                if let Some(new) = &device {
                    let _ = new.RegisterControlChangeNotify(&on_volume);
                }
            }
            if let Some(d) = &device {
                let (level, muted) = volume(d).unwrap_or_default();
                match ask {
                    Ask::Set(v) => set(d, v),
                    Ask::Turn(by) if by > 0.0 || !muted => set(d, turned(level, by)),
                    Ask::Mute => _ = d.SetMute(!muted, std::ptr::null()),
                    _ => {}
                }
            }
            let now = device.as_ref().and_then(volume);
            if std::mem::replace(&mut *shared.lock().unwrap(), now) != now {
                let _ = PostMessageW(Some(HWND(bar as _)), WM_SPEAKER, WPARAM(0), LPARAM(0));
            }
            next = receive.recv().ok();
            // While it is dragged only the latest position matters.
            while matches!(next, Some(Ask::Set(_) | Ask::Look(false))) {
                let Ok(later) = receive.try_recv() else { break };
                match (&next, &later) {
                    (Some(Ask::Set(_)), Ask::Look(false)) => {}
                    (_, Ask::Set(_)) | (Some(Ask::Look(false)), _) => next = Some(later),
                    _ => {
                        // Both have to be done, in this order.
                        if let (Some(Ask::Set(v)), Some(d)) = (&next, &device) {
                            set(d, *v);
                        }
                        next = Some(later);
                    }
                }
            }
        }
    }
}

fn set(d: &IAudioEndpointVolume, level: f32) {
    unsafe {
        let _ = d.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), std::ptr::null());
        let _ = d.SetMute(false, std::ptr::null());
    }
}

/// In whole hundredths, or rounding would add up.
fn turned(level: f32, by: f32) -> f32 {
    ((level + by) * 100.0).round().clamp(0.0, 100.0) / 100.0
}

/// Where a drag of `dx` leads that began at `from`. `full`: the way from silence to the loudest. The first bit does nothing,
/// or every click would change the volume.
pub fn dragged(from: f32, dx: f32, full: f32) -> Option<f32> {
    let dead = full * 0.03;
    (dx.abs() > dead).then(|| turned(from, (dx - dead.copysign(dx)) / full))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_and_turning() {
        assert_eq!(dragged(0.5, 3.0, 200.0), None);
        assert_eq!(dragged(0.5, 56.0, 200.0), Some(0.75));
        assert_eq!(dragged(0.5, -56.0, 200.0), Some(0.25));
        assert_eq!((dragged(0.5, 900.0, 200.0), dragged(0.5, -900.0, 200.0)), (Some(1.0), Some(0.0)));
        let up = (0..10).fold(0.33, |v, _| turned(v, 0.02));
        assert_eq!(up, 0.53);
        assert_eq!((turned(0.99, 0.02), turned(0.01, -0.02)), (1.0, 0.0));
    }

    /// Changes nothing. `cargo test real_speaker -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_speaker() {
        let v = Speaker::start(HWND::default());
        std::thread::sleep(std::time::Duration::from_millis(500));
        println!("Speaker {:?}", v.now());
    }
}
