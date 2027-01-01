//! Installing for the current user, without administrator rights. The exe is its own installer: named "...Setup.exe"
//! it asks and installs, with `--install` it does so silently (updates), with `--uninstall` it removes itself.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use crate::system::{autostart, taskbar};
use crate::window::{CLASS, keep_on_top};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const UNINSTALL: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\My Taskbar");

type Outcome = std::result::Result<(), String>;

fn folder(var: &str, rest: &str) -> std::result::Result<PathBuf, String> {
    Ok(PathBuf::from(std::env::var_os(var).ok_or(format!("Thiếu biến môi trường {var}"))?).join(rest))
}

fn target() -> std::result::Result<PathBuf, String> {
    Ok(folder("LOCALAPPDATA", r"Programs\My Taskbar")?.join("my-taskbar.exe"))
}

fn shortcut() -> std::result::Result<PathBuf, String> {
    folder("APPDATA", r"Microsoft\Windows\Start Menu\Programs\My Taskbar.lnk")
}

/// Above everything, or it would go unseen: Windows does not always let us come to the front.
pub fn ask(text: String) -> bool {
    // For a program started by Explorer `MB_TOPMOST` changes nothing, see `keep_on_top`.
    std::thread::spawn(|| {
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(50));
            let mut pid = 0;
            if let Ok(h) = unsafe { FindWindowW(w!("#32770"), w!("My Taskbar")) } {
                unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
                if pid == std::process::id() {
                    keep_on_top(h);
                }
            }
        }
    });
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("My Taskbar"), MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND | MB_TOPMOST) == IDYES }
}

/// Start a program that must outlive this one, whatever closes us.
pub fn start_detached(exe: &Path, args: &str) -> Result<()> {
    taskbar::spawn_under_explorer(exe, args)
}

pub fn ask_and_install() -> Outcome {
    let verb = if target()?.exists() { "Cập nhật lên" } else { "Cài đặt" };
    if !ask(format!("{verb} My Taskbar {VERSION}?\n\nThanh sẽ thay thế taskbar Windows và tự chạy khi bạn đăng nhập. Bấm Ctrl+Alt+Shift+R bất cứ lúc nào để trở lại taskbar Windows.")) {
        return Ok(());
    }
    install()
}

pub fn install() -> Outcome {
    let (from, to) = (std::env::current_exe().map_err(|e| e.to_string())?, target()?);
    let fresh = !to.exists();
    stop_running();
    let done = copy(&from, &to);
    // Even after a failed update the version that was there comes back.
    if to.exists() {
        if done.is_ok() {
            register(&to, fresh).map_err(|e| format!("Đã chép xong nhưng không đăng ký được với Windows: {e}"))?;
        }
        start_detached(&to, "").map_err(|e| format!("Không khởi động được My Taskbar: {e}"))?;
    }
    done.map_err(|e| format!("Không cài được My Taskbar: {e}"))
}

/// Beside the old file first, then over it in one step: an interrupted copy never leaves half an exe.
fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to.parent().unwrap())?;
    let new = to.with_extension("new");
    std::fs::copy(from, &new)?;
    retry(|| std::fs::rename(&new, to)).inspect_err(|_| drop(std::fs::remove_file(&new)))
}

/// The old guard needs a moment to end after the bar, and holds its exe until then.
fn retry(mut f: impl FnMut() -> std::io::Result<()>) -> std::io::Result<()> {
    let since = Instant::now();
    loop {
        match f() {
            Err(_) if since.elapsed() < Duration::from_secs(6) => std::thread::sleep(Duration::from_millis(100)),
            r => return r,
        }
    }
}

/// Close every running copy of the bar and wait for it to end.
fn stop_running() {
    unsafe {
        let (mut after, mut pids) = (None, vec![]);
        while let Ok(h) = FindWindowExW(None, after, CLASS, None) {
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
            pids.push(pid);
            after = Some(h);
        }
        pids.dedup();
        for pid in pids {
            if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid) {
                if WaitForSingleObject(p, 4000) != WAIT_OBJECT_0 {
                    let _ = TerminateProcess(p, 1);
                }
                let _ = CloseHandle(p);
            }
        }
    }
}

fn register(exe: &Path, fresh: bool) -> Result<()> {
    unsafe {
        // An update respects that the user switched autostart off.
        if fresh || autostart::enabled() {
            autostart::enable(exe)?;
        }
        let text = |name: PCWSTR, v: String| {
            let v = HSTRING::from(v);
            RegSetKeyValueW(HKEY_CURRENT_USER, UNINSTALL, name, REG_SZ.0, Some(v.as_ptr() as _), (v.len() as u32 + 1) * 2).ok()
        };
        let number = |name: PCWSTR, v: u32| RegSetKeyValueW(HKEY_CURRENT_USER, UNINSTALL, name, REG_DWORD.0, Some(&v as *const _ as _), 4).ok();
        text(w!("DisplayName"), "My Taskbar".into())?;
        text(w!("DisplayVersion"), VERSION.into())?;
        text(w!("DisplayIcon"), exe.display().to_string())?;
        text(w!("InstallLocation"), exe.parent().unwrap().display().to_string())?;
        text(w!("UninstallString"), format!("\"{}\" --uninstall", exe.display()))?;
        text(w!("QuietUninstallString"), format!("\"{}\" --uninstall --quiet", exe.display()))?;
        number(w!("EstimatedSize"), std::fs::metadata(exe).map_or(0, |m| m.len() as u32 / 1024))?;
        number(w!("NoModify"), 1)?;
        number(w!("NoRepair"), 1)?;

        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(exe))?;
        if let Ok(path) = shortcut() {
            link.cast::<IPersistFile>()?.Save(&HSTRING::from(path.as_path()), true)?;
        }
        Ok(())
    }
}

pub fn uninstall(quiet: bool) -> Outcome {
    if !quiet && !ask("Gỡ My Taskbar? Taskbar Windows sẽ hiện lại.".into()) {
        return Ok(());
    }
    let exe = target()?;
    stop_running();
    let _ = autostart::disable();
    let _ = std::fs::remove_file(shortcut()?);
    let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, UNINSTALL) };
    // A running exe cannot delete itself: a hidden command does it a moment later. The folder goes only if empty.
    use std::os::windows::process::CommandExt;
    let line = format!(r#"/d /c "ping -n 3 127.0.0.1 >nul & del /q "{}" & rmdir "{}"""#, exe.display(), exe.parent().unwrap().display());
    std::process::Command::new("cmd.exe").raw_arg(line).current_dir(std::env::temp_dir()).creation_flags(CREATE_NO_WINDOW.0).spawn().map_err(|e| e.to_string())?;
    Ok(())
}
