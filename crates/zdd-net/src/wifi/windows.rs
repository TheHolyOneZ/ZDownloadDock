use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SERVICE_NOT_ACTIVE, ERROR_SUCCESS, HANDLE};
use windows_sys::Win32::NetworkManagement::WiFi::{
    DOT11_AUTH_ALGO_80211_OPEN, DOT11_AUTH_ALGO_RSNA, DOT11_AUTH_ALGO_RSNA_PSK, DOT11_AUTH_ALGO_WPA,
    DOT11_AUTH_ALGO_WPA_PSK, DOT11_AUTH_ALGO_WPA3_SAE, DOT11_CIPHER_ALGO_CCMP, DOT11_SSID, WLAN_AVAILABLE_NETWORK,
    WLAN_AVAILABLE_NETWORK_CONNECTED, WLAN_AVAILABLE_NETWORK_HAS_PROFILE, WLAN_AVAILABLE_NETWORK_LIST,
    WLAN_CONNECTION_ATTRIBUTES, WLAN_CONNECTION_PARAMETERS, WLAN_INTERFACE_INFO, WLAN_INTERFACE_INFO_LIST,
    WLAN_PROFILE_USER, WlanCloseHandle, WlanConnect, WlanDeleteProfile, WlanDisconnect, WlanEnumInterfaces,
    WlanFreeMemory, WlanGetAvailableNetworkList, WlanOpenHandle, WlanQueryInterface, WlanScan, WlanSetProfile,
    dot11_BSS_type_infrastructure, wlan_connection_mode_profile, wlan_interface_state_connected,
    wlan_interface_state_disconnected, wlan_interface_state_not_ready, wlan_intf_opcode_current_connection,
};
use windows_sys::core::GUID;

use super::{Place, Wifi, WifiError, WifiResult, tidy};

const VERSION: u32 = 2;
const SCAN_TAKES: Duration = Duration::from_secs(4);
const LOOK_AGAIN: Duration = Duration::from_millis(400);
const JOIN_WITHIN: Duration = Duration::from_secs(40);
const SETTLES: Duration = Duration::from_secs(8);

fn check(answer: u32) -> WifiResult<()> {
    match answer {
        ERROR_SUCCESS => Ok(()),
        ERROR_ACCESS_DENIED => Err(WifiError::NotAllowed),
        ERROR_SERVICE_NOT_ACTIVE => Err(WifiError::NoService),
        other => Err(WifiError::Other(std::io::Error::from_raw_os_error(other as i32).to_string())),
    }
}

struct Client(HANDLE);

impl Drop for Client {
    fn drop(&mut self) {
        unsafe { WlanCloseHandle(self.0, null()) };
    }
}

struct Given<T>(*mut T);

impl<T> Drop for Given<T> {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WlanFreeMemory(self.0.cast::<c_void>()) };
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn name_of(ssid: &DOT11_SSID) -> String {
    let length = (ssid.uSSIDLength as usize).min(ssid.ucSSID.len());
    String::from_utf8_lossy(&ssid.ucSSID[..length]).into_owned()
}

fn profile_of(network: &WLAN_AVAILABLE_NETWORK) -> String {
    let end = network.strProfileName.iter().position(|unit| *unit == 0).unwrap_or(network.strProfileName.len());
    String::from_utf16_lossy(&network.strProfileName[..end])
}

impl Client {
    fn open() -> WifiResult<Self> {
        let (mut agreed, mut handle) = (0, null_mut());
        check(unsafe { WlanOpenHandle(VERSION, null(), &mut agreed, &mut handle) })?;
        Ok(Self(handle))
    }

    fn adapter(&self) -> WifiResult<Option<WLAN_INTERFACE_INFO>> {
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = null_mut();
        check(unsafe { WlanEnumInterfaces(self.0, null(), &mut list) })?;
        let list = Given(list);
        if list.0.is_null() {
            return Ok(None);
        }
        let found = unsafe {
            let count = (*list.0).dwNumberOfItems as usize;
            std::slice::from_raw_parts((&raw const (*list.0).InterfaceInfo).cast::<WLAN_INTERFACE_INFO>(), count)
        };
        Ok(found.first().copied())
    }

    fn networks(&self, adapter: &GUID) -> WifiResult<Vec<WLAN_AVAILABLE_NETWORK>> {
        let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = null_mut();
        check(unsafe { WlanGetAvailableNetworkList(self.0, adapter, 0, null(), &mut list) })?;
        let list = Given(list);
        if list.0.is_null() {
            return Ok(Vec::new());
        }
        let found = unsafe {
            let count = (*list.0).dwNumberOfItems as usize;
            std::slice::from_raw_parts((&raw const (*list.0).Network).cast::<WLAN_AVAILABLE_NETWORK>(), count)
        };
        Ok(found.to_vec())
    }

    fn is_joined_to(&self, adapter: &GUID, name: &str) -> bool {
        let (mut size, mut data) = (0, null_mut::<c_void>());
        let answer = unsafe {
            WlanQueryInterface(
                self.0,
                adapter,
                wlan_intf_opcode_current_connection,
                null(),
                &mut size,
                &mut data,
                null_mut(),
            )
        };
        let data = Given(data.cast::<WLAN_CONNECTION_ATTRIBUTES>());
        if answer != ERROR_SUCCESS || data.0.is_null() || (size as usize) < size_of::<WLAN_CONNECTION_ATTRIBUTES>() {
            return false;
        }
        let now = unsafe { &*data.0 };
        now.isState == wlan_interface_state_connected && name_of(&now.wlanAssociationAttributes.dot11Ssid) == name
    }

    fn connect(&self, adapter: &GUID, profile: &str) -> WifiResult<()> {
        let profile = wide(profile);
        let wish = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: profile.as_ptr(),
            pDot11Ssid: null_mut(),
            pDesiredBssidList: null_mut(),
            dot11BssType: dot11_BSS_type_infrastructure,
            dwFlags: 0,
        };
        check(unsafe { WlanConnect(self.0, adapter, &wish, null()) })
    }

    fn wait_for(&self, adapter: &GUID, name: &str, fresh_password: bool) -> WifiResult<()> {
        let begun = Instant::now();
        while begun.elapsed() < JOIN_WITHIN {
            std::thread::sleep(LOOK_AGAIN);
            if self.is_joined_to(adapter, name) {
                return Ok(());
            }
            let ended = self.adapter()?.is_none_or(|now| now.isState == wlan_interface_state_disconnected);
            if ended && begun.elapsed() > SETTLES {
                return Err(if fresh_password { WifiError::WrongPassword } else { WifiError::OutOfReach });
            }
        }
        Err(WifiError::TooSlow)
    }
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn profile(network: &WLAN_AVAILABLE_NETWORK, name: &str, password: Option<&str>) -> String {
    let length = (network.dot11Ssid.uSSIDLength as usize).min(network.dot11Ssid.ucSSID.len());
    let hex: String = network.dot11Ssid.ucSSID[..length].iter().map(|byte| format!("{byte:02X}")).collect();
    let (method, cipher) = match network.dot11DefaultAuthAlgorithm {
        DOT11_AUTH_ALGO_WPA3_SAE => ("WPA3SAE", "AES"),
        DOT11_AUTH_ALGO_WPA_PSK if network.dot11DefaultCipherAlgorithm == DOT11_CIPHER_ALGO_CCMP => ("WPAPSK", "AES"),
        DOT11_AUTH_ALGO_WPA_PSK => ("WPAPSK", "TKIP"),
        _ if password.is_some() => ("WPA2PSK", "AES"),
        _ => ("open", "none"),
    };
    let key = password.map_or_else(String::new, |password| {
        format!(
            "<sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>",
            escaped(password)
        )
    });
    format!(
        "<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{name}</name>\
         <SSIDConfig><SSID><hex>{hex}</hex></SSID></SSIDConfig><connectionType>ESS</connectionType>\
         <connectionMode>auto</connectionMode><MSM><security><authEncryption><authentication>{method}</authentication>\
         <encryption>{cipher}</encryption><useOneX>false</useOneX></authEncryption>{key}</security></MSM></WLANProfile>",
        name = escaped(name)
    )
}

fn needs_account(network: &WLAN_AVAILABLE_NETWORK) -> bool {
    let known =
        [DOT11_AUTH_ALGO_80211_OPEN, DOT11_AUTH_ALGO_WPA_PSK, DOT11_AUTH_ALGO_RSNA_PSK, DOT11_AUTH_ALGO_WPA3_SAE];
    let account = [DOT11_AUTH_ALGO_WPA, DOT11_AUTH_ALGO_RSNA];
    account.contains(&network.dot11DefaultAuthAlgorithm)
        || (network.bSecurityEnabled != 0 && !known.contains(&network.dot11DefaultAuthAlgorithm))
}

fn look_now(scan: bool) -> WifiResult<Wifi> {
    let client = Client::open()?;
    let Some(adapter) = client.adapter()? else { return Ok(Wifi::default()) };
    if adapter.isState == wlan_interface_state_not_ready {
        return Ok(Wifi { has_adapter: true, is_on: false, places: Vec::new() });
    }
    if scan && unsafe { WlanScan(client.0, &adapter.InterfaceGuid, null(), null(), null()) } == ERROR_SUCCESS {
        std::thread::sleep(SCAN_TAKES);
    }
    let places = client.networks(&adapter.InterfaceGuid)?;
    let places = places.iter().map(|network| Place {
        name: name_of(&network.dot11Ssid),
        strength: network.wlanSignalQuality.min(100) as u8,
        locked: network.bSecurityEnabled != 0,
        needs_account: needs_account(network),
        saved: network.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0,
        joined: network.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
    });
    Ok(Wifi { has_adapter: true, is_on: true, places: tidy(places.collect()) })
}

fn join_now(name: &str, password: Option<&str>) -> WifiResult<()> {
    let client = Client::open()?;
    let adapter = client.adapter()?.ok_or(WifiError::NoAdapter)?.InterfaceGuid;
    let networks = client.networks(&adapter)?;
    let fits = || networks.iter().filter(|network| name_of(&network.dot11Ssid) == name);
    let network = fits().max_by_key(|network| network.wlanSignalQuality).ok_or(WifiError::OutOfReach)?;
    let saved = fits().map(profile_of).find(|profile| !profile.is_empty());
    if let (Some(saved), None) = (saved, password) {
        client.connect(&adapter, &saved)?;
        return client.wait_for(&adapter, name, false);
    }
    let xml = wide(&profile(network, name, password.filter(|_| network.bSecurityEnabled != 0)));
    let mut reason = 0;
    let made =
        unsafe { WlanSetProfile(client.0, &adapter, WLAN_PROFILE_USER, xml.as_ptr(), null(), 1, null(), &mut reason) };
    if made != ERROR_SUCCESS && reason != 0 {
        return Err(WifiError::WrongPassword);
    }
    check(made)?;
    let result = client.connect(&adapter, name).and_then(|()| client.wait_for(&adapter, name, password.is_some()));
    if result.is_err() {
        unsafe { WlanDeleteProfile(client.0, &adapter, wide(name).as_ptr(), null()) };
    }
    result
}

async fn aside<T: Send + 'static>(work: impl FnOnce() -> WifiResult<T> + Send + 'static) -> WifiResult<T> {
    tokio::task::spawn_blocking(work).await.unwrap_or_else(|error| Err(WifiError::Other(error.to_string())))
}

pub async fn look(scan: bool) -> WifiResult<Wifi> {
    aside(move || look_now(scan)).await
}

pub async fn join(name: &str, password: Option<&str>) -> WifiResult<()> {
    let (name, password) = (name.to_owned(), password.map(ToOwned::to_owned));
    aside(move || join_now(&name, password.as_deref())).await
}

pub async fn leave() -> WifiResult<()> {
    aside(|| {
        let client = Client::open()?;
        let adapter = client.adapter()?.ok_or(WifiError::NoAdapter)?.InterfaceGuid;
        check(unsafe { WlanDisconnect(client.0, &adapter, null()) })
    })
    .await
}
