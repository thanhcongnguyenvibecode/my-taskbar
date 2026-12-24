//! The bar in screenshots. Our windows are left out of every picture of the screen, or the glass would see itself. When
//! a screenshot is about to be taken they join in for a moment, while the glass keeps the picture it has.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::apps::exe_of;

/// Posted to the bar when its windows can be seen: it calls `over` until that is done.
pub const WM_SHOT: u32 = WM_APP + 9;
/// How long to stay after the keys, ms. Tools take their picture as they start, which can take this long.
pub const STAY: u32 = 2500;
/// Programs that take pictures without a key we would know: seen for as long as they are in front.
const TOOLS: [&str; 7] = ["snippingtool.exe", "screenclippinghost.exe", "sharex.exe", "lightshot.exe", "greenshot.exe", "picpick.exe", "snagit"];

/// The bar on the main screen, then all our windows.
static WINDOWS: Mutex<(isize, Vec<isize>)> = Mutex::new((0, vec![]));
static SEEN: AtomicBool = AtomicBool::new(false);

/// Leave `windows` out of pictures. Fails before Windows 10 2004.
pub fn exclude(bar: HWND, windows: &[HWND]) -> bool {
    let done = windows.iter().all(|h| unsafe { SetWindowDisplayAffinity(*h, WDA_EXCLUDEFROMCAPTURE) }.is_ok());
    if done {
        let mut all = WINDOWS.lock().unwrap();
        if all.0 == 0 {
            all.0 = bar.0 as isize;
        }
        // Those of a screen that is gone.
        all.1.retain(|h| unsafe { IsWindow(Some(HWND(*h as _))) }.as_bool());
        all.1.extend(windows.iter().map(|h| h.0 as isize));
    }
    done
}

/// Our windows are in the picture of the screen: it is of no use to the glass.
pub fn seen() -> bool {
    SEEN.load(SeqCst)
}

fn set(affinity: WINDOW_DISPLAY_AFFINITY) {
    let all = WINDOWS.lock().unwrap().1.clone();
    for h in all {
        let _ = unsafe { SetWindowDisplayAffinity(HWND(h as _), affinity) };
    }
    // The next picture the desktop is put together for has the change.
    for _ in 0..2 {
        let _ = unsafe { DwmFlush() };
    }
}

/// Be in pictures from the moment this returns.
pub fn show() {
    let bar = WINDOWS.lock().unwrap().0;
    if bar == 0 {
        return;
    }
    if !SEEN.swap(true, SeqCst) {
        set(WDA_NONE);
    }
    let _ = unsafe { PostMessageW(Some(HWND(bar as _)), WM_SHOT, WPARAM(0), LPARAM(0)) };
}

/// Leave pictures again, unless a tool is still at it.
pub fn over() -> bool {
    if tool(unsafe { GetForegroundWindow() }) {
        return false;
    }
    set(WDA_EXCLUDEFROMCAPTURE);
    SEEN.store(false, SeqCst);
    true
}

/// Does `h` belong to a program that takes screenshots?
pub fn tool(h: HWND) -> bool {
    let exe = exe_of(h).to_lowercase();
    let name = exe.rsplit('\\').next().unwrap_or_default();
    TOOLS.iter().any(|t| name.starts_with(t))
}

/// Do these keys take a screenshot? Print Screen in any combination, Windows+Shift+S, and Ctrl+Alt+S for chat programs.
pub fn keys(key: VIRTUAL_KEY, held: impl Fn(VIRTUAL_KEY) -> bool) -> bool {
    let windows = || held(VK_LWIN) || held(VK_RWIN);
    key == VK_SNAPSHOT || key == VK_S && (windows() && held(VK_SHIFT) || held(VK_CONTROL) && held(VK_MENU))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screenshot_keys() {
        let with = |key, down: &[VIRTUAL_KEY]| keys(key, |k| down.contains(&k));
        assert!(with(VK_SNAPSHOT, &[]) && with(VK_SNAPSHOT, &[VK_LWIN]) && with(VK_SNAPSHOT, &[VK_MENU]));
        assert!(with(VK_S, &[VK_LWIN, VK_SHIFT]) && with(VK_S, &[VK_CONTROL, VK_MENU]));
        assert!(!with(VK_S, &[]) && !with(VK_S, &[VK_CONTROL]) && !with(VK_S, &[VK_LWIN]) && !with(VK_S, &[VK_CONTROL, VK_SHIFT]));
    }
}
