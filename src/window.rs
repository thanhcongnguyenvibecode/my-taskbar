//! Window plumbing: one window class, whose procedure only queues. The main loop then handles events one at a time,
//! so nested message loops can never re-enter the application state.

use std::cell::RefCell;
use std::sync::OnceLock;

use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

pub const CLASS: PCWSTR = w!("MyTaskbar");

#[derive(Clone, Copy)]
pub struct Event {
    pub hwnd: HWND,
    pub msg: u32,
    pub w: WPARAM,
    pub l: LPARAM,
}

impl Event {
    /// Client position of a mouse message.
    pub fn point(&self) -> POINT {
        POINT { x: self.l.0 as i16 as i32, y: (self.l.0 >> 16) as i16 as i32 }
    }
}

thread_local! {
    static QUEUE: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
}

pub fn events() -> Vec<Event> {
    QUEUE.take()
}

/// Shell notifications about windows opening, closing, flashing...
pub fn shell_hook() -> u32 {
    static M: OnceLock<u32> = OnceLock::new();
    *M.get_or_init(|| unsafe { RegisterWindowMessageW(w!("SHELLHOOK")) })
}

/// Explorer (re)started.
pub fn taskbar_created() -> u32 {
    static M: OnceLock<u32> = OnceLock::new();
    *M.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let sent = matches!(msg, WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE | WM_POWERBROADCAST | WM_ACTIVATE);
    let posted = matches!(
        msg,
        WM_MOUSEMOVE | WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_MOUSEWHEEL | WM_KEYDOWN | WM_CHAR | WM_TIMER | WM_HOTKEY | WM_CLOSE
    ) || (WM_APP..0xC000).contains(&msg)
        || (msg >= 0xC000 && (msg == shell_hook() || msg == taskbar_created()));
    if sent || posted {
        QUEUE.with_borrow_mut(|q| q.push(Event { hwnd, msg, w, l }));
        if sent {
            // Sent messages do not wake GetMessage by themselves.
            let _ = unsafe { PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0)) };
        }
        return LRESULT((msg != WM_ACTIVATE) as isize);
    }
    match msg {
        // The bar never takes the focus from the app in use.
        WM_MOUSEACTIVATE if unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32 & WS_EX_NOACTIVATE.0 != 0 => LRESULT(MA_NOACTIVATE as isize),
        _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
}

pub fn register() -> Result<()> {
    unsafe {
        let class = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(wndproc), hInstance: GetModuleHandleW(None)?.into(), lpszClassName: CLASS, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
        RegisterClassW(&class);
        Ok(())
    }
}

/// A hidden, topmost popup that never shows in Alt+Tab.
pub fn create(extra: WINDOW_EX_STYLE) -> Result<HWND> {
    unsafe { CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | extra, CLASS, w!("My Taskbar"), WS_POPUP, 0, 0, 1, 1, None, None, Some(GetModuleHandleW(None)?.into()), None) }
}
