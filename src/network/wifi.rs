//! The Wi-Fi networks in range, and joining one (the WLAN API).
//!
//! A known network is joined through the profile Windows has. A new one gets a profile here when
//! that takes a password at most (open, WPA2 and WPA3 personal); the others (a company's sign-in,
//! WEP) are left to Windows' own list.

use anyhow::{bail, Context, Result};
use windows::core::{GUID, PCWSTR};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, HANDLE};
use windows::Win32::NetworkManagement::WiFi::*;

/// What joining a network takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Security {
    Open,
    /// Open, yet encrypted (OWE).
    Enhanced,
    /// A password: WPA2, or WPA3.
    Wpa2,
    Wpa3,
    /// Anything Windows' own list handles better: a company's sign-in, WEP.
    Other,
}

impl Security {
    fn of(auth: DOT11_AUTH_ALGORITHM, secured: bool) -> Self {
        match auth {
            DOT11_AUTH_ALGO_80211_OPEN if !secured => Security::Open,
            DOT11_AUTH_ALGO_OWE => Security::Enhanced,
            DOT11_AUTH_ALGO_RSNA_PSK => Security::Wpa2,
            DOT11_AUTH_ALGO_WPA3_SAE => Security::Wpa3,
            _ => Security::Other,
        }
    }

    pub fn takes_password(self) -> bool {
        matches!(self, Security::Wpa2 | Security::Wpa3)
    }

    /// A padlock's worth.
    pub fn locked(self) -> bool {
        !matches!(self, Security::Open | Security::Enhanced)
    }
}

/// A network in range.
#[derive(Clone, Debug, PartialEq)]
pub struct Network {
    pub ssid: String,
    /// The name's own bytes: not always text.
    raw: Vec<u8>,
    /// Windows' profile for it, when it has one.
    profile: Option<String>,
    pub saved: bool,
    pub connected: bool,
    /// 0..=100.
    pub signal: u8,
    pub security: Security,
}

#[cfg(any(test, feature = "dev"))]
impl Network {
    pub(crate) fn sample(ssid: &str, signal: u8, saved: bool, connected: bool, security: Security) -> Self {
        Network { ssid: ssid.into(), raw: ssid.into(), profile: saved.then(|| ssid.to_string()), saved, connected, signal, security }
    }
}

/// Why the networks could not be listed.
pub(super) enum Refused {
    /// Location access is off: Windows keeps them from apps.
    Location,
    Other(u32),
}

/// The WLAN service's handle and this PC's adapter. Closed on drop, which ends its callbacks.
pub(super) struct Wifi {
    handle: HANDLE,
}

impl Drop for Wifi {
    fn drop(&mut self) {
        unsafe { WlanCloseHandle(self.handle, None) };
    }
}

/// A block the WLAN service allocated.
struct Block<T>(*mut T);

impl<T> Drop for Block<T> {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WlanFreeMemory(self.0 as *const _) };
        }
    }
}

/// `code` as a result.
fn check(code: u32, what: &'static str) -> Result<()> {
    if code != ERROR_SUCCESS.0 {
        bail!("{what}: error {code}");
    }
    Ok(())
}

/// The WLAN service's word, on a thread of its own.
unsafe extern "system" fn heard(data: *mut L2_NOTIFICATION_DATA, _: *mut core::ffi::c_void) {
    // A panic must not unwind into the service's code.
    let _ = std::panic::catch_unwind(|| {
        let Some(data) = (unsafe { data.as_ref() }) else { return };
        if data.NotificationSource != WLAN_NOTIFICATION_SOURCE_ACM {
            return;
        }
        let code = WLAN_NOTIFICATION_ACM(data.NotificationCode as i32);
        // The data ends in a profile's text of any length: only what comes before it is read.
        let whole = std::mem::offset_of!(WLAN_CONNECTION_NOTIFICATION_DATA, strProfileXml);
        if code == wlan_notification_acm_connection_complete && !data.pData.is_null() && data.dwDataSize as usize >= whole {
            let done = data.pData as *const WLAN_CONNECTION_NOTIFICATION_DATA;
            // It comes for a failure too, with its reason.
            let (ssid, reason) = unsafe { ((*done).dot11Ssid, (*done).wlanReasonCode) };
            super::ask(super::Ask::Joined(name_of(&ssid_bytes(&ssid)), reason == 0));
        } else if [
            wlan_notification_acm_scan_complete,
            wlan_notification_acm_scan_list_refresh,
            wlan_notification_acm_disconnected,
            wlan_notification_acm_interface_arrival,
            wlan_notification_acm_interface_removal,
            wlan_notification_acm_profile_change,
        ]
        .contains(&code)
        {
            super::changed();
        }
    });
}

fn ssid_bytes(ssid: &DOT11_SSID) -> Vec<u8> {
    ssid.ucSSID[..(ssid.uSSIDLength as usize).min(ssid.ucSSID.len())].to_vec()
}

fn name_of(raw: &[u8]) -> String {
    String::from_utf8_lossy(raw).into_owned()
}

impl Wifi {
    pub(super) fn open() -> Result<Self> {
        let mut handle = HANDLE::default();
        let mut version = 0u32;
        check(unsafe { WlanOpenHandle(2, None, &mut version, &mut handle) }, "WlanOpenHandle")?;
        let wifi = Wifi { handle };
        check(unsafe { WlanRegisterNotification(handle, WLAN_NOTIFICATION_SOURCE_ACM, true, Some(heard), None, None, None) }, "WlanRegisterNotification")?;
        Ok(wifi)
    }

    /// The adapter: the connected one of several.
    fn adapter(&self) -> Option<GUID> {
        let mut list = Block(std::ptr::null_mut());
        check(unsafe { WlanEnumInterfaces(self.handle, None, &mut list.0) }, "WlanEnumInterfaces").ok()?;
        let adapters = unsafe { std::slice::from_raw_parts(std::ptr::addr_of!((*list.0).InterfaceInfo) as *const WLAN_INTERFACE_INFO, (*list.0).dwNumberOfItems as usize) };
        adapters.iter().find(|a| a.isState == wlan_interface_state_connected).or(adapters.first()).map(|a| a.InterfaceGuid)
    }

    /// Look for networks again: the answer comes as a change.
    pub(super) fn scan(&self) {
        if let Some(adapter) = self.adapter() {
            unsafe { WlanScan(self.handle, &adapter, None, None, None) };
        }
    }

    /// The networks in range, the connected one first, then the known ones, then by strength.
    pub(super) fn networks(&self) -> std::result::Result<Vec<Network>, Refused> {
        let Some(adapter) = self.adapter() else { return Ok(Vec::new()) };
        let mut list = Block(std::ptr::null_mut());
        let code = unsafe { WlanGetAvailableNetworkList(self.handle, &adapter, 0, None, &mut list.0) };
        if code == ERROR_ACCESS_DENIED.0 {
            return Err(Refused::Location);
        }
        if code != ERROR_SUCCESS.0 || list.0.is_null() {
            return Err(Refused::Other(code));
        }
        let entries = unsafe { std::slice::from_raw_parts(std::ptr::addr_of!((*list.0).Network) as *const WLAN_AVAILABLE_NETWORK, (*list.0).dwNumberOfItems as usize) };
        let found = entries.iter().filter_map(|e| {
            let raw = ssid_bytes(&e.dot11Ssid);
            // A hidden network has no name to list; an ad hoc one is not joined from here.
            if raw.is_empty() || raw.iter().all(|b| *b == 0) || e.dot11BssType != dot11_BSS_type_infrastructure {
                return None;
            }
            let profile = crate::win::from_wide(&e.strProfileName);
            let saved = e.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0;
            Some(Network {
                ssid: name_of(&raw),
                raw,
                profile: Some(profile).filter(|p| saved && !p.is_empty()),
                saved,
                connected: e.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
                signal: e.wlanSignalQuality.min(100) as u8,
                security: Security::of(e.dot11DefaultAuthAlgorithm, e.bSecurityEnabled.as_bool()),
            })
        });
        Ok(merge(found.collect()))
    }

    /// Start joining `network`: `true` when a profile was made for it (to forget if it fails). How
    /// it ends comes as [`super::Ask::Joined`].
    pub(super) fn join(&self, network: &Network, password: Option<&str>) -> Result<bool> {
        let adapter = self.adapter().context("no Wi-Fi adapter")?;
        let (profile, made) = match &network.profile {
            Some(profile) => (profile.clone(), false),
            None => {
                let xml = profile_xml(network, password).context("a network only Windows' own list can join")?;
                self.save(&adapter, &xml)?;
                (network.ssid.clone(), true)
            }
        };
        let name = crate::win::wide(&profile);
        let parameters = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: PCWSTR(name.as_ptr()),
            dot11BssType: dot11_BSS_type_infrastructure,
            ..Default::default()
        };
        let begun = check(unsafe { WlanConnect(self.handle, &adapter, &parameters, None) }, "WlanConnect");
        if made && begun.is_err() {
            self.forget(&network.ssid);
        }
        begun.map(|()| made)
    }

    /// Give Windows a new profile, for everyone on this PC as Windows' own list does, or for this
    /// user where that is refused.
    fn save(&self, adapter: &GUID, xml: &str) -> Result<()> {
        let xml = crate::win::wide(xml);
        let mut code = 0;
        for flags in [0, WLAN_PROFILE_USER] {
            let mut reason = 0u32;
            // Never over a profile that is there.
            code = unsafe { WlanSetProfile(self.handle, adapter, flags, PCWSTR(xml.as_ptr()), None, false, None, &mut reason) };
            if code != ERROR_ACCESS_DENIED.0 {
                break;
            }
        }
        if code == ERROR_ALREADY_EXISTS.0 {
            return Err(NameTaken.into());
        }
        check(code, "WlanSetProfile")
    }

    /// Remove the profile named `ssid` (only ever one made here for a join that failed).
    pub(super) fn forget(&self, ssid: &str) {
        let Some(adapter) = self.adapter() else { return };
        let name = crate::win::wide(ssid);
        unsafe { WlanDeleteProfile(self.handle, &adapter, PCWSTR(name.as_ptr()), None) };
    }

    pub(super) fn leave(&self) {
        if let Some(adapter) = self.adapter() {
            unsafe { WlanDisconnect(self.handle, &adapter, None) };
        }
    }
}

/// Windows keeps a profile of that name, which does not fit the network in range.
#[derive(Debug)]
pub(super) struct NameTaken;

impl std::fmt::Display for NameTaken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a saved profile that does not fit it has its name")
    }
}

impl std::error::Error for NameTaken {}

/// One entry per name: Windows lists a known network twice (with its profile, and as seen).
fn merge(found: Vec<Network>) -> Vec<Network> {
    let mut list: Vec<Network> = Vec::new();
    for n in found {
        match list.iter_mut().find(|k| k.raw == n.raw) {
            Some(known) => {
                known.connected |= n.connected;
                known.signal = known.signal.max(n.signal);
                if !known.saved && n.saved {
                    known.saved = true;
                    known.profile = n.profile;
                    known.security = n.security;
                }
            }
            None => list.push(n),
        }
    }
    list.sort_by(|a, b| (b.connected, b.saved, b.signal).cmp(&(a.connected, a.saved, a.signal)).then_with(|| a.ssid.cmp(&b.ssid)));
    list
}

/// Whether Windows would take `password`: 8 to 63 printable ASCII characters, or a key's 64 hex
/// digits.
pub fn password_fits(password: &str) -> bool {
    (8..=63).contains(&password.len()) && password.bytes().all(|b| (0x20..0x7F).contains(&b)) || is_key(password)
}

fn is_key(password: &str) -> bool {
    password.len() == 64 && password.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The profile for a new network; `None` for one this does not join, or without its password.
fn profile_xml(network: &Network, password: Option<&str>) -> Option<String> {
    let (authentication, encryption) = match network.security {
        Security::Open => ("open", "none"),
        Security::Enhanced => ("OWE", "AES"),
        Security::Wpa2 => ("WPA2PSK", "AES"),
        Security::Wpa3 => ("WPA3SAE", "AES"),
        Security::Other => return None,
    };
    let key = if network.security.takes_password() {
        let password = password.filter(|p| password_fits(p))?;
        let kind = if is_key(password) { "networkKey" } else { "passPhrase" };
        format!("<sharedKey><keyType>{kind}</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>", escape(password))
    } else {
        String::new()
    };
    // A router speaking both WPA2 and WPA3: every access point of it can be used.
    let transition = if network.security == Security::Wpa3 { r#"<transitionMode xmlns="http://www.microsoft.com/networking/WLAN/profile/v4">true</transitionMode>"# } else { "" };
    let name = escape(&network.ssid);
    let hex: String = network.raw.iter().map(|b| format!("{b:02X}")).collect();
    Some(format!(
        r#"<?xml version="1.0"?><WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1"><name>{name}</name><SSIDConfig><SSID><hex>{hex}</hex></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>auto</connectionMode><MSM><security><authEncryption><authentication>{authentication}</authentication><encryption>{encryption}</encryption><useOneX>false</useOneX>{transition}</authEncryption>{key}</security></MSM></WLANProfile>"#
    ))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_network_listed_twice_is_one_and_the_connected_one_leads() {
        let list = merge(vec![
            Network::sample("Cafe", 90, false, false, Security::Open),
            Network::sample("Home", 40, false, false, Security::Wpa2),
            Network::sample("Home", 55, true, true, Security::Wpa2),
            Network::sample("Office", 20, true, false, Security::Other),
        ]);
        let names: Vec<&str> = list.iter().map(|n| n.ssid.as_str()).collect();
        assert_eq!(names, ["Home", "Office", "Cafe"]);
        assert!(list[0].saved && list[0].connected && list[0].signal == 55);
        assert_eq!(list[0].profile.as_deref(), Some("Home"));
    }

    #[test]
    fn a_password_is_checked_as_windows_would() {
        assert!(!password_fits("1234567"));
        assert!(password_fits("12345678"));
        assert!(password_fits(&"a".repeat(63)));
        assert!(!password_fits(&"z".repeat(64)), "64 characters are a key: hex only");
        assert!(password_fits(&"A1".repeat(32)));
        assert!(!password_fits("motdepassé"));
    }

    #[test]
    fn a_profile_escapes_what_is_typed_and_leaves_companies_to_windows() {
        let xml = profile_xml(&Network::sample("Tom & <Co>", 50, false, false, Security::Wpa3), Some("p<ss&w\"rd")).unwrap();
        assert!(xml.contains("<name>Tom &amp; &lt;Co&gt;</name>"), "{xml}");
        assert!(xml.contains("<keyMaterial>p&lt;ss&amp;w&quot;rd</keyMaterial>"), "{xml}");
        assert!(xml.contains("<hex>546F6D2026203C436F3E</hex>"), "{xml}");
        assert!(xml.contains("WPA3SAE") && xml.contains("transitionMode"));
        assert!(profile_xml(&Network::sample("Corp", 50, false, false, Security::Other), Some("password1")).is_none());
        assert!(profile_xml(&Network::sample("Home", 50, false, false, Security::Wpa2), None).is_none(), "no password, no profile");
        let open = profile_xml(&Network::sample("Cafe", 50, false, false, Security::Open), None).unwrap();
        assert!(!open.contains("sharedKey"));
    }
}
