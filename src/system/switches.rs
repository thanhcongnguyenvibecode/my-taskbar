//! Airplane mode, mobile hotspot, night light, the sound device and the power mode. Windows documents only the hotspot; the others are done the way
//! its own quick settings do them. Reading fails cleanly (`None`) where a Windows version does it differently.

use std::ffi::c_void;

use windows::Networking::Connectivity::NetworkInformation;
use windows::Networking::NetworkOperators::{NetworkOperatorTetheringManager, TetheringOperationalState};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Power::PowerGetActiveScheme;
use windows::Win32::System::Registry::*;
use windows::core::*;

/// An object of Windows with an interface that is not documented.
struct Hidden(IUnknown, *mut c_void);

/// Explorer's radio manager. Its methods 5 and 6 get and set "radios are on", the opposite of airplane mode.
const RADIOS: (GUID, GUID) = (GUID::from_u128(0x581333F6_28DB_41BE_BC7A_FF201F12F3F6), GUID::from_u128(0xDB3AFBFB_08E6_46C6_AA70_BF9A34C30AB7));
/// What the sound settings use. Its method 13 chooses a device for one of three roles.
const SOUND: (GUID, GUID) = (GUID::from_u128(0x870AF99C_171D_4F9E_AF0D_E63DF40C2BC9), GUID::from_u128(0xF8679F50_850A_41CF_9C72_430F290290C8));

impl Hidden {
    fn new((class, interface): (GUID, GUID)) -> Result<Hidden> {
        unsafe {
            let any: IUnknown = CoCreateInstance(&class, None, CLSCTX_ALL)?;
            let mut p = std::ptr::null_mut();
            any.query(&interface, &mut p).ok()?;
            Ok(Hidden(any, p))
        }
    }

    fn method(&self, n: usize) -> *const c_void {
        unsafe { *(*(self.1 as *const *const *const c_void)).add(n) }
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        // `query` added a reference to the same object.
        let _ = &self.0;
        drop(unsafe { IUnknown::from_raw(self.1) });
    }
}

pub fn airplane() -> Option<bool> {
    let r = Hidden::new(RADIOS).ok()?;
    let (mut on, mut b, mut c) = (0i32, 0i32, 0i32);
    unsafe {
        let get: extern "system" fn(*mut c_void, *mut i32, *mut i32, *mut i32) -> HRESULT = std::mem::transmute(r.method(5));
        get(r.1, &mut on, &mut b, &mut c).ok().ok()?;
    }
    Some(on == 0)
}

pub fn set_airplane(on: bool) -> Result<()> {
    let r = Hidden::new(RADIOS)?;
    unsafe {
        let set: extern "system" fn(*mut c_void, i32) -> HRESULT = std::mem::transmute(r.method(6));
        set(r.1, !on as i32).ok()
    }
}

/// All sound goes to the device with this id from now on.
pub fn set_output(id: &str) -> Result<()> {
    let (h, id) = (Hidden::new(SOUND)?, HSTRING::from(id));
    unsafe {
        let choose: extern "system" fn(*mut c_void, PCWSTR, i32) -> HRESULT = std::mem::transmute(h.method(13));
        // For ordinary sound, for music and films, for calls.
        (0..3).try_for_each(|role| choose(h.1, PCWSTR(id.as_ptr()), role).ok())
    }
}

/// The power modes of Windows' settings, in this order: most efficient, balanced, fastest.
const MODES: [GUID; 3] = [GUID::from_u128(0x961CC777_2547_4F9D_8174_7D86181B8A7A), GUID::zeroed(), GUID::from_u128(0xDED574B5_45A0_4F42_8737_46345C09C238)];
/// Something between the last two, on some PCs.
const BETTER: GUID = GUID::from_u128(0x3AF9B8D9_7C97_431D_AD78_34A8BFEA439F);
/// Only this power plan has modes.
const BALANCED: GUID = GUID::from_u128(0x381B4222_F694_41F0_9685_FF5BB260DF2E);

fn powrprof(name: PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
    unsafe { GetProcAddress(GetModuleHandleW(w!("powrprof.dll")).or_else(|_| LoadLibraryW(w!("powrprof.dll"))).ok()?, name) }
}

/// Place in `MODES`. `None`: another plan is in use, for which Windows has no modes.
pub fn power_mode() -> Option<usize> {
    unsafe {
        let mut plan = std::ptr::null_mut();
        PowerGetActiveScheme(None, &mut plan).ok().ok()?;
        let balanced = !plan.is_null() && *plan == BALANCED;
        let _ = LocalFree(Some(HLOCAL(plan as _)));
        let get: extern "system" fn(*mut GUID) -> u32 = std::mem::transmute(powrprof(s!("PowerGetEffectiveOverlayScheme"))?);
        let mut now = GUID::zeroed();
        if !balanced || get(&mut now) != 0 {
            return None;
        }
        MODES.iter().position(|m| *m == now).or((now == BETTER).then_some(2))
    }
}

pub fn set_power_mode(i: usize) {
    if let (Some(mode), Some(f)) = (MODES.get(i), powrprof(s!("PowerSetActiveOverlayScheme"))) {
        let set: extern "system" fn(GUID) -> u32 = unsafe { std::mem::transmute(f) };
        set(*mode);
    }
}

fn tethering() -> Result<NetworkOperatorTetheringManager> {
    NetworkOperatorTetheringManager::CreateFromConnectionProfile(&NetworkInformation::GetInternetConnectionProfile()?)
}

pub fn hotspot() -> Option<bool> {
    Some(matches!(tethering().ok()?.TetheringOperationalState().ok()?, TetheringOperationalState::On))
}

pub fn set_hotspot(on: bool) -> Result<()> {
    let t = tethering()?;
    if on { t.StartTetheringAsync()?.join()? } else { t.StopTetheringAsync()?.join()? };
    Ok(())
}

const NIGHT: PCWSTR = w!(
    r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate"
);

fn night_data() -> Option<Vec<u8>> {
    let (mut b, mut n) = ([0u8; 256], 256);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, NIGHT, w!("Data"), RRF_RT_REG_BINARY, None, Some(b.as_mut_ptr() as _), Some(&mut n)) }.ok().ok()?;
    Some(b[..n as usize].to_vec())
}

pub fn night() -> Option<bool> {
    night_on(&night_data()?)
}

pub fn set_night(on: bool) -> Result<()> {
    let data = night_data().and_then(|d| night_switched(&d, on)).ok_or(Error::from(E_NOTIMPL))?;
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, NIGHT, w!("Data"), REG_BINARY.0, Some(data.as_ptr() as _), data.len() as u32).ok() }
}

// The stored state: a header, the time of the change (seconds, 7 bits per byte, at 10..15), the length of the inner
// record at 18, and that record from 19 on: "CB" 01 00, then 10 00 only while night light is on.
const TIME: std::ops::Range<usize> = 10..15;
const LENGTH: usize = 18;
const FLAG: usize = 23;

fn night_on(d: &[u8]) -> Option<bool> {
    let known = d.len() > FLAG + 2 && d.starts_with(&[0x43, 0x42, 1, 0]) && d[15..LENGTH] == [0x2A, 0x2B, 0x0E] && d[LENGTH + 1..FLAG] == [0x43, 0x42, 1, 0];
    known.then(|| d[FLAG..FLAG + 2] == [0x10, 0])
}

fn night_switched(d: &[u8], on: bool) -> Option<Vec<u8>> {
    let was = night_on(d)?;
    let mut d = d.to_vec();
    if was != on {
        if on {
            d.splice(FLAG..FLAG, [0x10, 0]);
            d[LENGTH] += 2;
        } else {
            d.drain(FLAG..FLAG + 2);
            d[LENGTH] -= 2;
        }
        // Windows only takes notice of a newer time.
        for b in &mut d[TIME] {
            let carry = *b & 0x7F == 0x7F;
            *b = if carry { *b & 0x80 } else { *b + 1 };
            if !carry {
                break;
            }
        }
    }
    Some(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OFF: [u8; 27] = [0x43, 0x42, 1, 0, 0x0A, 2, 1, 0, 0x2A, 6, 0xB3, 0xC8, 0xCC, 0xD0, 6, 0x2A, 0x2B, 0x0E, 5, 0x43, 0x42, 1, 0, 0, 0, 0, 0];

    #[test]
    fn night_light_round_trip() {
        assert_eq!(night_on(&OFF), Some(false));
        let on = night_switched(&OFF, true).unwrap();
        assert_eq!((night_on(&on), on[LENGTH], on[10], on.len()), (Some(true), 7, 0xB4, 29));
        let off = night_switched(&on, false).unwrap();
        assert_eq!((night_on(&off), off[LENGTH], off[10]), (Some(false), 5, 0xB5));
        assert_eq!(off[11..], OFF[11..]);
    }

    #[test]
    fn night_light_time_carries_and_unknown_data_is_left_alone() {
        let mut d = OFF;
        d[10] = 0xFF;
        let on = night_switched(&d, true).unwrap();
        assert_eq!(on[10..12], [0x80, 0xC9]);
        assert_eq!(night_switched(&[1, 2, 3], true), None);
        d[0] = 0;
        assert_eq!(night_switched(&d, true), None);
    }
}
