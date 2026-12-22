//! The Windows taskbar: hidden, never reconfigured. The work area stays the same, so windows and desktop icons do not
//! move. A second copy of this exe (`--guard`) shows it again whenever the bar ends, however it ends.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};

use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use super::tray::explorer_tray;

static TRAY: AtomicIsize = AtomicIsize::new(0);
static HIDE: AtomicBool = AtomicBool::new(false);

pub fn hidden() -> bool {
    HIDE.load(SeqCst)
}

pub fn set_hidden(hide: bool) {
    HIDE.store(hide, SeqCst);
    let _ = unsafe { ShowWindow(explorer_tray(), if hide { SW_HIDE } else { SW_SHOWNA }) };
}

/// Explorer shows its taskbar again when Start opens: hide it right back.
extern "system" fn on_show(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object == 0 && h.0 as isize == TRAY.load(SeqCst) && hidden() {
        let _ = unsafe { ShowWindowAsync(h, SW_HIDE) };
    }
}

/// Follow Explorer's current taskbar window (it changes when Explorer restarts).
pub fn watch() {
    unsafe {
        let t = explorer_tray();
        TRAY.store(t.0 as isize, SeqCst);
        let mut pid = 0;
        let tid = GetWindowThreadProcessId(t, Some(&mut pid));
        SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(on_show), pid, tid, WINEVENT_OUTOFCONTEXT);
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

/// `--guard <pid>`: wait for the bar to end, then give the Windows taskbar back.
pub fn guard(pid: u32) {
    unsafe {
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(p, INFINITE);
        }
        let _ = ShowWindow(explorer_tray(), SW_SHOWNA);
        super::toasts::reveal_all();
    }
}
