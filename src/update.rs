//! Over-the-air updates from the project's GitHub releases. Checked once a day; installed only when the user asks.
//! A release is: a tag such as v1.2.0 with the asset MyTaskbar-Setup.exe (see scripts/release.ps1).

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, Ordering::SeqCst};
use std::time::Duration;

use windows::Data::Json::JsonObject;
use windows::Win32::Foundation::*;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::*;

/// Posted to the bar when `label` or `available` changed.
pub const WM_UPDATE: u32 = WM_APP + 4;
const VERSION: &str = env!("CARGO_PKG_VERSION");
const ASSET: &str = "MyTaskbar-Setup.exe";
const DAY: Duration = Duration::from_secs(24 * 3600);
/// Far above any real answer; stops a wrong server from filling the memory.
const MAX: usize = 64 << 20;

#[derive(Clone, Debug, PartialEq)]
struct Release {
    version: String,
    url: String,
    sha256: String,
}

#[derive(Clone)]
enum State {
    Idle,
    Checking,
    Current,
    Available(Release),
    Downloading(String),
    Failed(String),
}

static STATE: Mutex<State> = Mutex::new(State::Idle);
static BAR: AtomicIsize = AtomicIsize::new(0);

fn set(s: State) {
    *STATE.lock().unwrap() = s;
    let _ = unsafe { PostMessageW(Some(HWND(BAR.load(SeqCst) as _)), WM_UPDATE, WPARAM(0), LPARAM(0)) };
}

pub fn available() -> bool {
    matches!(*STATE.lock().unwrap(), State::Available(_))
}

/// The menu row.
pub fn label() -> String {
    match &*STATE.lock().unwrap() {
        State::Idle => format!("Kiểm tra cập nhật ({VERSION})"),
        State::Checking => "Đang kiểm tra...".into(),
        State::Current => format!("Đã là bản mới nhất ({VERSION})"),
        State::Available(r) => format!("Cập nhật lên {}", r.version),
        State::Downloading(v) => format!("Đang tải bản {v}..."),
        State::Failed(e) => format!("Lỗi cập nhật: {e}"),
    }
}

/// The menu row was clicked: check, or install what was found.
pub fn advance() {
    let now = STATE.lock().unwrap().clone();
    match now {
        State::Checking | State::Downloading(_) => {}
        State::Available(r) => {
            set(State::Downloading(r.version.clone()));
            std::thread::spawn(move || {
                // On success the installer closes this process.
                if let Err(e) = install(&r) {
                    set(State::Failed(e));
                }
            });
        }
        _ => {
            set(State::Checking);
            std::thread::spawn(|| match check() {
                Ok(Some(r)) => set(State::Available(r)),
                Ok(None) => set(State::Current),
                Err(e) => set(State::Failed(e)),
            });
        }
    }
}

pub fn start(bar: HWND) {
    BAR.store(bar.0 as isize, SeqCst);
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(20)); // not while Windows is still starting
        loop {
            // Silent unless there is something new.
            if let Ok(Some(r)) = check()
                && !matches!(*STATE.lock().unwrap(), State::Downloading(_))
            {
                set(State::Available(r));
            }
            std::thread::sleep(DAY);
        }
    });
}

/// Where to ask. Test builds point elsewhere: `set UPDATE_API=http://localhost:8000/latest.json` before cargo build.
fn api() -> String {
    match option_env!("UPDATE_API") {
        Some(u) => u.into(),
        None => env!("CARGO_PKG_REPOSITORY").replace("https://github.com/", "https://api.github.com/repos/") + "/releases/latest",
    }
}

fn check() -> std::result::Result<Option<Release>, String> {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let text = String::from_utf8(get(&api())?).map_err(|_| "trả lời không hợp lệ")?;
    let r = release(&text).map_err(|_| "không có bộ cài hợp lệ")?;
    Ok(newer(&r.version, VERSION).then_some(r))
}

/// GitHub's answer. The asset must carry its SHA-256, or it is not used.
fn release(json: &str) -> Result<Release> {
    let r = JsonObject::Parse(&HSTRING::from(json))?;
    let get = |o: &JsonObject, k: &str| o.GetNamedString(&HSTRING::from(k)).map(|s| s.to_string());
    let assets = r.GetNamedArray(h!("assets"))?;
    for i in 0..assets.Size()? {
        let a = assets.GetObjectAt(i)?;
        if get(&a, "name")? == ASSET {
            let digest = get(&a, "digest")?;
            let sha256 = digest.strip_prefix("sha256:").filter(|h| h.len() == 64).ok_or(Error::from(E_INVALIDARG))?;
            return Ok(Release { version: get(&r, "tag_name")?.trim_start_matches('v').into(), url: get(&a, "browser_download_url")?, sha256: sha256.to_lowercase() });
        }
    }
    Err(E_INVALIDARG.into())
}

fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| v.split('.').map(|p| p.parse().ok()).collect::<Option<Vec<u32>>>();
    // Anything that is not plain numbers (a beta tag) is never offered.
    matches!((parts(a), parts(b)), (Some(a), Some(b)) if a > b)
}

fn sha256(data: &[u8]) -> String {
    let mut out = [0u8; 32];
    let _ = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) };
    out.iter().map(|b| format!("{b:02x}")).collect()
}

fn install(r: &Release) -> std::result::Result<(), String> {
    let exe = get(&r.url)?;
    if sha256(&exe) != r.sha256 {
        return Err("tệp tải về bị hỏng".into());
    }
    let dir = std::env::temp_dir().join("my-taskbar-update");
    let file = dir.join(ASSET);
    std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&file, exe)).map_err(|e| e.to_string())?;
    crate::setup::start_detached(&file, "--install").map_err(|e| e.message())
}

struct Handle(*mut c_void);

impl Handle {
    fn new(h: *mut c_void) -> std::result::Result<Handle, String> {
        if h.is_null() { Err(offline()) } else { Ok(Handle(h)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn offline() -> String {
    "không kết nối được".into()
}

fn get(url: &str) -> std::result::Result<Vec<u8>, String> {
    let secure = url.starts_with("https://");
    // Plain http only for test builds.
    if !secure && option_env!("UPDATE_API").is_none() {
        return Err("địa chỉ không an toàn".into());
    }
    let (host, path) = url.split_once("://").and_then(|u| u.1.split_once('/')).ok_or("địa chỉ sai")?;
    let (host, port) = match host.split_once(':') {
        Some((h, p)) => (h, p.parse().map_err(|_| "địa chỉ sai")?),
        None => (host, if secure { 443 } else { 80 }),
    };
    unsafe {
        let session = Handle::new(WinHttpOpen(w!("my-taskbar"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        let _ = WinHttpSetTimeouts(session.0, 10_000, 10_000, 20_000, 20_000);
        let server = Handle::new(WinHttpConnect(session.0, &HSTRING::from(host), port, 0))?;
        let flags = if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let request = Handle::new(WinHttpOpenRequest(server.0, w!("GET"), &HSTRING::from(format!("/{path}")), None, None, std::ptr::null(), flags))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(|_| offline())?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(|_| offline())?;
        let (mut status, mut size) = (0u32, 4u32);
        WinHttpQueryHeaders(request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut status as *mut _ as _), &mut size, std::ptr::null_mut()).map_err(|_| offline())?;
        match status {
            200 => {}
            404 => return Err("chưa có bản phát hành".into()),
            n => return Err(format!("máy chủ báo {n}")),
        }
        let (mut out, mut part) = (vec![], vec![0u8; 64 << 10]);
        loop {
            let mut n = 0;
            WinHttpReadData(request.0, part.as_mut_ptr() as _, part.len() as u32, &mut n).map_err(|_| offline())?;
            if n == 0 {
                return Ok(out);
            }
            out.extend_from_slice(&part[..n as usize]);
            if out.len() > MAX {
                return Err("tệp quá lớn".into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(newer("1.0.1", "1.0.0") && newer("1.10.0", "1.9.9") && newer("2.0.0", "1.99.0"));
        assert!(!newer("1.0.0", "1.0.0") && !newer("0.9.9", "1.0.0"));
        assert!(!newer("2.0.0-beta", "1.0.0") && !newer("", "1.0.0"));
    }

    #[test]
    fn releases_need_a_digest() {
        let json = |digest: &str| format!(r#"{{"tag_name":"v1.2.0","assets":[{{"name":"other.zip"}},{{"name":"MyTaskbar-Setup.exe","browser_download_url":"https://x/y.exe"{digest}}}]}}"#);
        let sha = "A".repeat(64);
        let r = release(&json(&format!(r#","digest":"sha256:{sha}""#))).unwrap();
        assert_eq!(r, Release { version: "1.2.0".into(), url: "https://x/y.exe".into(), sha256: sha.to_lowercase() });
        assert!(release(&json("")).is_err());
        assert!(release(&json(r#","digest":"sha256:12""#)).is_err());
        assert!(release("not json").is_err());
    }

    #[test]
    fn hash() {
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
