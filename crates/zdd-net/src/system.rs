#[cfg(target_os = "linux")]
pub(crate) use linux::{kind, metered, replies_blocked};
#[cfg(windows)]
pub(crate) use windows_side::{kind, metered, replies_blocked};

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::HashMap;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    use netdev::Interface;
    use zbus::{Connection, OwnedObjectPath, Proxy, block_on};

    use crate::AdapterKind;

    const MANAGER: &str = "org.freedesktop.NetworkManager";
    const PHONE_DRIVERS: [&str; 5] = ["rndis_host", "cdc_ether", "cdc_ncm", "cdc_eem", "ipheth"];
    const VPN_NAMES: [&str; 8] = ["tun", "tap", "wg", "ppp", "proton", "nordlynx", "mullvad", "tailscale"];
    const YES: u32 = 1;
    const PROBABLY: u32 = 3;
    const STRICT: u8 = 1;

    static SYSTEM_BUS: Mutex<Option<Connection>> = Mutex::new(None);

    pub(crate) fn kind(interface: &Interface) -> AdapterKind {
        let name = interface.name.as_str();
        let place = Path::new("/sys/class/net").join(name);
        let named = |names: &[&str]| names.iter().any(|start| name.starts_with(start));
        if place.join("wireless").exists() || place.join("phy80211").exists() {
            return AdapterKind::Wifi;
        }
        if place.join("tun_flags").exists() || named(&VPN_NAMES) || type_of(&place, "wireguard") {
            return AdapterKind::Vpn;
        }
        if type_of(&place, "wwan") || name.starts_with("wwan") {
            return AdapterKind::Mobile;
        }
        if !place.join("device").exists() {
            return AdapterKind::Virtual;
        }
        match driver(&place) {
            Some(driver) if PHONE_DRIVERS.contains(&driver.as_str()) => AdapterKind::Phone,
            _ => AdapterKind::Ethernet,
        }
    }

    fn type_of(place: &Path, wanted: &str) -> bool {
        fs::read_to_string(place.join("uevent"))
            .is_ok_and(|text| text.lines().any(|line| line.strip_prefix("DEVTYPE=") == Some(wanted)))
    }

    fn driver(place: &Path) -> Option<String> {
        let link: PathBuf = fs::read_link(place.join("device/driver")).ok()?;
        Some(link.file_name()?.to_string_lossy().into_owned())
    }

    pub(crate) fn replies_blocked(name: &str) -> bool {
        let level = |name: &str| {
            let place = Path::new("/proc/sys/net/ipv4/conf").join(name).join("rp_filter");
            fs::read_to_string(place).ok().and_then(|text| text.trim().parse::<u8>().ok()).unwrap_or(0)
        };
        level("all").max(level(name)) == STRICT
    }

    pub(crate) fn metered() -> impl Fn(&str) -> bool {
        let seen: Mutex<HashMap<String, bool>> = Mutex::default();
        move |name: &str| {
            let mut seen = seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            *seen.entry(name.to_owned()).or_insert_with(|| is_metered(name))
        }
    }

    fn is_metered(name: &str) -> bool {
        match ask(name) {
            Ok(metered) => metered,
            Err(error) => {
                if matches!(error, zbus::Error::InputOutput(_)) {
                    *SYSTEM_BUS.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
                }
                false
            }
        }
    }

    fn ask(name: &str) -> zbus::Result<bool> {
        let bus = {
            let mut kept = SYSTEM_BUS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            match kept.as_ref() {
                Some(bus) => bus.clone(),
                None => kept.insert(block_on(Connection::system())?).clone(),
            }
        };
        block_on(async {
            let manager = Proxy::new(&bus, MANAGER, "/org/freedesktop/NetworkManager", MANAGER).await?;
            let device: OwnedObjectPath = manager.call("GetDeviceByIpIface", &(name,)).await?;
            let device = Proxy::new(&bus, MANAGER, device, "org.freedesktop.NetworkManager.Device").await?;
            let answer: u32 = device.get_property("Metered").await?;
            Ok(matches!(answer, YES | PROBABLY))
        })
    }
}

#[cfg(windows)]
mod windows_side {
    use std::collections::HashSet;

    use netdev::Interface;
    use netdev::interface::types::InterfaceType;
    use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};

    use crate::AdapterKind;

    const VPN_WORDS: [&str; 7] = ["vpn", "wireguard", "wintun", "tap-", "tunnel", "openvpn", "tailscale"];
    const VIRTUAL_WORDS: [&str; 5] = ["hyper-v", "virtualbox", "vmware", "loopback", "virtual"];
    const PHONE_WORDS: [&str; 3] = ["remote ndis", "rndis", "apple mobile device"];

    pub(crate) fn kind(interface: &Interface) -> AdapterKind {
        let text = interface.description.as_deref().unwrap_or_default().to_lowercase();
        let says = |words: &[&str]| words.iter().any(|word| text.contains(word));
        match interface.if_type {
            _ if says(&PHONE_WORDS) => AdapterKind::Phone,
            InterfaceType::Tunnel | InterfaceType::Ppp | InterfaceType::ProprietaryVirtual => AdapterKind::Vpn,
            _ if says(&VPN_WORDS) => AdapterKind::Vpn,
            _ if says(&VIRTUAL_WORDS) => AdapterKind::Virtual,
            InterfaceType::Wireless80211 => AdapterKind::Wifi,
            InterfaceType::Wwan | InterfaceType::Wwanpp | InterfaceType::Wwanpp2 => AdapterKind::Mobile,
            _ => AdapterKind::Ethernet,
        }
    }

    pub(crate) fn replies_blocked(_name: &str) -> bool {
        false
    }

    pub(crate) fn metered() -> impl Fn(&str) -> bool {
        let costly = costly().unwrap_or_else(|error| {
            tracing::debug!(%error, "Windows did not say which connections are metered");
            HashSet::new()
        });
        move |name: &str| costly.contains(&name.trim_matches(['{', '}']).to_lowercase())
    }

    fn costly() -> windows::core::Result<HashSet<String>> {
        let mut found = HashSet::new();
        for profile in NetworkInformation::GetConnectionProfiles()? {
            let cost = profile.GetConnectionCost()?.NetworkCostType()?;
            if cost == NetworkCostType::Fixed || cost == NetworkCostType::Variable {
                let id = profile.NetworkAdapter()?.NetworkAdapterId()?;
                found.insert(format!("{id:?}").to_lowercase());
            }
        }
        Ok(found)
    }
}
