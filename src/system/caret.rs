//! Where somebody is typing, on the screen.

use std::sync::mpsc::channel;
use std::time::Duration;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// An app that is busy may not answer at all.
const ANSWER: Duration = Duration::from_millis(150);
/// What is higher than this is a whole page, not a line or a field.
const FIELD: i32 = 260;

/// The caret of the app in use, or the field it is in, or else the mouse.
pub fn find() -> RECT {
    let front = unsafe { GetForegroundWindow() }.0 as isize;
    let (send, receive) = channel();
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _ = send.send(ask(HWND(front as _)));
        CoUninitialize();
    });
    receive.recv_timeout(ANSWER).ok().flatten().unwrap_or_else(|| {
        let mut p = POINT::default();
        let _ = unsafe { GetCursorPos(&mut p) };
        RECT { left: p.x, top: p.y - 10, right: p.x + 1, bottom: p.y + 14 }
    })
}

fn ask(front: HWND) -> Option<RECT> {
    let mut window = RECT::default();
    unsafe { GetWindowRect(front, &mut window) }.ok()?;
    // Some answer with nonsense, such as a corner of the screen.
    let sound = |r: &RECT| r.bottom - r.top > 3 && r.left >= window.left - 8 && r.left <= window.right + 8 && r.top >= window.top - 8 && r.bottom <= window.bottom + 40;
    let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe { GetGUIThreadInfo(GetWindowThreadProcessId(front, None), &mut info) }.ok()?;
    let focus = if info.hwndFocus.is_invalid() { front } else { info.hwndFocus };
    system(&info).filter(sound).or_else(|| accessible(focus).filter(sound)).or_else(|| automation(focus).filter(sound))
}

/// The caret Windows itself draws: classic programs.
fn system(info: &GUITHREADINFO) -> Option<RECT> {
    if info.hwndCaret.is_invalid() {
        return None;
    }
    let r = info.rcCaret;
    let mut p = POINT { x: r.left, y: r.top };
    unsafe { ClientToScreen(info.hwndCaret, &mut p) }.ok().ok()?;
    Some(RECT { left: p.x, top: p.y, right: p.x + r.right - r.left, bottom: p.y + r.bottom - r.top })
}

/// The one a program tells screen readers about: browsers and what is built on them, Office.
fn accessible(focus: HWND) -> Option<RECT> {
    unsafe {
        let mut found = std::ptr::null_mut();
        AccessibleObjectFromWindow(focus, OBJID_CARET.0 as u32, &IAccessible::IID, &mut found).ok()?;
        let caret = IAccessible::from_raw(found);
        let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
        caret.accLocation(&mut x, &mut y, &mut w, &mut h, &VARIANT::from(0i32)).ok()?;
        Some(RECT { left: x, top: y, right: x + w, bottom: y + h })
    }
}

/// The caret, or the field with the focus, of newer programs.
fn automation(focus: HWND) -> Option<RECT> {
    let mut class = [0; 32];
    let n = unsafe { GetClassNameW(focus, &mut class) } as usize;
    // Being asked makes a browser describe all of its pages from then on, which slows it down.
    if String::from_utf16_lossy(&class[..n]).starts_with("Chrome_") {
        return None;
    }
    unsafe {
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let e = uia.GetFocusedElement().ok()?;
        let caret = || -> Result<Option<RECT>> {
            let mut active = BOOL::default();
            let range = e.GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id)?.GetCaretRange(&mut active)?;
            let all = range.GetBoundingRectangles()?;
            let mut rects = std::ptr::null_mut();
            let n = uia.SafeArrayToRectNativeArray(all, &mut rects)?;
            let first = (n > 0).then(|| *rects);
            CoTaskMemFree(Some(rects as _));
            Ok(first)
        };
        caret().ok().flatten().or_else(|| e.CurrentBoundingRectangle().ok().filter(|r| r.bottom - r.top < FIELD))
    }
}

#[cfg(test)]
mod tests {
    /// Says where it is in the app in front, and how long that took.
    #[test]
    #[ignore]
    fn caret_here() {
        let t = std::time::Instant::now();
        let r = super::find();
        println!("{r:?} in {:?}", t.elapsed());
    }
}
