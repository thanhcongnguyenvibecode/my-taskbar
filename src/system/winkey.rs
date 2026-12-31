//! The Windows key pressed on its own opens our Start panel. Its shortcuts are left alone, and so is everything while
//! the bar is out of sight. Those that minimize windows are held back for a moment, for the bar to take their pictures
//! first. The keys that take a screenshot are noticed here too. Nothing that is typed is kept, or
//! looked at beyond "is it one of these".

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU16, Ordering::SeqCst};

use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::screenshot;

/// Id of the hotkey that reports a press.
pub const HOTKEY: i32 = 2;
/// A key no keyboard has. Windows+this is the hotkey: it keeps Windows' own Start shut, and being a hotkey it gives the
/// bar the right to take the focus.
const NOBODY: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
/// The same for Windows+1 to 9. Which of them it was is in `NUMBERS`.
const NUMBER: VIRTUAL_KEY = VIRTUAL_KEY(0x97);
/// Ids of the hotkeys that report one of these; the second with Shift.
pub const NUMBER_HOTKEYS: [i32; 2] = [3, 4];
/// The same for Windows+V and for Windows+. (or ;), which show the clipboard and the emoji.
const CLIPS: VIRTUAL_KEY = VIRTUAL_KEY(0x98);
const EMOJI: VIRTUAL_KEY = VIRTUAL_KEY(0x99);
pub const CLIPS_HOTKEY: i32 = 5;
pub const EMOJI_HOTKEY: i32 = 6;
/// Another one, that does nothing at all.
const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xFF);
/// Posted to the bar: Windows+the key in wparam was pressed and has not reached Windows. `pass_on` lets it.
pub const WM_SWEEP: u32 = WM_APP + 12;
/// Marks the key events sent from here.
const OURS: usize = 0x4D59_5442;

static ON: AtomicBool = AtomicBool::new(false);
/// The Windows key went down and nothing else since.
static ALONE: AtomicBool = AtomicBool::new(false);
static BAR: AtomicIsize = AtomicIsize::new(0);
/// Windows+1 to 9 are ours: Windows goes by its own taskbar, which has another order.
static COUNTS: AtomicBool = AtomicBool::new(false);
/// So are those of `panel_for`.
static PANELS: AtomicBool = AtomicBool::new(false);
/// The apps asked for, from 0, and whether a new window is wanted.
static NUMBERS: Mutex<VecDeque<(usize, bool)>> = Mutex::new(VecDeque::new());
/// Something is being dragged that Esc puts back.
static CARRIED: AtomicBool = AtomicBool::new(false);
/// The key held back, until it is let go.
static TAKEN: AtomicU16 = AtomicU16::new(0);

/// While `on`, Esc does not reach the app in use, but the bar: as `WM_SWEEP`.
pub fn watch_escape(on: bool) {
    CARRIED.store(on, SeqCst);
}

/// What the last of `NUMBER_HOTKEYS` was about.
pub fn number() -> Option<(usize, bool)> {
    NUMBERS.lock().unwrap().pop_front()
}

pub fn enable(on: bool) {
    ON.store(on, SeqCst);
}

pub fn event(key: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, dwFlags: flags, dwExtraInfo: OURS, ..Default::default() } } }
}

pub fn send(all: &[INPUT]) -> bool {
    unsafe { SendInput(all, size_of::<INPUT>() as i32) == all.len() as u32 }
}

/// Press Windows+`key` for Windows to see. The user may still hold the Windows key: then it is left down.
pub fn pass_on(key: VIRTUAL_KEY) {
    let wide = if key == VK_DOWN { KEYEVENTF_EXTENDEDKEY } else { Default::default() };
    let both = [event(key, wide), event(key, wide | KEYEVENTF_KEYUP)];
    if [VK_LWIN, VK_RWIN].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0) {
        send(&both);
    } else {
        send(&[event(VK_LWIN, KEYEVENTF_EXTENDEDKEY), both[0], both[1], event(VK_LWIN, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP)]);
    }
}

/// Is this one of the shortcuts that minimize? `held`: the other keys down.
fn sweeps(key: VIRTUAL_KEY, held: impl Fn(VIRTUAL_KEY) -> bool) -> bool {
    matches!(key, VK_D | VK_M | VK_DOWN) && (held(VK_LWIN) || held(VK_RWIN)) && ![VK_CONTROL, VK_MENU, VK_SHIFT].into_iter().any(held)
}

/// Which app of the bar this key asks for, with the Windows key held.
fn counts(key: VIRTUAL_KEY, held: impl Fn(VIRTUAL_KEY) -> bool) -> Option<(usize, bool)> {
    let n = key.0.checked_sub(VK_1.0).filter(|n| *n < 9)?;
    ((held(VK_LWIN) || held(VK_RWIN)) && !held(VK_CONTROL) && !held(VK_MENU)).then(|| (n as usize, held(VK_SHIFT)))
}

/// Which of our hotkeys stands for this key, with the Windows key held.
fn panel_for(key: VIRTUAL_KEY, held: impl Fn(VIRTUAL_KEY) -> bool) -> Option<VIRTUAL_KEY> {
    let ours = match key {
        VK_V => CLIPS,
        VK_OEM_PERIOD | VK_OEM_1 => EMOJI,
        _ => return None,
    };
    ((held(VK_LWIN) || held(VK_RWIN)) && ![VK_CONTROL, VK_MENU, VK_SHIFT].into_iter().any(held)).then_some(ours)
}

pub fn start(bar: HWND) {
    BAR.store(bar.0 as isize, SeqCst);
    // Without the hotkey Windows' own Start is better than none.
    if unsafe { RegisterHotKey(Some(bar), HOTKEY, MOD_WIN | MOD_NOREPEAT, NOBODY.0 as u32) }.is_err() {
        return;
    }
    let ours = NUMBER_HOTKEYS.into_iter().zip([MOD_WIN, MOD_WIN | MOD_SHIFT]).all(|(id, with)| unsafe { RegisterHotKey(Some(bar), id, with | MOD_NOREPEAT, NUMBER.0 as u32) }.is_ok());
    COUNTS.store(ours, SeqCst);
    let ours = [(CLIPS_HOTKEY, CLIPS), (EMOJI_HOTKEY, EMOJI)].into_iter().all(|(id, key)| unsafe { RegisterHotKey(Some(bar), id, MOD_WIN | MOD_NOREPEAT, key.0 as u32) }.is_ok());
    PANELS.store(ours, SeqCst);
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
                if send(&[event(NOBODY, Default::default()), event(NOBODY, KEYEVENTF_KEYUP), event(key, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY)]) {
                    return LRESULT(1);
                }
            }
            if matches!(key, VK_LWIN | VK_RWIN) {
                TAKEN.store(0, SeqCst);
            } else if TAKEN.load(SeqCst) == key.0 {
                // It repeats, or is let go.
                if !down {
                    TAKEN.store(0, SeqCst);
                }
                return LRESULT(1);
            } else if down && key == VK_ESCAPE && CARRIED.load(SeqCst) && PostMessageW(Some(HWND(BAR.load(SeqCst) as _)), WM_SWEEP, WPARAM(key.0 as usize), LPARAM(0)).is_ok() {
                TAKEN.store(key.0, SeqCst);
                return LRESULT(1);
            } else if let Some(n) = counts(key, held).filter(|_| down && ON.load(SeqCst) && COUNTS.load(SeqCst)) {
                // As with Start, only a hotkey gives the bar the right to bring up a window.
                NUMBERS.lock().unwrap().push_back(n);
                TAKEN.store(key.0, SeqCst);
                send(&[event(NUMBER, Default::default()), event(NUMBER, KEYEVENTF_KEYUP)]);
                return LRESULT(1);
            } else if let Some(panel) = panel_for(key, held).filter(|_| down && ON.load(SeqCst) && PANELS.load(SeqCst)) {
                TAKEN.store(key.0, SeqCst);
                send(&[event(panel, Default::default()), event(panel, KEYEVENTF_KEYUP)]);
                return LRESULT(1);
            } else if down && ON.load(SeqCst) && sweeps(key, held) && PostMessageW(Some(HWND(BAR.load(SeqCst) as _)), WM_SWEEP, WPARAM(key.0 as usize), LPARAM(0)).is_ok() {
                TAKEN.store(key.0, SeqCst);
                // To Windows the Windows key would now be pressed alone, which opens its Start.
                send(&[event(NOTHING, Default::default()), event(NOTHING, KEYEVENTF_KEYUP)]);
                return LRESULT(1);
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_minimizes_is_held_back() {
        let with = |key, down: &[VIRTUAL_KEY]| sweeps(key, |k| down.contains(&k));
        assert!(with(VK_D, &[VK_LWIN]) && with(VK_DOWN, &[VK_RWIN]) && with(VK_M, &[VK_LWIN]));
        assert!(!with(VK_D, &[]) && !with(VK_DOWN, &[]) && !with(VK_E, &[VK_LWIN]));
        assert!(!with(VK_D, &[VK_LWIN, VK_CONTROL]) && !with(VK_M, &[VK_LWIN, VK_SHIFT]), "a new desktop, and bringing all back");
    }

    #[test]
    fn numbers_with_the_windows_key() {
        let with = |key, down: &[VIRTUAL_KEY]| counts(key, |k| down.contains(&k));
        assert_eq!((with(VK_1, &[VK_LWIN]), with(VK_9, &[VK_RWIN, VK_SHIFT])), (Some((0, false)), Some((8, true))));
        assert_eq!((with(VK_1, &[]), with(VK_0, &[VK_LWIN]), with(VK_A, &[VK_LWIN])), (None, None, None));
        assert_eq!((with(VK_1, &[VK_LWIN, VK_CONTROL]), with(VK_1, &[VK_LWIN, VK_MENU])), (None, None));
    }

    #[test]
    fn panels_with_the_windows_key() {
        let with = |key, down: &[VIRTUAL_KEY]| panel_for(key, |k| down.contains(&k));
        assert_eq!((with(VK_V, &[VK_LWIN]), with(VK_OEM_PERIOD, &[VK_RWIN]), with(VK_OEM_1, &[VK_LWIN])), (Some(CLIPS), Some(EMOJI), Some(EMOJI)));
        assert_eq!((with(VK_V, &[VK_CONTROL]), with(VK_V, &[VK_LWIN, VK_SHIFT]), with(VK_OEM_PERIOD, &[]), with(VK_E, &[VK_LWIN])), (None, None, None, None));
    }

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
