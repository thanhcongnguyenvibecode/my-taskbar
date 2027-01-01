//! Everything that talks to Windows, free of drawing: apps, tray icons, the Windows taskbar, device controls, start-up.

pub mod apps;
pub mod autostart;
pub mod brightness;
pub mod caret;
pub mod choices;
pub mod clips;
pub mod controls;
pub mod drop;
pub mod find;
pub mod hang;
pub mod icons;
pub mod index;
pub mod insert;
pub mod print;
pub mod project;
pub mod screenshot;
pub mod sound;
pub mod speaker;
pub mod start;
pub mod switches;
pub mod taskbar;
pub mod toasts;
pub mod tray;
pub mod verbs;
pub mod wifi;
pub mod winkey;

use std::path::Path;

use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// Press a key combination.
pub fn press(keys: &[VIRTUAL_KEY]) {
    let key = |k: &VIRTUAL_KEY, up| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: *k, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, ..Default::default() } },
    };
    let all: Vec<INPUT> = keys.iter().map(|k| key(k, false)).chain(keys.iter().rev().map(|k| key(k, true))).collect();
    unsafe { SendInput(&all, size_of::<INPUT>() as i32) };
}

/// The text that was copied last.
pub fn copied() -> Option<String> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::{DataExchange::*, Memory::*, Ole::CF_UNICODETEXT};
    unsafe {
        OpenClipboard(None).ok()?;
        let text = GetClipboardData(CF_UNICODETEXT.0 as u32).ok().and_then(|h| {
            let h = HGLOBAL(h.0);
            let p = GlobalLock(h) as *const u16;
            let text = (!p.is_null()).then(|| std::slice::from_raw_parts(p, GlobalSize(h) / 2)).map(|t| String::from_utf16_lossy(t.split(|c| *c == 0).next().unwrap_or(&[])));
            let _ = GlobalUnlock(h);
            text
        });
        let _ = CloseClipboard();
        text
    }
}

/// Open a file, program or URI the way Explorer does, without waiting for it: on a struggling PC this can take long.
pub fn open(target: &str) {
    open_with(target, "");
}

/// The same with something to pass on.
pub fn open_with(target: &str, arguments: &str) {
    // Unpacked programs may look for their files in the folder they are started in.
    let path = Path::new(target);
    let folder = path.parent().filter(|_| path.is_absolute()).map(HSTRING::from).unwrap_or_default();
    let (target, arguments) = (HSTRING::from(target), HSTRING::from(arguments));
    std::thread::spawn(move || unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        ShellExecuteW(None, None, &target, &arguments, &folder, SW_SHOWNORMAL);
    });
}

/// Does what fills the screen want the mouse for itself? A game hides the pointer or locks it in; a film does neither while
/// the mouse moves.
pub fn playing() -> bool {
    unsafe {
        let mut c = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
        let mut clip = RECT::default();
        let seen = GetCursorInfo(&mut c).is_ok() && c.flags == CURSOR_SHOWING && !c.hCursor.is_invalid();
        let all = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
        let free = GetClipCursor(&mut clip).is_err() || (clip.right - clip.left, clip.bottom - clip.top) >= all;
        !seen || !free || SHQueryUserNotificationState() == Ok(QUNS_RUNNING_D3D_FULL_SCREEN)
    }
}

pub fn warn(text: String) {
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("My Taskbar"), MB_ICONWARNING | MB_SETFOREGROUND) };
}
