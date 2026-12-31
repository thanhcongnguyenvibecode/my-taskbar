//! Everything a menu or panel can ask the bar to do.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;

use crate::system::apps::Ident;
use crate::system::insert::What;

/// Apps are named by identity: their position may change while a menu is open.
#[derive(Clone)]
pub enum Action {
    Launch(Ident),
    TogglePin(Ident),
    CloseWindows(Ident),
    CloseWindow(HWND),
    Raise(HWND),
    /// The user has dealt with a notification of this app.
    Seen(Ident),
    /// Minimize everything, or bring it back.
    ShowDesktop,
    TaskManager,
    ToggleWindowsTaskbar,
    ToggleAutostart,
    /// Press a Windows shortcut, for what has no other way in.
    Press(&'static [VIRTUAL_KEY]),
    /// A Settings page or anything else the shell can open.
    Open(String),
    /// A program or file, and what to pass to it.
    OpenWith(String, String),
    /// Have the mouse carry this file, to be dropped into an app.
    DragFile(String),
    /// These open next to the Start panel, which stays.
    PowerMenu,
    AppMenu(String),
    FileMenu(String),
    ToggleStartPin(String),
    /// Before all other pins.
    StartPinFirst(String),
    /// An app of the Start panel on the bar: name, what the shell opens, program.
    ToggleBarPin(String, String, String),
    /// An app of the Start panel, and what the shell is to do with it.
    Verb(String, String),
    /// Into the app that was in use.
    Insert(What),
    /// These panels take the place of the one that asks.
    Clips,
    Emoji,
    Lock,
    Sleep,
    /// What to ask of shutdown.exe.
    Shutdown(&'static [&'static str]),
    Quit,
}
