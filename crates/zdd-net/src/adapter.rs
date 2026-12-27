use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use netdev::Interface;

use crate::{Route, system};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdapterKind {
    Ethernet,
    Wifi,
    Mobile,
    Phone,
    Vpn,
    Virtual,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adapter {
    pub key: String,
    pub name: String,
    pub kind: AdapterKind,
    pub index: u32,
    pub v4: Option<Ipv4Addr>,
    pub v6: Option<Ipv6Addr>,
    pub router: Option<String>,
    pub reaches_out: bool,
    pub is_default: bool,
    pub metered: bool,
    pub replies_blocked: bool,
    pub link_speed: Option<u64>,
}

impl Adapter {
    pub fn route(&self) -> Route {
        Route {
            device: self.key.clone(),
            index: self.index,
            v4: self.v4.is_some() && !(self.replies_blocked && self.v6.is_some()),
            v6: self.v6.is_some(),
            source: if cfg!(windows) { self.v4.map(IpAddr::V4) } else { None },
        }
    }
}

pub fn adapters() -> Vec<Adapter> {
    let metered = system::metered();
    let mut found: Vec<Adapter> = netdev::get_interfaces()
        .into_iter()
        .filter(|interface| !interface.is_loopback())
        .filter_map(|interface| read(&interface, &metered))
        .collect();
    found.sort_by(|a, b| b.is_default.cmp(&a.is_default).then_with(|| a.key.cmp(&b.key)));
    found
}

fn read(interface: &Interface, metered: &dyn Fn(&str) -> bool) -> Option<Adapter> {
    let kind = system::kind(interface);
    let up = interface.is_up() && (interface.is_oper_up() || kind == AdapterKind::Vpn);
    let v4 = interface.ipv4_addrs().into_iter().find(|address| up && !address.is_link_local());
    let v6 = interface.ipv6_addrs().into_iter().find(|address| up && is_global(address));
    let gateway = interface.gateway.as_ref();
    let has_router = gateway.is_some_and(|gateway| !gateway.ipv4.is_empty() || !gateway.ipv6.is_empty());
    if kind == AdapterKind::Virtual && !has_router {
        return None;
    }
    let router =
        gateway.filter(|gateway| gateway.mac_addr.octets() != [0; 6]).map(|gateway| gateway.mac_addr.to_string());
    let addressed = v4.is_some() || v6.is_some();
    let is_default = interface.default && addressed;
    Some(Adapter {
        key: interface.name.clone(),
        name: interface.friendly_name.clone().unwrap_or_else(|| interface.name.clone()),
        kind,
        index: interface.index,
        v4,
        v6,
        router,
        reaches_out: addressed && (has_router || (kind == AdapterKind::Vpn && interface.default)),
        is_default,
        metered: addressed && metered(&interface.name),
        replies_blocked: !is_default && v4.is_some() && system::replies_blocked(&interface.name),
        link_speed: interface
            .receive_speed
            .or(interface.transmit_speed)
            .filter(|speed| *speed > 0 && *speed < u64::MAX),
    })
}

fn is_global(address: &Ipv6Addr) -> bool {
    let first = address.segments()[0];
    !address.is_loopback() && !address.is_unspecified() && first & 0xffc0 != 0xfe80 && first & 0xfe00 != 0xfc00
}
