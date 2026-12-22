//! "Start with Windows": the per-user Run key.

use std::path::Path;

use windows::Win32::System::Registry::*;
use windows::core::*;

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const NAME: PCWSTR = w!("My Taskbar");

pub fn enabled() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, NAME, RRF_RT_REG_SZ, None, None, None) }.is_ok()
}

pub fn enable(exe: &Path) -> Result<()> {
    // Quoted: the path may hold spaces.
    let exe = HSTRING::from(format!("\"{}\"", exe.display()));
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(exe.as_ptr() as _), (exe.len() as u32 + 1) * 2) }.ok()
}

pub fn disable() -> Result<()> {
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME) }.ok()
}
