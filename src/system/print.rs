//! Pictures of windows as they draw themselves, without whatever lies over them, and of the screen.

use std::sync::mpsc::channel;
use std::time::Duration;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct Print {
    pub bitmap: HBITMAP,
    bits: *const u8,
    /// Where the window is, with its invisible borders: what the bitmap shows.
    pub place: RECT,
}

// A bitmap belongs to the process, not to the thread that made it.
unsafe impl Send for Print {}

impl Drop for Print {
    fn drop(&mut self) {
        let _ = unsafe { DeleteObject(self.bitmap.into()) };
    }
}

impl Print {
    /// Waits for the app that `h` belongs to. Works while the window is transparent: Windows goes on drawing it.
    pub fn take(h: HWND) -> Option<Print> {
        const RENDER_FULL_CONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);
        unsafe {
            let (mut place, mut after) = (RECT::default(), RECT::default());
            GetWindowRect(h, &mut place).ok()?;
            let print = Print::blank(place)?;
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, print.bitmap.into());
            let done = PrintWindow(h, dc, RENDER_FULL_CONTENT).as_bool();
            let _ = GdiFlush();
            SelectObject(dc, old);
            let _ = DeleteDC(dc);
            // Moved or minimized meanwhile: nobody knows what it shows.
            (done && GetWindowRect(h, &mut after).is_ok() && after == place).then_some(print)
        }
    }

    /// The same, but gives up when the app does not answer in time.
    pub fn take_within(h: HWND, limit: Duration) -> Option<Print> {
        if unsafe { IsHungAppWindow(h) }.as_bool() {
            return None;
        }
        let (send, receive) = channel();
        let h = h.0 as isize;
        // One that comes too late is dropped with the channel.
        std::thread::spawn(move || send.send(Print::take(HWND(h as _))));
        receive.recv_timeout(limit).ok().flatten()
    }

    /// The part `place` of the screen. Windows that hide from captures are not in it.
    pub fn screen(place: RECT) -> Option<Print> {
        unsafe {
            let print = Print::blank(place)?;
            let (dc, from) = (CreateCompatibleDC(None), GetDC(None));
            let old = SelectObject(dc, print.bitmap.into());
            let done = BitBlt(dc, 0, 0, place.right - place.left, place.bottom - place.top, Some(from), place.left, place.top, SRCCOPY).is_ok();
            let _ = GdiFlush();
            SelectObject(dc, old);
            ReleaseDC(None, from);
            let _ = DeleteDC(dc);
            done.then_some(print)
        }
    }

    fn blank(place: RECT) -> Option<Print> {
        let (w, d) = (place.right - place.left, place.bottom - place.top);
        if w <= 0 || d <= 0 {
            return None;
        }
        let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -d, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let bitmap = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) }.ok()?;
        Some(Print { bitmap, bits: bits as _, place })
    }

    pub fn size(&self) -> (u32, u32) {
        ((self.place.right - self.place.left) as u32, (self.place.bottom - self.place.top) as u32)
    }

    pub fn pixels(&self) -> &[u8] {
        let (w, h) = self.size();
        unsafe { std::slice::from_raw_parts(self.bits, (w * h * 4) as usize) }
    }
}
