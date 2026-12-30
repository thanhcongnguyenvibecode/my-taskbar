//! Icons, and small pictures of files, for the bar and the Start panel, read by a process of their own that ends when they are done. The shell keeps every icon it has
//! read for as long as the process lives, those above 48 px in 256x256: 44 MB for 200 apps at a scale of 150 %. It has a call
//! to give them up (`IImageList2::DiscardImages`), after which the process is as large as before.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::AsRawHandle;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{LazyLock, Mutex};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Memory::*;
use windows::Win32::UI::Shell::{SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY, SIIGBF_THUMBNAILONLY};

use super::apps::{pixels, shell_picture};
use super::tray::Image;

/// What the helper is started with; after it the size of the icons, and "bigger" if larger ones are welcome.
pub const FLAG: &str = "--icons";

/// Held while a helper is at work that ends right after: two at a time would take twice the memory.
pub static ALONE: Mutex<()> = Mutex::new(());

/// Goes before the name of a file whose contents are wanted as a picture. No name begins with it.
const PICTURE: char = '?';

/// The other end: a name per line comes in, the size and pixels of its icon go out. Ends when the bar closes the pipe or is gone.
pub fn serve(px: i32, bigger: bool) {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let mut out = std::io::stdout().lock();
    for name in std::io::stdin().lock().lines().map_while(Result::ok) {
        if write(&mut out, match name.strip_prefix(PICTURE) {
            Some(file) => picture_here(file, px),
            None => read_here(&name, px, bigger),
        }.as_ref()).is_err() {
            break;
        }
    }
}

fn read_here(name: &str, px: i32, bigger: bool) -> Option<Image> {
    let wic: IWICImagingFactory = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.ok()?;
    pixels(&shell_picture(&wic, name, px, if bigger { SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK } else { SIIGBF_ICONONLY })?)
}

/// What Windows shows in its folders. It keeps these on the disk: 0.6 ms, but much longer for a file nobody has looked at yet.
fn picture_here(file: &str, px: i32) -> Option<Image> {
    let wic: IWICImagingFactory = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.ok()?;
    pixels(&shell_picture(&wic, file, px, SIIGBF_THUMBNAILONLY)?)
}

/// No icon has a width of 0.
fn write(out: &mut impl Write, i: Option<&Image>) -> std::io::Result<()> {
    let (w, h) = i.map_or((0, 0), |i| (i.w, i.h));
    out.write_all(&w.to_le_bytes())?;
    out.write_all(&h.to_le_bytes())?;
    out.write_all(i.map_or(&[], |i| &i.px))?;
    out.flush()
}

fn read(from: &mut impl Read) -> std::io::Result<Option<Image>> {
    let mut number = || {
        let mut b = [0; 4];
        from.read_exact(&mut b).map(|_| u32::from_le_bytes(b))
    };
    let (w, h) = (number()?, number()?);
    if w == 0 {
        return Ok(None);
    }
    if w > 1024 || h > 1024 {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let mut px = vec![0; (w * h * 4) as usize];
    from.read_exact(&mut px)?;
    Ok(Some(Image { w, h, px }))
}

/// A helper stuck in a broken file would not notice that the bar is gone, and an update could not replace the exe.
pub fn end_with_us(child: &Child) {
    // Closed by Windows when this process ends, however that happens.
    static JOB: LazyLock<Option<usize>> = LazyLock::new(|| unsafe {
        let job = CreateJobObjectW(None, None).ok()?;
        let mut how = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        how.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, &how as *const _ as _, size_of_val(&how) as u32).ok()?;
        Some(job.0 as usize)
    });
    if let Some(job) = *JOB {
        let _ = unsafe { AssignProcessToJobObject(HANDLE(job as _), HANDLE(child.as_raw_handle())) };
    }
}

struct Helper(Child, ChildStdin, BufReader<ChildStdout>);

impl Helper {
    fn start(px: i32, bigger: bool) -> Option<Helper> {
        // The tests are another program.
        let exe = std::env::current_exe().ok().filter(|_| !cfg!(test))?;
        let mut child = Command::new(exe).args([FLAG, &px.to_string(), if bigger { "bigger" } else { "" }]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        end_with_us(&child);
        let (to, from) = (child.stdin.take()?, child.stdout.take()?);
        Some(Helper(child, to, BufReader::new(from)))
    }

    fn icon(&mut self, name: &str) -> std::io::Result<Option<Image>> {
        self.1.write_all(format!("{name}\n").as_bytes())?;
        read(&mut self.2)
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        // Nothing to save, and an icon handler of some program could keep it from ending.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Give back what the heaps hold on to but do not use, after work that took much for a while.
pub fn tidy_memory() {
    let how = [1u32, 0]; // HEAP_OPTIMIZE_RESOURCES_INFORMATION: version, flags
    let _ = unsafe { HeapSetInformation(None, HeapOptimizeResources, Some(&how as *const _ as _), size_of_val(&how)) };
}

/// Reads icons for as long as it lives. The helper starts with the first one.
pub struct Icons {
    px: i32,
    /// Better too large than scaled up. Not for hundreds of them.
    bigger: bool,
    helper: Option<Option<Helper>>,
}

impl Icons {
    pub fn new(px: i32, bigger: bool) -> Icons {
        Icons { px, bigger, helper: None }
    }

    /// Ends the helper until there is something to read again.
    pub fn rest(&mut self) {
        self.helper = None;
    }

    /// What is in `file`, if Windows can show that. Can take seconds.
    pub fn picture(&mut self, file: &str) -> Option<Image> {
        let (px, bigger) = (self.px, self.bigger);
        let helper = self.helper.get_or_insert_with(|| Helper::start(px, bigger));
        let picture = helper.as_mut()?.icon(&format!("{PICTURE}{file}"));
        if picture.is_err() {
            self.helper = None; // it fell over that file: a new one for the next
        }
        picture.ok()?
    }

    /// Takes some milliseconds. `name`: anything the shell can name.
    pub fn read(&mut self, name: &str) -> Option<Image> {
        let (px, bigger) = (self.px, self.bigger);
        let helper = self.helper.get_or_insert_with(|| Helper::start(px, bigger));
        match helper.as_mut().map(|h| h.icon(name)) {
            Some(Ok(icon)) => icon,
            // Better with more memory than without icons.
            _ => {
                *helper = None;
                read_here(name, px, bigger)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn through_the_pipe() {
        let icon = Image { w: 2, h: 1, px: vec![1, 2, 3, 4, 5, 6, 7, 8] };
        let mut pipe = vec![];
        write(&mut pipe, Some(&icon)).unwrap();
        write(&mut pipe, None).unwrap();
        let mut from = &pipe[..];
        assert!(read(&mut from).unwrap() == Some(icon));
        assert!(read(&mut from).unwrap().is_none());
        assert!(read(&mut from).is_err(), "the helper is gone");
        assert!(read(&mut &[255u8; 100][..]).is_err(), "nonsense");
    }
}
