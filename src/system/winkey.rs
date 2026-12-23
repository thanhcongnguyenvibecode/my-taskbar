//! The Windows key pressed on its own opens our Start panel. Its shortcuts are left alone, and so is everything while
//! the bar is out of sight. The keys that take a screenshot are noticed here too. Nothing that is typed is kept, or
//! looked at beyond "is it one of these".

use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::screenshot;

/// Id of the hotkey that reports a press.
pub const HOTKEY: i32 = 2;
/// A key no keyboard has. Windows+this is the hotkey: it keeps Windows' own Start shut, and being a hotkey it gives the
/// bar the right to take the focus.
const NOBODY: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
/// Marks the key events sent from here.
const OURS: usize = 0x4D59_5442;

static ON: AtomicBool = AtomicBool::new(false);
/// The Windows key went down and nothing else since.
static ALONE: AtomicBool = AtomicBool::new(false);

pub fn enable(on: bool) {
    ON.store(on, SeqCst);
}

pub fn start(bar: HWND) {
    // Without the hotkey Windows' own Start is better than none.
    if unsafe { RegisterHotKey(Some(bar), HOTKEY, MOD_WIN | MOD_NOREPEAT, NOBODY.0 as u32) }.is_err() {
        return;
    }
    // On a thread of its own: every key on the PC waits for this hook.
    std::thread::spawn(|| unsafe {
        let Ok(_hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0) else { return };
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
    });
}

/// Whether this event ends a press of the Windows key alone.
fn follow(alone: &AtomicBool, windows_key: bool, down: bool, modified: impl Fn() -> bool) -> bool {
    match (windows_key, down) {
        (true, true) => alone.store(!modified(), SeqCst),
        (true, false) => return alone.swap(false, SeqCst),
        (false, true) => alone.store(false, SeqCst),
        (false, false) => {}
    }
    false
}

extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
        if code == HC_ACTION as i32 && k.dwExtraInfo != OURS {
            let key = VIRTUAL_KEY(k.vkCode as u16);
            let held = |k: VIRTUAL_KEY| GetAsyncKeyState(k.0 as i32) < 0;
            let modified = || [VK_CONTROL, VK_MENU, VK_SHIFT].into_iter().any(held);
            let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            // Before the key goes on: some take the picture at once.
            if down && screenshot::keys(key, held) {
                screenshot::show();
            }
            if follow(&ALONE, matches!(key, VK_LWIN | VK_RWIN), down, modified) && ON.load(SeqCst) {
                // The release goes after the hotkey, or Windows would open its Start.
                let send = |vk, flags| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: flags, dwExtraInfo: OURS, ..Default::default() } } };
                let all = [send(NOBODY, Default::default()), send(NOBODY, KEYEVENTF_KEYUP), send(key, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY)];
                if SendInput(&all, size_of::<INPUT>() as i32) == all.len() as u32 {
                    return LRESULT(1);
                }
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_alone() {
        let alone = AtomicBool::new(false);
        let go = |windows_key, down, modified: bool| follow(&alone, windows_key, down, || modified);
        assert!(!go(true, true, false));
        assert!(!go(true, true, false), "held: it repeats");
        assert!(go(true, false, false));
        // Windows+E
        assert!(!go(true, true, false) && !go(false, true, false) && !go(false, false, false) && !go(true, false, false));
        // Ctrl+Windows
        assert!(!go(true, true, true) && !go(true, false, true));
        // A key let go late, from typing just before
        assert!(!go(true, true, false) && !go(false, false, false) && go(true, false, false));
    }
}
