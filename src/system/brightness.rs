//! Brightness of every screen that is lit: the laptop's own through its driver, the others over their cable (DDC/CI).
//! A panel that is off, as with "Second screen only", is not among them. Screens take tens of milliseconds to answer,
//! some far longer, so `Screens` belongs on a thread of its own; `known` tells at once what was found last.

use std::sync::Mutex;
use std::time::Duration;

use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::DeviceIoControl;
use windows::core::*;

use super::controls::power;

#[derive(Clone, PartialEq, Debug)]
pub struct Screen {
    /// The same for as long as it stays connected.
    pub key: u64,
    pub name: String,
    /// 0..1.
    pub level: f32,
}

static KNOWN: Mutex<Vec<Screen>> = Mutex::new(vec![]);
/// One conversation at a time: screens mix up the answers of two.
static CABLES: Mutex<()> = Mutex::new(());

/// The screens that could be set when somebody last looked.
pub fn known() -> Vec<Screen> {
    KNOWN.lock().unwrap().clone()
}

/// Look again `wait` from now, in the background: screens need a moment after they were switched on.
pub fn look(wait: Duration) {
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        Screens::open();
    });
}

enum Way {
    /// The laptop's own.
    Panel,
    /// Dimmest and brightest it knows.
    Cable(HANDLE, u32, u32),
}

pub struct Screens(Vec<(Screen, Way)>);

impl Screens {
    /// Ask all of them.
    pub fn open() -> Screens {
        let _alone = CABLES.lock().unwrap();
        let mut all = vec![];
        let lit = lit();
        if let Some(key) = lit.iter().find_map(|s| s.panel)
            && let Some(level) = panel()
        {
            all.push((Screen { key, name: "Màn hình laptop".into(), level }, Way::Panel));
        }
        for s in lit.iter().filter(|s| !s.cables.is_empty()) {
            let mut cables = s.cables.iter();
            for h in handles(s.monitor) {
                match range(h).and_then(|r| Some((r, cables.next()?))) {
                    Some(((least, now, most), (key, name))) => {
                        let name = if name.is_empty() { "Màn hình rời".into() } else { name.clone() };
                        all.push((Screen { key: *key, name, level: (now.saturating_sub(least)) as f32 / (most - least) as f32 }, Way::Cable(h, least, most)));
                    }
                    None => _ = unsafe { DestroyPhysicalMonitor(h) },
                }
            }
        }
        let s = Screens(all);
        *KNOWN.lock().unwrap() = s.all();
        s
    }

    pub fn all(&self) -> Vec<Screen> {
        self.0.iter().map(|s| s.0.clone()).collect()
    }

    pub fn set(&mut self, key: u64, level: f32) {
        let _alone = CABLES.lock().unwrap();
        let Some((s, way)) = self.0.iter_mut().find(|s| s.0.key == key) else { return };
        let level = level.clamp(0.0, 1.0);
        let done = match way {
            Way::Panel => set_panel(level).is_ok(),
            Way::Cable(h, least, most) => unsafe { SetMonitorBrightness(*h, value(level, *least, *most)) != 0 },
        };
        if done {
            s.level = level;
            *KNOWN.lock().unwrap() = self.all();
        }
    }
}

impl Drop for Screens {
    fn drop(&mut self) {
        for (_, way) in &self.0 {
            if let Way::Cable(h, ..) = way {
                let _ = unsafe { DestroyPhysicalMonitor(*h) };
            }
        }
    }
}

fn value(level: f32, least: u32, most: u32) -> u32 {
    least + ((most - least) as f32 * level).round() as u32
}

/// Dimmest, now, brightest. Screens miss a question now and then.
fn range(h: HANDLE) -> Option<(u32, u32, u32)> {
    (0..2).find_map(|_| {
        let (mut least, mut now, mut most) = (0, 0, 0);
        (unsafe { GetMonitorBrightness(h, &mut least, &mut now, &mut most) } != 0 && most > least).then_some((least, now.min(most), most))
    })
}

fn handles(m: HMONITOR) -> Vec<HANDLE> {
    unsafe {
        let mut n = 0;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n).is_err() {
            return vec![];
        }
        let mut all = vec![PHYSICAL_MONITOR::default(); n as usize];
        if GetPhysicalMonitorsFromHMONITOR(m, &mut all).is_err() {
            return vec![];
        }
        all.iter().map(|p| p.hPhysicalMonitor).collect()
    }
}

/// One picture of the desktop and the screens showing it: several when it is duplicated.
struct Lit {
    monitor: HMONITOR,
    panel: Option<u64>,
    /// Key and name.
    cables: Vec<(u64, String)>,
}

fn built_in(t: DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY) -> bool {
    [DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED].contains(&t)
}

fn text(t: &[u16]) -> String {
    String::from_utf16_lossy(&t[..t.iter().position(|c| *c == 0).unwrap_or(t.len())])
}

fn lit() -> Vec<Lit> {
    let mut out: Vec<Lit> = vec![];
    let monitors = monitors();
    for p in paths() {
        let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
        source.header = DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, size: size_of_val(&source) as u32, adapterId: p.sourceInfo.adapterId, id: p.sourceInfo.id };
        let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
        target.header = DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, size: size_of_val(&target) as u32, adapterId: p.targetInfo.adapterId, id: p.targetInfo.id };
        if unsafe { DisplayConfigGetDeviceInfo(&mut source.header) } != 0 {
            continue;
        }
        let device = text(&source.viewGdiDeviceName);
        let Some(monitor) = monitors.iter().find(|m| m.1 == device).map(|m| m.0) else { continue };
        let i = out.iter().position(|l| l.monitor == monitor).unwrap_or_else(|| {
            out.push(Lit { monitor, panel: None, cables: vec![] });
            out.len() - 1
        });
        let key = (p.targetInfo.adapterId.LowPart as u64) << 32 | p.targetInfo.id as u64;
        if built_in(p.targetInfo.outputTechnology) {
            out[i].panel = Some(key);
        } else {
            let named = unsafe { DisplayConfigGetDeviceInfo(&mut target.header) } == 0;
            out[i].cables.push((key, if named { text(&target.monitorFriendlyDeviceName) } else { String::new() }));
        }
    }
    out
}

/// From the desktop to a screen, for each that is on.
fn paths() -> Vec<DISPLAYCONFIG_PATH_INFO> {
    unsafe {
        let (mut n, mut k) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n, &mut k).is_err() {
            return vec![];
        }
        let (mut paths, mut modes) = (vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize], vec![DISPLAYCONFIG_MODE_INFO::default(); k as usize]);
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut n, paths.as_mut_ptr(), &mut k, modes.as_mut_ptr(), None).is_err() {
            return vec![];
        }
        paths.truncate(n as usize);
        paths
    }
}

/// With their names, `\\.\DISPLAY1`.
fn monitors() -> Vec<(HMONITOR, String)> {
    extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        unsafe {
            if GetMonitorInfoW(m, &mut info as *mut _ as _).as_bool() {
                (*(out.0 as *mut Vec<(HMONITOR, String)>)).push((m, text(&info.szDevice)));
            }
        }
        true.into()
    }
    let mut out = vec![];
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut out as *mut _ as isize)) };
    out
}

/// A question to the driver of the built-in screen. It may answer even while that screen is off.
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
fn panel() -> Option<f32> {
    let mut b = [0u8; 3];
    let n = lcd(QUERY_BRIGHTNESS, &[], &mut b).ok()?;
    let on_mains = power().is_none_or(|p| p.1);
    (n == 3).then(|| (if on_mains { b[2] } else { b[1] }) as f32 / 100.0)
}

fn set_panel(v: f32) -> Result<()> {
    // Never fully dark.
    let v = (v * 100.0).round().max(3.0) as u8;
    lcd(SET_BRIGHTNESS, &[3, v, v], &mut []).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_within_what_the_screen_knows() {
        assert_eq!([0.0, 0.5, 1.0].map(|l| value(l, 0, 100)), [0, 50, 100]);
        assert_eq!([0.0, 0.5, 1.0].map(|l| value(l, 20, 80)), [20, 50, 80]);
    }

    /// Sets every screen to what it has already. `cargo test real_screens -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_screens() {
        let t = std::time::Instant::now();
        let mut s = Screens::open();
        println!("{:?} in {:?}", s.all(), t.elapsed());
        for d in s.all() {
            let (least, now, most) = s.0.iter().find_map(|x| if let Way::Cable(_, a, b) = x.1 { Some((a, value(d.level, a, b), b)) } else { None }).unwrap_or_default();
            let t = std::time::Instant::now();
            s.set(d.key, d.level);
            println!("set {now} of {least}..{most} in {:?}, now {:?}", t.elapsed(), Screens::open().all());
        }
    }
}
