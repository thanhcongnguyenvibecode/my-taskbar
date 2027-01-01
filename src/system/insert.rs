//! Puts something into the app that was in use before a panel took the focus: once it has the focus again, by pressing
//! keys, as somebody would.

use std::time::{Duration, Instant};

use windows::ApplicationModel::DataTransfer::{Clipboard, ClipboardHistoryItem, SetHistoryItemAsContentStatus};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

use super::clips::aside;
use super::{warn, winkey};

#[derive(Clone)]
pub enum What {
    /// Typed letter by letter, whatever the keyboard.
    Text(String),
    /// Becomes what is on the clipboard, and is pasted.
    Clip(ClipboardHistoryItem),
    /// Windows+this, for Windows itself: its own panel.
    Windows(VIRTUAL_KEY),
}

/// How long an app may take to come back, and then to know where its caret was.
const PATIENCE: Duration = Duration::from_millis(600);
const CARET: Duration = Duration::from_millis(40);

pub fn into(app: HWND, what: What) {
    let app = app.0 as isize;
    aside(move || {
        if let What::Clip(item) = &what
            && !matches!(Clipboard::SetHistoryItemAsContent(item), Ok(SetHistoryItemAsContentStatus::Success))
        {
            return warn("Không lấy lại được mục này từ clipboard.".into());
        }
        let begin = Instant::now();
        while unsafe { GetForegroundWindow() }.0 as isize != app {
            // Never into another one. What was chosen from the clipboard can still be pasted by hand.
            if begin.elapsed() > PATIENCE {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(CARET);
        match what {
            What::Text(t) => winkey::send(&typing(&t)),
            What::Clip(_) => winkey::send(&[winkey::event(VK_CONTROL, Default::default()), winkey::event(VK_V, Default::default()), winkey::event(VK_V, KEYEVENTF_KEYUP), winkey::event(VK_CONTROL, KEYEVENTF_KEYUP)]),
            What::Windows(key) => {
                winkey::pass_on(key);
                true
            }
        };
    });
}

fn typing(text: &str) -> Vec<INPUT> {
    let key = |unit: u16, up: KEYBD_EVENT_FLAGS| {
        let mut e = winkey::event(VIRTUAL_KEY(0), KEYEVENTF_UNICODE | up);
        e.Anonymous.ki.wScan = unit;
        e
    };
    text.encode_utf16().flat_map(|u| [key(u, Default::default()), key(u, KEYEVENTF_KEYUP)]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_as_it_is_written() {
        let units: Vec<u16> = typing("é😀").iter().step_by(2).map(|i| unsafe { i.Anonymous.ki.wScan }).collect();
        assert_eq!(String::from_utf16(&units).unwrap(), "é😀");
    }
}
