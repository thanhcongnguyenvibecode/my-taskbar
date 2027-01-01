//! Files dragged onto the bar. Resting on an app brings its window up, to drop the file inside it; letting go on the
//! icon opens the file with that app, which is what dropping on its shortcut does. And files dragged out of the Start panel.

use std::cell::{Cell, RefCell};

use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, PostMessageW, SM_SWAPBUTTON, WM_APP};
use windows::core::*;

/// Posted while something is dragged over the bar: wparam 0 = it left or was dropped, 1 = it is over the screen point
/// in lparam, 2 = the same, with files.
pub const WM_DRAG: u32 = WM_APP + 5;

/// Posted when what `give` had the mouse carry is dropped, or not.
pub const WM_GIVEN: u32 = WM_APP + 16;

thread_local! {
    /// What opens a file dropped right now: the bar keeps this up to date.
    static TARGET: RefCell<Option<App>> = const { RefCell::new(None) };
}

struct App {
    launch: String,
    exe: String,
}

/// `launch` as the shell knows the app, and its exe if known.
pub fn set_target(app: Option<(&str, &str)>) {
    // Explorer is a place to drop things into, not a program to open them with.
    let app = app.filter(|a| !a.1.ends_with(r"\explorer.exe"));
    TARGET.set(app.map(|a| App { launch: a.0.into(), exe: a.1.into() }));
}

#[implement(IDropTarget)]
struct Target {
    bar: HWND,
    files: Cell<bool>,
    last: Cell<POINTL>,
}

/// Needs `OleInitialize` on this thread.
pub fn accept(bar: HWND) -> Result<()> {
    let target: IDropTarget = Target { bar, files: Cell::new(false), last: Cell::new(POINTL { x: i32::MIN, y: 0 }) }.into();
    unsafe { RegisterDragDrop(bar, &target) }
}

pub fn refuse(bar: HWND) {
    let _ = unsafe { RevokeDragDrop(bar) };
}

const FILES: FORMATETC = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };

impl Target {
    fn post(&self, kind: usize, p: POINTL) {
        let l = (p.x as u16 as isize) | ((p.y as u16 as isize) << 16);
        let _ = unsafe { PostMessageW(Some(self.bar), WM_DRAG, WPARAM(kind), LPARAM(l)) };
    }

    /// Tell the source a copy, or else a link, was made: never a move, which would make it delete the original.
    fn effect(&self, allowed: DROPEFFECT) -> DROPEFFECT {
        if !self.files.get() || TARGET.with_borrow(|t| t.is_none()) {
            DROPEFFECT_NONE
        } else if allowed.contains(DROPEFFECT_COPY) {
            DROPEFFECT_COPY
        } else {
            allowed & DROPEFFECT_LINK
        }
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, p: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.files.set(data.as_ref().is_some_and(|d| unsafe { d.QueryGetData(&FILES) }.is_ok()));
        self.last.set(POINTL { x: i32::MIN, y: 0 });
        self.DragOver(MODIFIERKEYS_FLAGS(0), p, effect)
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, p: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        if self.last.replace(*p) != *p {
            self.post(1 + self.files.get() as usize, *p);
        }
        unsafe { *effect = self.effect(*effect) };
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        self.post(0, POINTL::default());
        Ok(())
    }

    fn Drop(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.post(0, POINTL::default());
        let done = unsafe { self.effect(*effect) };
        if let (Some(app), Some(data), true) = (TARGET.take(), data.as_ref(), done != DROPEFFECT_NONE) {
            let files = files(data)?;
            // Starting an app can take long: neither the bar nor the source waits for it.
            std::thread::spawn(move || unsafe {
                let _ = OleInitialize(None);
                if let Err(e) = open_with(&app, &files) {
                    super::warn(format!("Không mở được tệp bằng ứng dụng này: {}", e.message()));
                }
            });
        }
        unsafe { *effect = done };
        Ok(())
    }
}

/// The left button is down: have the mouse carry the file `path`, to be dropped into any app. The caller must be the thread
/// whose window was pressed. Dragging is a loop of its own, so another thread does it, or the bar would stand still and could
/// not bring up the window to drop into.
pub fn give(bar: HWND, path: String) {
    let (bar, pressed) = (bar.0 as isize, unsafe { GetCurrentThreadId() });
    std::thread::spawn(move || unsafe {
        let me = GetCurrentThreadId();
        if OleInitialize(None).is_ok() {
            // The state of the button, and the right to follow the mouse, are those of the thread that was pressed.
            let _ = AttachThreadInput(me, pressed, true);
            let _ = carry(&path);
            let _ = AttachThreadInput(me, pressed, false);
            OleUninitialize();
        }
        let _ = PostMessageW(Some(HWND(bar as _)), WM_GIVEN, WPARAM(0), LPARAM(0));
    });
}

fn carry(path: &str) -> Result<()> {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        // The same as from a folder of Explorer: every app that takes files knows it.
        let data: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
        let left = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
        // Let go meanwhile: it would be dropped right here.
        if GetAsyncKeyState(left.0 as i32) >= 0 {
            return Ok(());
        }
        // Never a move: the file stays where it is.
        SHDoDragDrop(None, &data, None, DROPEFFECT_COPY | DROPEFFECT_LINK).map(|_| ())
    }
}

fn files(data: &IDataObject) -> Result<Vec<HSTRING>> {
    unsafe {
        let mut medium = data.GetData(&FILES)?;
        let drop = HDROP(medium.u.hGlobal.0);
        let files = (0..DragQueryFileW(drop, u32::MAX, None))
            .map(|i| {
                let mut path = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                let n = DragQueryFileW(drop, i, Some(&mut path)) as usize;
                HSTRING::from_wide(&path[..n])
            })
            .collect();
        ReleaseStgMedium(&mut medium);
        Ok(files)
    }
}

fn open_with(app: &App, files: &[HSTRING]) -> Result<()> {
    let ids: Vec<*const ITEMIDLIST> = files.iter().map(|f| unsafe { ILCreateFromPathW(f) } as *const ITEMIDLIST).filter(|p| !p.is_null()).collect();
    let items = unsafe { SHCreateShellItemArrayFromIDLists(&ids) };
    ids.iter().for_each(|p| unsafe { ILFree(Some(*p)) });
    let items = items?;
    if let Some(aumid) = app.launch.strip_prefix("shell:AppsFolder\\")
        && (app.exe.is_empty() || app.exe.contains(r"\windowsapps\"))
    {
        // Store apps have no shortcut or exe to drop on.
        return unsafe {
            let start: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_ALL)?;
            start.ActivateForFile(&HSTRING::from(aumid), &items, w!("open")).map(drop)
        };
    }
    drop_on(&app.launch, &items, true).or_else(|e| if app.exe.is_empty() { Err(e) } else { drop_on(&app.exe, &items, true) })
}

/// Drop on a shortcut or an exe, the way Explorer would. Not `really`: only ask whether it would take them.
fn drop_on(name: &str, items: &IShellItemArray, really: bool) -> Result<()> {
    unsafe {
        let data: IDataObject = items.BindToHandler(None, &BHID_DataObject)?;
        let app: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(name), None)?;
        let target: IDropTarget = app.BindToHandler(None, &BHID_SFUIObject)?;
        let (keys, at) = (MODIFIERKEYS_FLAGS(1), POINTL::default()); // left button held
        let all = DROPEFFECT_COPY | DROPEFFECT_LINK | DROPEFFECT_MOVE;
        let mut effect = all;
        target.DragEnter(&data, keys, at, &mut effect)?;
        if effect == DROPEFFECT_NONE || !really {
            target.DragLeave()?;
            return if effect == DROPEFFECT_NONE { Err(Error::new(E_FAIL, "ứng dụng không nhận loại tệp này")) } else { Ok(()) };
        }
        effect = all;
        target.Drop(&data, keys, at, &mut effect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_exe_takes_files_and_a_folder_of_nothing_does_not() {
        unsafe {
            let _ = OleInitialize(None);
            let id = ILCreateFromPathW(w!(r"C:\Windows\win.ini")) as *const ITEMIDLIST;
            let items = SHCreateShellItemArrayFromIDLists(&[id]).unwrap();
            assert!(drop_on(r"C:\Windows\System32\cmd.exe", &items, false).is_ok());
            assert!(drop_on(r"C:\no such app.exe", &items, false).is_err());
        }
    }
}
