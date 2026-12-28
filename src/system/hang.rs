//! For the guard: a bar that no longer answers is worse than none, as it still covers the place of the Windows taskbar and
//! takes the Windows key. This notices, writes down where every thread stood, and ends it.

use std::os::windows::io::AsRawHandle;
use std::path::PathBuf;
use std::time::Duration;

use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use crate::window::CLASS;

/// How often the bar is asked, and how long it may take to answer.
const EVERY: u32 = 3000;
const ANSWER: u32 = 2000;
/// So many questions in a row without an answer, over some 10 seconds, and it is taken for dead. The PC waking up or the
/// display driver starting again take less.
const STRIKES: u32 = 3;

/// Wait for the bar, process `pid`, to end. Returns whether it had to be ended because it hung.
pub fn wait(bar: HANDLE, pid: u32) -> bool {
    let mut missed = 0;
    loop {
        if unsafe { WaitForSingleObject(bar, EVERY) } != WAIT_TIMEOUT {
            return false;
        }
        missed = if window_of(pid).is_none_or(answers) { 0 } else { missed + 1 };
        if missed == STRIKES {
            write_down(pid);
            return unsafe { TerminateProcess(bar, 1).is_ok() && WaitForSingleObject(bar, 5000) == WAIT_OBJECT_0 };
        }
    }
}

/// All its windows belong to one thread, so any will do. None: it is just starting or ending.
fn window_of(pid: u32) -> Option<HWND> {
    let mut after = None;
    while let Ok(h) = unsafe { FindWindowExW(None, after, CLASS, None) } {
        let mut of = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut of)) };
        if of == pid {
            return Some(h);
        }
        after = Some(h);
    }
    None
}

fn answers(h: HWND) -> bool {
    unsafe { SendMessageTimeoutW(h, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, ANSWER, None) }.0 != 0 || !unsafe { IsWindow(Some(h)) }.as_bool()
}

/// The last one, to be read with scripts\test\dump.py. It has the stacks of the threads and stays on this PC.
fn dump_file() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"my-taskbar\hang.dmp")
}

fn write_down(pid: u32) {
    let (done, finished) = std::sync::mpsc::channel();
    // The user is waiting for a taskbar: not for long, whatever state the other process is in.
    std::thread::spawn(move || {
        let _ = done.send(dump(pid));
    });
    let _ = finished.recv_timeout(Duration::from_secs(5));
}

/// Loaded only now: a library more in every process would cost memory for nothing.
fn dump(pid: u32) -> Option<()> {
    type Write = unsafe extern "system" fn(HANDLE, u32, HANDLE, u32, *const (), *const (), *const ()) -> BOOL;
    const WITH_THREAD_INFO: u32 = 0x1000;
    std::fs::create_dir_all(dump_file().parent()?).ok()?;
    let file = std::fs::File::create(dump_file()).ok()?;
    unsafe {
        let write: Write = std::mem::transmute(GetProcAddress(LoadLibraryW(w!("dbghelp.dll")).ok()?, s!("MiniDumpWriteDump"))?);
        let bar = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ | PROCESS_DUP_HANDLE, false, pid).ok()?;
        let ok = write(bar, pid, HANDLE(file.as_raw_handle()), WITH_THREAD_INFO, std::ptr::null(), std::ptr::null(), std::ptr::null());
        let _ = CloseHandle(bar);
        ok.as_bool().then_some(())
    }
}
