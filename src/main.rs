#![cfg_attr(not(test), windows_subsystem = "windows")]
//! A liquid glass taskbar for Windows. Everything is event driven: with nothing moving, nothing is drawn.
//!
//! - `bar`: the bar, its layout and what clicks do
//! - `panel`: the glass pop-ups (Start, calendar, control centre, menus)
//! - `render`: Direct3D, the glass shader, the desktop behind it
//! - `system`: Windows itself (apps, tray icons, volume...), no drawing
//! - `setup`, `update`: installing and updating
//! - `window`: window class and event queue

mod bar;
mod panel;
mod render;
mod setup;
mod system;
mod update;
mod window;

use system::{taskbar, warn};
use windows::Win32::Foundation::*;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let name = std::env::current_exe().ok().and_then(|p| Some(p.file_stem()?.to_string_lossy().to_lowercase())).unwrap_or_default();
    let done = match args.first().map(String::as_str) {
        Some("--guard") => {
            let hung = taskbar::guard(args.get(1).and_then(|p| p.parse().ok()).unwrap_or(0));
            if hung && setup::ask("My Taskbar bị treo nên đã được tắt. Taskbar Windows đã trở lại.\n\nMở lại My Taskbar?".into()) {
                let _ = std::env::current_exe().map(|exe| setup::start_detached(&exe, ""));
            }
            return;
        }
        Some(system::icons::FLAG) => {
            let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
            return system::icons::serve(args.get(1).and_then(|p| p.parse().ok()).unwrap_or(48), has("bigger"));
        }
        Some(system::verbs::FLAG) => return system::verbs::serve(args.get(1).map_or("", |a| a)),
        Some(render::signs::FLAG) => return panel::emoji::serve(args.get(1).and_then(|p| p.parse().ok()).unwrap_or(30)),
        Some("--install") => setup::install(),
        Some("--uninstall") => setup::uninstall(has("--quiet")),
        // The installer is this same exe under another name.
        _ if name.contains("setup") => setup::ask_and_install(),
        _ => run(has("--still"), has("--keep-taskbar")).map_err(|e| e.to_string()),
    };
    if let Err(e) = done {
        warn(e);
        std::process::exit(1);
    }
}

/// `keep`: leave the Windows taskbar visible, below the bar.
fn run(still: bool, keep: bool) -> Result<()> {
    unsafe {
        let _single = CreateMutexW(None, true, w!("Local\\my-taskbar"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        // COM for this thread, with drag and drop.
        OleInitialize(None)?;
        window::register()?;
        let mut bar = bar::Bars::new(still)?;
        // The guard starts before anything is hidden; without it nothing is.
        let guarded = taskbar::spawn_guard().is_ok();
        taskbar::watch();
        if guarded && !keep {
            taskbar::set_hidden(true);
        }
        bar.start()?;

        let mut msg = MSG::default();
        'main: loop {
            // Asleep in GetMessage unless something is moving; Present then paces the loop to the monitor.
            if !bar.busy() {
                if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    break 'main;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            for e in window::events() {
                bar.handle(e);
            }
            if bar.busy() {
                bar.frame();
            }
        }
        bar.end();
        system::toasts::reveal_all();
        // Nothing is left to save, and releasing the GPU objects under a running capture can stall for a while:
        // end at once, so the guard gives the Windows taskbar back without delay.
        let _ = TerminateProcess(GetCurrentProcess(), 0);
    }
    Ok(())
}
