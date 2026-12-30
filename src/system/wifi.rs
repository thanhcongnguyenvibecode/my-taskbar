//! The Wi-Fi networks around, and connecting to one. Only looked at while their page is open: Windows treats the list
//! as a location, and may ask the user about it the first time.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, HANDLE};
use windows::Win32::NetworkManagement::WiFi::*;
use windows::core::*;

/// How a network is protected: names of the authentication and cipher in a profile.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lock {
    /// Needs no password.
    Open(&'static str, &'static str),
    Key(&'static str, &'static str),
    /// Accounts, certificates, old WEP: left to Windows.
    Other,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Network {
    /// Not always text.
    pub ssid: Vec<u8>,
    pub name: String,
    /// 1 to 4.
    pub bars: u32,
    pub lock: Lock,
    /// The profile Windows has for it, or empty.
    profile: String,
    pub connected: bool,
}

impl Network {
    pub fn saved(&self) -> bool {
        !self.profile.is_empty()
    }
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Nearby {
    pub networks: Vec<Network>,
    /// Windows does not let us see them: location is off.
    pub blocked: bool,
    pub joining: Option<Vec<u8>>,
    /// The last one that did not work, and whether the password seems to be why.
    pub failed: Option<(Vec<u8>, bool)>,
}

/// What to do with the profile if the connection fails.
enum Undo {
    Nothing,
    Delete,
    Restore(HSTRING),
}

struct Attempt {
    ssid: Vec<u8>,
    profile: String,
    undo: Undo,
    since: Instant,
}

pub struct Wifi {
    handle: HANDLE,
    device: GUID,
    attempt: Option<Attempt>,
    failed: Option<(Vec<u8>, bool)>,
    scanned: Option<Instant>,
    /// As last shown: what is there stays in its place.
    order: Vec<Vec<u8>>,
}

/// The profile of the last connection that was made or given up, and why (0: made).
static HEARD: Mutex<Option<(String, u32)>> = Mutex::new(None);
/// Without news for this long it did not work.
const PATIENCE: Duration = Duration::from_secs(30);
const SCAN: Duration = Duration::from_secs(15);

unsafe extern "system" fn hear(n: *mut L2_NOTIFICATION_DATA, _: *mut core::ffi::c_void) {
    unsafe {
        let n = &*n;
        if n.NotificationSource == WLAN_NOTIFICATION_SOURCE_ACM && n.NotificationCode == wlan_notification_acm_connection_complete.0 as u32 && n.dwDataSize as usize >= size_of::<WLAN_CONNECTION_NOTIFICATION_DATA>() && !n.pData.is_null() {
            let d = &*(n.pData as *const WLAN_CONNECTION_NOTIFICATION_DATA);
            *HEARD.lock().unwrap() = Some((text(&d.strProfileName), d.wlanReasonCode));
        }
    }
}

fn text(t: &[u16]) -> String {
    String::from_utf16_lossy(&t[..t.iter().position(|c| *c == 0).unwrap_or(t.len())])
}

impl Drop for Wifi {
    fn drop(&mut self) {
        unsafe { WlanCloseHandle(self.handle, None) };
    }
}

impl Wifi {
    /// `None`: no such device.
    pub fn open() -> Option<Wifi> {
        unsafe {
            let (mut version, mut handle) = (0, HANDLE::default());
            if WlanOpenHandle(2, None, &mut version, &mut handle) != 0 {
                return None;
            }
            let mut w = Wifi { handle, device: GUID::zeroed(), attempt: None, failed: None, scanned: None, order: vec![] };
            let mut list = std::ptr::null_mut();
            if WlanEnumInterfaces(handle, None, &mut list) != 0 {
                return None;
            }
            let first = ((*list).dwNumberOfItems > 0).then(|| (*list).InterfaceInfo[0].InterfaceGuid);
            WlanFreeMemory(list as _);
            w.device = first?;
            WlanRegisterNotification(handle, WLAN_NOTIFICATION_SOURCE_ACM, false, Some(hear), None, None, None);
            Some(w)
        }
    }

    pub fn look(&mut self) -> Nearby {
        if self.scanned.is_none_or(|t| t.elapsed() > SCAN) {
            self.scanned = Some(Instant::now());
            unsafe { WlanScan(self.handle, &self.device, None, None, None) };
        }
        let (mut networks, blocked) = self.list();
        arrange(&mut networks, &self.order);
        self.order = networks.iter().map(|n| n.ssid.clone()).collect();
        self.settle(&networks);
        Nearby { networks, blocked, joining: self.attempt.as_ref().map(|a| a.ssid.clone()), failed: self.failed.clone() }
    }

    fn list(&self) -> (Vec<Network>, bool) {
        unsafe {
            let mut list = std::ptr::null_mut();
            let r = WlanGetAvailableNetworkList(self.handle, &self.device, 0, None, &mut list);
            if r != 0 || list.is_null() {
                return (vec![], r == ERROR_ACCESS_DENIED.0);
            }
            let all = std::slice::from_raw_parts(&raw const (*list).Network as *const WLAN_AVAILABLE_NETWORK, (*list).dwNumberOfItems as usize);
            let networks = all.iter().filter(|n| n.dot11Ssid.uSSIDLength > 0 && n.dot11BssType == dot11_BSS_type_infrastructure).map(network).collect();
            WlanFreeMemory(list as _);
            (networks, false)
        }
    }

    /// See whether the connection being made is there, or given up.
    fn settle(&mut self, networks: &[Network]) {
        let Some(a) = &self.attempt else { return };
        let heard = HEARD.lock().unwrap().take_if(|h| h.0 == a.profile).map(|h| h.1);
        let there = networks.iter().any(|n| n.connected && n.ssid == a.ssid);
        match heard {
            Some(WLAN_REASON_CODE_SUCCESS) => self.attempt = None,
            Some(why) => self.fail((WLAN_REASON_CODE_MSMSEC_BASE..=WLAN_REASON_CODE_MSMSEC_MAX).contains(&why)),
            None if there => self.attempt = None,
            None if a.since.elapsed() > PATIENCE => self.fail(false),
            None => {}
        }
    }

    /// Leave no profile behind with a password that does not work.
    fn fail(&mut self, key: bool) {
        let Some(a) = self.attempt.take() else { return };
        match a.undo {
            Undo::Nothing => {}
            Undo::Delete => drop(unsafe { WlanDeleteProfile(self.handle, &self.device, &HSTRING::from(&a.profile), None) }),
            Undo::Restore(xml) => drop(self.save(&xml)),
        }
        self.failed = Some((a.ssid, key));
    }

    fn save(&self, xml: &HSTRING) -> bool {
        let mut why = 0;
        unsafe { WlanSetProfile(self.handle, &self.device, 0, xml, PCWSTR::null(), true, None, &mut why) == 0 }
    }

    fn profile(&self, name: &str) -> Option<HSTRING> {
        unsafe {
            let mut xml = PWSTR::null();
            if WlanGetProfile(self.handle, &self.device, &HSTRING::from(name), None, &mut xml, None, None) != 0 {
                return None;
            }
            let copy = HSTRING::from_wide(xml.as_wide());
            WlanFreeMemory(xml.0 as _);
            Some(copy)
        }
    }

    /// Connect, with a new password unless `key` is empty.
    pub fn join(&mut self, ssid: &[u8], key: &str) {
        // The one before may still be on its way: this one takes its place.
        self.fail(false);
        self.failed = None;
        let Some(n) = self.list().0.into_iter().filter(|n| n.ssid == ssid).max_by_key(Network::saved) else {
            self.failed = Some((ssid.to_vec(), false));
            return;
        };
        let profile = if n.saved() { n.profile.clone() } else { n.name.clone() };
        let mut undo = Undo::Nothing;
        let mut ready = true;
        if !n.saved() || !key.is_empty() {
            undo = self.profile(&profile).map_or(Undo::Delete, Undo::Restore);
            ready = describe(&profile, ssid, n.lock, key).is_some_and(|xml| self.save(&xml.into()));
        }
        if !ready {
            self.failed = Some((ssid.to_vec(), false));
            return;
        }
        *HEARD.lock().unwrap() = None;
        let name = HSTRING::from(&profile);
        let how = WLAN_CONNECTION_PARAMETERS { wlanConnectionMode: wlan_connection_mode_profile, strProfile: PCWSTR(name.as_ptr()), dot11BssType: dot11_BSS_type_infrastructure, ..Default::default() };
        let r = unsafe { WlanConnect(self.handle, &self.device, &how, None) };
        self.attempt = Some(Attempt { ssid: ssid.to_vec(), profile, undo, since: Instant::now() });
        if r != 0 {
            self.fail(false);
        }
    }

    pub fn leave(&self) {
        unsafe { WlanDisconnect(self.handle, &self.device, None) };
    }

    /// The panel is closed: wait for the connection being made, so that a wrong password is not kept.
    pub fn finish(&mut self) {
        while self.attempt.is_some() {
            std::thread::sleep(Duration::from_millis(200));
            let networks = self.list().0;
            self.settle(&networks);
        }
    }
}

fn network(n: &WLAN_AVAILABLE_NETWORK) -> Network {
    let ssid = n.dot11Ssid.ucSSID[..(n.dot11Ssid.uSSIDLength as usize).min(32)].to_vec();
    let cipher = match n.dot11DefaultCipherAlgorithm {
        DOT11_CIPHER_ALGO_TKIP => "TKIP",
        DOT11_CIPHER_ALGO_GCMP_256 => "GCMP256",
        _ => "AES",
    };
    let lock = match n.dot11DefaultAuthAlgorithm {
        DOT11_AUTH_ALGO_80211_OPEN if !n.bSecurityEnabled.as_bool() => Lock::Open("open", "none"),
        DOT11_AUTH_ALGO_OWE => Lock::Open("OWE", cipher),
        DOT11_AUTH_ALGO_WPA_PSK => Lock::Key("WPAPSK", cipher),
        DOT11_AUTH_ALGO_RSNA_PSK => Lock::Key("WPA2PSK", cipher),
        DOT11_AUTH_ALGO_WPA3_SAE => Lock::Key("WPA3SAE", cipher),
        _ => Lock::Other,
    };
    Network {
        name: String::from_utf8_lossy(&ssid).into_owned(),
        ssid,
        bars: (n.wlanSignalQuality / 25 + 1).min(4),
        lock,
        profile: if n.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0 { text(&n.strProfileName) } else { String::new() },
        connected: n.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
    }
}

/// Each network once, the connected one first. The others stay where they were and new ones go below, so that nothing
/// runs from under the mouse; the first time the strongest come first.
fn arrange(all: &mut Vec<Network>, order: &[Vec<u8>]) {
    // Windows lists a network again for each profile, and may list it without.
    all.sort_by_key(|n| (n.ssid.clone(), !n.connected, !n.saved(), 4 - n.bars));
    all.dedup_by(|b, a| a.ssid == b.ssid);
    all.sort_by_key(|n| (!n.connected, order.iter().position(|s| *s == n.ssid).unwrap_or(usize::MAX), !n.saved(), 4 - n.bars));
}

/// Can this be a password? Windows wants 8 to 63 plain characters.
pub fn fits(key: &str) -> bool {
    (8..=63).contains(&key.len()) && plain(key)
}

/// No accents: a Vietnamese keyboard puts them in unasked.
pub fn plain(key: &str) -> bool {
    key.chars().all(|c| matches!(c, ' '..='~'))
}

/// A profile as Windows keeps them. It encrypts the password itself.
fn describe(name: &str, ssid: &[u8], lock: Lock, key: &str) -> Option<String> {
    let (auth, cipher, secret) = match lock {
        Lock::Open(a, c) => (a, c, String::new()),
        Lock::Key(a, c) if fits(key) => (a, c, format!("<sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>", escape(key))),
        _ => return None,
    };
    let hex: String = ssid.iter().map(|b| format!("{b:02X}")).collect();
    Some(format!(
        "<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{}</name><SSIDConfig><SSID><hex>{hex}</hex></SSID></SSIDConfig>\
         <connectionType>ESS</connectionType><connectionMode>auto</connectionMode><MSM><security><authEncryption><authentication>{auth}</authentication><encryption>{cipher}</encryption>\
         <useOneX>false</useOneX></authEncryption>{secret}</security></MSM></WLANProfile>",
        escape(name)
    ))
}

fn escape(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(test)]
pub fn sample(name: &str, bars: u32, lock: Lock, saved: bool, connected: bool) -> Network {
    Network { ssid: name.into(), name: name.into(), bars, lock, profile: if saved { name.into() } else { String::new() }, connected }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: Lock = Lock::Key("WPA2PSK", "AES");

    #[test]
    fn networks_keep_their_places() {
        let names = |all: &[Network]| all.iter().map(|n| n.name.clone()).collect::<Vec<_>>();
        let mut all = vec![sample("far", 1, KEY, false, false), sample("near", 4, KEY, false, false), sample("home", 3, KEY, false, false), sample("home", 3, KEY, true, true)];
        arrange(&mut all, &[]);
        assert_eq!(names(&all), ["home", "near", "far"]);
        assert!(all[0].connected && all[0].saved());
        // "far" is close now, and another one is there.
        let order: Vec<_> = all.iter().map(|n| n.ssid.clone()).collect();
        let mut all = vec![sample("new", 4, KEY, true, false), sample("far", 4, KEY, false, false), sample("near", 1, KEY, false, false), sample("home", 3, KEY, true, true)];
        arrange(&mut all, &order);
        assert_eq!(names(&all), ["home", "near", "far", "new"]);
    }

    #[test]
    fn profiles() {
        let xml = describe("A & B", b"A & B", KEY, "a<b>c&d 1").unwrap();
        assert!(xml.contains("<name>A &amp; B</name>") && xml.contains("<hex>4120262042</hex>") && xml.contains("<keyMaterial>a&lt;b&gt;c&amp;d 1</keyMaterial>"));
        assert!(!describe("x", b"x", Lock::Open("open", "none"), "").unwrap().contains("sharedKey"));
        assert!(describe("x", b"x", KEY, "short").is_none());
        assert!(describe("x", b"x", Lock::Other, "long enough").is_none());
        assert!(!fits("mật khẩu dài") && fits("12345678") && !fits(&"1".repeat(64)));
    }

    /// Whatever this PC has, looking does no harm.
    #[test]
    #[ignore]
    fn around_here() {
        match Wifi::open() {
            None => println!("no Wi-Fi here"),
            Some(mut w) => println!("{:#?}", w.look()),
        }
    }
}
