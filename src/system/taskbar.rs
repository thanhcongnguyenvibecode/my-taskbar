//! The Windows taskbar: hidden, never reconfigured. The work area stays the same, so windows and desktop icons do not
//! move. A second copy of this exe (`--guard`) shows it again whenever the bar ends, however it ends, and ends it when it hangs.

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{HMONITOR, MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use super::apps::class;
use super::tray::explorer_tray;

/// Posted to the bar when Explorer shows a taskbar on another screen that no bar stands in for.
pub const WM_SCREENS: u32 = WM_APP + 13;
/// Class of the taskbars on all screens but the main one.
const SECOND: &str = "Shell_SecondaryTrayWnd";

static TRAY: AtomicIsize = AtomicIsize::new(0);
static HIDE: AtomicBool = AtomicBool::new(false);
static BAR: AtomicIsize = AtomicIsize::new(0);
/// The taskbars of other screens that have a bar of ours.
static OTHERS: Mutex<Vec<isize>> = Mutex::new(vec![]);

pub fn hidden() -> bool {
    HIDE.load(SeqCst)
}

/// Without waiting for Explorer: if it hangs, the bar must not hang with it.
fn show(h: HWND, on: bool) {
    let _ = unsafe { ShowWindowAsync(h, if on { SW_SHOWNA } else { SW_HIDE }) };
}

pub fn set_hidden(hide: bool) {
    HIDE.store(hide, SeqCst);
    show(explorer_tray(), !hide);
    let others = OTHERS.lock().unwrap().clone();
    others.into_iter().for_each(|h| show(HWND(h as _), !hide));
}

/// Windows' taskbars on the other screens. There are none if the user has turned that off in Settings.
pub fn others() -> Vec<(HWND, HMONITOR)> {
    let (mut out, mut after) = (vec![], None);
    let mut shell = 0;
    unsafe {
        GetWindowThreadProcessId(GetShellWindow(), Some(&mut shell));
        while let Ok(h) = FindWindowExW(None, after, &HSTRING::from(SECOND), None) {
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid == shell && shell != 0 {
                out.push((h, MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST)));
            }
            after = Some(h);
        }
    }
    out
}

/// The taskbar of Windows on the screen `mon`.
pub fn on(mon: HMONITOR) -> HWND {
    others().into_iter().find(|o| o.1 == mon).map_or_else(explorer_tray, |o| o.0)
}

/// These taskbars of `others` have a bar of ours now, and no others.
pub fn stand_in(new: Vec<HWND>) {
    let new: Vec<isize> = new.iter().map(|h| h.0 as isize).collect();
    let old = std::mem::replace(&mut *OTHERS.lock().unwrap(), new.clone());
    if hidden() {
        old.iter().filter(|h| !new.contains(h)).for_each(|h| show(HWND(*h as _), true));
        new.iter().for_each(|h| show(HWND(*h as _), false));
    }
}

/// Explorer shows its taskbar again when Start opens: hide it right back.
extern "system" fn on_show(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object != 0 {
        return;
    }
    let ours = h.0 as isize == TRAY.load(SeqCst) || OTHERS.lock().unwrap().contains(&(h.0 as isize));
    unsafe {
        if ours && hidden() {
            let _ = ShowWindowAsync(h, SW_HIDE);
        } else if !ours && class(h) == SECOND {
            let _ = PostMessageW(Some(HWND(BAR.load(SeqCst) as _)), WM_SCREENS, WPARAM(0), LPARAM(0));
        }
    }
}

/// `bar` is to hear of `WM_SCREENS`.
pub fn tell(bar: HWND) {
    BAR.store(bar.0 as isize, SeqCst);
}

/// Follow Explorer's current taskbar window (it changes when Explorer restarts).
pub fn watch() {
    unsafe {
        let t = explorer_tray();
        TRAY.store(t.0 as isize, SeqCst);
        let mut pid = 0;
        GetWindowThreadProcessId(t, Some(&mut pid));
        SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(on_show), pid, 0, WINEVENT_OUTOFCONTEXT);
    }
}

/// The guard must not die with the bar, or the user would be left with no taskbar at all.
pub fn spawn_guard() -> Result<()> {
    spawn_under_explorer(&std::env::current_exe()?, &format!("--guard {}", std::process::id()))
}

/// Start a program as a child of Explorer: closing a terminal or "End process tree" kills everything started from
/// there, but not this.
pub fn spawn_under_explorer(exe: &Path, args: &str) -> Result<()> {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(GetShellWindow(), Some(&mut pid));
        let shell = OpenProcess(PROCESS_CREATE_PROCESS, false, pid)?;
        let mut size = 0;
        let _ = InitializeProcThreadAttributeList(None, 1, None, &mut size); // only asks for the size
        let mut buf = vec![0usize; size.div_ceil(size_of::<usize>())];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(buf.as_mut_ptr() as _);
        InitializeProcThreadAttributeList(Some(list), 1, None, &mut size)?;
        UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS as usize, Some(&shell as *const _ as _), size_of::<HANDLE>(), None, None)?;
        let info = STARTUPINFOEXW { StartupInfo: STARTUPINFOW { cb: size_of::<STARTUPINFOEXW>() as u32, ..Default::default() }, lpAttributeList: list };
        let mut line: Vec<u16> = format!("\"{}\" {args}\0", exe.display()).encode_utf16().collect();
        let mut out = PROCESS_INFORMATION::default();
        let made = CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, false, EXTENDED_STARTUPINFO_PRESENT | DETACHED_PROCESS, None, None, &info.StartupInfo, &mut out);
        DeleteProcThreadAttributeList(list);
        let _ = CloseHandle(shell);
        made?;
        let _ = CloseHandle(out.hThread);
        let _ = CloseHandle(out.hProcess);
        Ok(())
    }
}

/// `--guard <pid>`: wait for the bar to end, or end it when it hangs, then give the Windows taskbar back. Returns whether it hung.
pub fn guard(pid: u32) -> bool {
    let hung = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid) }.is_ok_and(|p| super::hang::wait(p, pid));
    show(explorer_tray(), true);
    others().into_iter().for_each(|o| show(o.0, true));
    super::toasts::reveal_all();
    hung
}
