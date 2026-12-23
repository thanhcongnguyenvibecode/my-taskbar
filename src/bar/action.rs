//! Everything a menu or panel can ask the bar to do.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;

use crate::system::apps::Ident;

/// Apps are named by identity: their position may change while a menu is open.
#[derive(Clone)]
pub enum Action {
    Launch(Ident),
    TogglePin(Ident),
    CloseWindows(Ident),
    Raise(HWND),
    /// Minimize everything, or bring it back.
    ShowDesktop,
    TaskManager,
    ToggleWindowsTaskbar,
    ToggleAutostart,
    /// Press a Windows shortcut, for what has no other way in.
    Press(&'static [VIRTUAL_KEY]),
    /// A Settings page or anything else the shell can open.
    Open(String),
    PowerMenu,
    /// What can be done with an entry of the Start panel.
    StartMenu { launch: String, pinned: bool },
    ToggleStartPin(String),
    Lock,
    Sleep,
    /// What to ask of shutdown.exe.
    Shutdown(&'static [&'static str]),
    Quit,
}
