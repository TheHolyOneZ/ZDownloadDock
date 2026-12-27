use std::collections::HashMap;
use std::time::Duration;

use zbus::proxy::MethodFlags;
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Proxy, Variant};

use super::{Place, Wifi, WifiError, WifiResult, tidy};

const SERVICE: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const POINT: &str = "org.freedesktop.NetworkManager.AccessPoint";
const SETTINGS: &str = "org.freedesktop.NetworkManager.Settings";
const SAVED: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const KIND: &str = "802-11-wireless";
const SECURITY: &str = "802-11-wireless-security";

const IS_WIFI: u32 = 2;
const PRIVACY: u32 = 0x1;
const PSK: u32 = 0x100;
const ACCOUNT: u32 = 0x200;
const SAE: u32 = 0x400;
const OPEN_BUT_ENCRYPTED: u32 = 0x800;
const JOINED: u32 = 2;
const ENDED: u32 = 4;
const NO_SECRETS: u32 = 7;
const SUPPLICANT_LEFT: u32 = 8;
const SUPPLICANT_FAILED: u32 = 10;
const NOT_FOUND: u32 = 53;
const SCAN_TAKES: Duration = Duration::from_secs(4);
const LOOK_AGAIN: Duration = Duration::from_millis(300);
const JOIN_WITHIN: Duration = Duration::from_secs(45);

type Group = HashMap<String, OwnedVariant>;

fn trouble(error: &zbus::Error) -> WifiError {
    let zbus::Error::MethodError(name, text, _) = error else { return WifiError::NoService };
    let name = name.as_str();
    if name.ends_with("ServiceUnknown") || name.ends_with("NameHasNoOwner") {
        WifiError::NoService
    } else if name.contains("PermissionDenied") || name.contains("NotAuthorized") || name.ends_with("AccessDenied") {
        WifiError::NotAllowed
    } else {
        WifiError::Other(text.clone().unwrap_or_else(|| name.to_owned()))
    }
}

struct Manager {
    bus: Connection,
}

struct Point {
    path: OwnedObjectPath,
    name: Vec<u8>,
    strength: u8,
    privacy: bool,
    keys: u32,
}

impl Point {
    fn needs_account(&self) -> bool {
        self.keys & ACCOUNT != 0 && self.keys & (PSK | SAE) == 0
    }

    fn is_locked(&self) -> bool {
        (self.privacy || self.keys != 0) && self.keys != OPEN_BUT_ENCRYPTED
    }
}

impl Manager {
    async fn open() -> WifiResult<Self> {
        let bus = Connection::system().await.map_err(|_| WifiError::NoService)?;
        Ok(Self { bus })
    }

    async fn proxy<'a>(&self, path: &'a str, interface: &'a str) -> WifiResult<Proxy<'a>> {
        Proxy::new(&self.bus, SERVICE, path, interface).await.map_err(|error| trouble(&error))
    }

    async fn get<T>(&self, path: &str, interface: &str, name: &str) -> WifiResult<T>
    where
        T: TryFrom<OwnedVariant>,
    {
        let answer = self.bus.call_method(Some(SERVICE), path, Some(PROPERTIES), "Get", &(interface, name)).await;
        let answer = answer.map_err(|error| trouble(&error))?;
        let value: OwnedVariant = answer.body().deserialize().map_err(|error| WifiError::Other(error.to_string()))?;
        T::try_from(value).map_err(|_| WifiError::Other(format!("{name} has an unknown form")))
    }

    async fn adapter(&self) -> WifiResult<Option<OwnedObjectPath>> {
        let root = self.proxy(ROOT, SERVICE).await?;
        let devices: Vec<OwnedObjectPath> = root.call("GetDevices", &()).await.map_err(|error| trouble(&error))?;
        for device in devices {
            if self.get::<u32>(device.as_str(), DEVICE, "DeviceType").await? == IS_WIFI {
                return Ok(Some(device));
            }
        }
        Ok(None)
    }

    async fn points(&self, adapter: &OwnedObjectPath) -> WifiResult<Vec<Point>> {
        let wireless = self.proxy(adapter.as_str(), WIRELESS).await?;
        let paths: Vec<OwnedObjectPath> =
            wireless.call("GetAllAccessPoints", &()).await.map_err(|error| trouble(&error))?;
        let mut points = Vec::new();
        for path in paths {
            if let Ok(point) = self.point(path).await {
                points.push(point);
            }
        }
        Ok(points)
    }

    async fn point(&self, path: OwnedObjectPath) -> WifiResult<Point> {
        let at = path.as_str();
        let name = self.get(at, POINT, "Ssid").await?;
        let strength = self.get(at, POINT, "Strength").await?;
        let flags: u32 = self.get(at, POINT, "Flags").await?;
        let wpa: u32 = self.get(at, POINT, "WpaFlags").await?;
        let rsn: u32 = self.get(at, POINT, "RsnFlags").await?;
        let keys = (wpa | rsn) & (PSK | ACCOUNT | SAE | OPEN_BUT_ENCRYPTED);
        Ok(Point { name, strength, privacy: flags & PRIVACY != 0, keys, path })
    }

    async fn saved(&self) -> WifiResult<Vec<(Vec<u8>, OwnedObjectPath)>> {
        let settings = self.proxy("/org/freedesktop/NetworkManager/Settings", SETTINGS).await?;
        let paths: Vec<OwnedObjectPath> =
            settings.call("ListConnections", &()).await.map_err(|error| trouble(&error))?;
        let mut saved = Vec::new();
        for path in paths {
            let one = self.proxy(path.as_str(), SAVED).await?;
            let Ok(groups) = one.call::<_, _, HashMap<String, Group>>("GetSettings", &()).await else { continue };
            let name = groups.get(KIND).and_then(|group| group.get("ssid")).cloned();
            if let Some(name) = name.and_then(|name| Vec::<u8>::try_from(name).ok()) {
                drop(one);
                saved.push((name, path));
            }
        }
        Ok(saved)
    }

    async fn joined(&self, adapter: &OwnedObjectPath) -> Option<OwnedObjectPath> {
        let path: OwnedObjectPath = self.get(adapter.as_str(), WIRELESS, "ActiveAccessPoint").await.ok()?;
        (path.as_str() != "/").then_some(path)
    }

    async fn forget(&self, saved: &OwnedObjectPath) {
        if let Ok(one) = self.proxy(saved.as_str(), SAVED).await {
            let _ = one.call::<_, _, ()>("Delete", &()).await;
        }
    }

    async fn wait_for(&self, active: &OwnedObjectPath, adapter: &OwnedObjectPath) -> WifiResult<()> {
        let begun = tokio::time::Instant::now();
        while begun.elapsed() < JOIN_WITHIN {
            match self.get::<u32>(active.as_str(), ACTIVE, "State").await {
                Ok(JOINED) => return Ok(()),
                Ok(state) if state < ENDED => tokio::time::sleep(LOOK_AGAIN).await,
                _ => {
                    let reason: (u32, u32) =
                        self.get(adapter.as_str(), DEVICE, "StateReason").await.unwrap_or_default();
                    return Err(match reason.1 {
                        NO_SECRETS | SUPPLICANT_LEFT | SUPPLICANT_FAILED => WifiError::WrongPassword,
                        NOT_FOUND => WifiError::OutOfReach,
                        other => WifiError::Other(format!("reason {other}")),
                    });
                }
            }
        }
        Err(WifiError::TooSlow)
    }

    async fn call<T>(&self, method: &str, body: &(impl serde::Serialize + zbus::DynamicType)) -> WifiResult<T>
    where
        T: for<'d> zbus::wire::DynamicDeserialize<'d>,
    {
        let root = self.proxy(ROOT, SERVICE).await?;
        let answer = root.call_with_flags(method, MethodFlags::ALLOW_INTERACTIVE_AUTH, body).await;
        answer.map_err(|error| trouble(&error))?.ok_or(WifiError::TooSlow)
    }
}

pub async fn look(scan: bool) -> WifiResult<Wifi> {
    let manager = Manager::open().await?;
    let Some(adapter) = manager.adapter().await? else { return Ok(Wifi::default()) };
    let is_on: bool = manager.get(ROOT, SERVICE, "WirelessEnabled").await?;
    if !is_on {
        return Ok(Wifi { has_adapter: true, is_on, places: Vec::new() });
    }
    if scan {
        let wireless = manager.proxy(adapter.as_str(), WIRELESS).await?;
        if wireless.call::<_, _, ()>("RequestScan", &(HashMap::<&str, Variant<'_>>::new(),)).await.is_ok() {
            tokio::time::sleep(SCAN_TAKES).await;
        }
    }
    let saved = manager.saved().await.unwrap_or_default();
    let joined = manager.joined(&adapter).await;
    let places = manager.points(&adapter).await?.into_iter().map(|point| Place {
        strength: point.strength.min(100),
        locked: point.is_locked(),
        needs_account: point.needs_account(),
        saved: saved.iter().any(|(name, _)| *name == point.name),
        joined: joined.as_ref() == Some(&point.path),
        name: String::from_utf8_lossy(&point.name).into_owned(),
    });
    Ok(Wifi { has_adapter: true, is_on, places: tidy(places.collect()) })
}

pub async fn join(name: &str, password: Option<&str>) -> WifiResult<()> {
    let manager = Manager::open().await?;
    let adapter = manager.adapter().await?.ok_or(WifiError::NoAdapter)?;
    let points = manager.points(&adapter).await?;
    let fits = points.into_iter().filter(|point| String::from_utf8_lossy(&point.name) == name);
    let point = fits.max_by_key(|point| point.strength).ok_or(WifiError::OutOfReach)?;
    let known: Vec<OwnedObjectPath> =
        manager.saved().await?.into_iter().filter(|(saved, _)| *saved == point.name).map(|(_, path)| path).collect();
    if let (Some(saved), None) = (known.first(), password) {
        let active: OwnedObjectPath = manager.call("ActivateConnection", &(saved, &adapter, &point.path)).await?;
        return manager.wait_for(&active, &adapter).await;
    }
    let mut groups: HashMap<&str, HashMap<&str, Variant<'_>>> = HashMap::new();
    let mut own = HashMap::from([("id", Variant::from(name)), ("type", Variant::from(KIND))]);
    if let Ok(user) = std::env::var("USER") {
        own.insert("permissions", Variant::from(vec![format!("user:{user}:")]));
    }
    groups.insert("connection", own);
    groups.insert(KIND, HashMap::from([("ssid", Variant::from(point.name.clone()))]));
    if let Some(password) = password.filter(|_| point.is_locked()) {
        let method = if point.keys & PSK == 0 && point.keys & SAE != 0 { "sae" } else { "wpa-psk" };
        groups.insert(SECURITY, HashMap::from([("key-mgmt", Variant::from(method)), ("psk", Variant::from(password))]));
    }
    let (made, active): (OwnedObjectPath, OwnedObjectPath) =
        manager.call("AddAndActivateConnection", &(groups, &adapter, &point.path)).await?;
    let result = manager.wait_for(&active, &adapter).await;
    if result.is_err() {
        manager.forget(&made).await;
    } else {
        for old in &known {
            manager.forget(old).await;
        }
    }
    result
}

pub async fn leave() -> WifiResult<()> {
    let manager = Manager::open().await?;
    let adapter = manager.adapter().await?.ok_or(WifiError::NoAdapter)?;
    let device = manager.proxy(adapter.as_str(), DEVICE).await?;
    let answer = device.call_with_flags::<_, _, ()>("Disconnect", MethodFlags::ALLOW_INTERACTIVE_AUTH, &()).await;
    answer.map(|_| ()).map_err(|error| trouble(&error))
}
