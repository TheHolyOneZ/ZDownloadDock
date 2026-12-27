use std::io;
use std::net::{IpAddr, SocketAddr};

use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::{TcpSocket, TcpStream};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    pub device: String,
    pub index: u32,
    pub v4: bool,
    pub v6: bool,
    pub source: Option<IpAddr>,
}

impl Route {
    pub fn can_reach(&self, address: &SocketAddr) -> bool {
        address.ip().is_loopback() || if address.is_ipv4() { self.v4 } else { self.v6 }
    }
}

pub async fn connect(route: Option<&Route>, address: SocketAddr) -> io::Result<TcpStream> {
    let Some(route) = route.filter(|route| !address.ip().is_loopback() || route.source.is_some()) else {
        return TcpStream::connect(address).await;
    };
    let socket = Socket::new(Domain::for_address(address), Type::STREAM, Some(Protocol::TCP))?;
    socket.set_nonblocking(true)?;
    if !address.ip().is_loopback() {
        bind_device(&socket, route, address.is_ipv4())?;
    }
    if let Some(source) = route.source.filter(|source| source.is_ipv4() == address.is_ipv4()) {
        socket.bind(&SocketAddr::new(source, 0).into())?;
    }
    TcpSocket::from_std_stream(socket.into()).connect(address).await
}

#[cfg(target_os = "linux")]
fn bind_device(socket: &Socket, route: &Route, _v4: bool) -> io::Result<()> {
    socket.bind_device(Some(route.device.as_bytes()))
}

#[cfg(windows)]
fn bind_device(socket: &Socket, route: &Route, v4: bool) -> io::Result<()> {
    use std::os::windows::io::AsRawSocket;

    use windows_sys::Win32::Networking::WinSock::{
        IP_UNICAST_IF, IPPROTO_IP, IPPROTO_IPV6, IPV6_UNICAST_IF, SOCKET, setsockopt,
    };

    let (level, option, value) = if v4 {
        (IPPROTO_IP, IP_UNICAST_IF, route.index.to_be())
    } else {
        (IPPROTO_IPV6, IPV6_UNICAST_IF, route.index)
    };
    let bytes = value.to_ne_bytes();
    let result =
        unsafe { setsockopt(socket.as_raw_socket() as SOCKET, level, option, bytes.as_ptr(), bytes.len() as i32) };
    if result == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}
