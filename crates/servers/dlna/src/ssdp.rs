//! How the devices of the local network find the server (SSDP): it answers their search on the multicast group, and announces
//! itself there. A container on Docker's own network hears none of it: it needs the host's.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use laravel::container::singleton;
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::UdpSocket;

use crate::description::{CONNECTIONS, DEVICE, DIRECTORY, REGISTRAR, udn};
use larafin_settings::Dlna;

const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);

const PORT: u16 = 1900;

/// The seconds a device may count on an announcement, and the time between two of them, as Jellyfin's.
const LASTS: u32 = 1800;

const EVERY: Duration = Duration::from_secs(180);

/// Whether the listener runs: the first tick starts it, later ticks do nothing.
struct Listening {
    started: AtomicBool,
}

#[singleton]
async fn listening() -> laravel::Result<Listening> {
    Ok(Listening { started: AtomicBool::new(false) })
}

/// What the server is searched and announced as.
fn names() -> [String; 6] {
    let device = format!("uuid:{}", udn());
    ["upnp:rootdevice", &device, DEVICE, DIRECTORY, CONNECTIONS, REGISTRAR].map(str::to_owned)
}

fn unique(name: &str) -> String {
    let device = format!("uuid:{}", udn());
    if name == device { device } else { format!("{device}::{name}") }
}

/// The names of the server a search message asks for; none for any other message.
fn asked(message: &str) -> Vec<String> {
    if !message.starts_with("M-SEARCH ") {
        return Vec::new();
    }
    let header = |name: &str| message.lines().filter_map(|l| l.split_once(':')).find(|(n, _)| n.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim());
    if header("MAN").is_none_or(|man| man.trim_matches('"') != "ssdp:discover") {
        return Vec::new();
    }
    let target = header("ST").unwrap_or_default();
    names().into_iter().filter(|name| target == "ssdp:all" || target == name).collect()
}

fn about(location: &str) -> String {
    format!("CACHE-CONTROL: max-age={LASTS}\r\nLOCATION: {location}\r\nSERVER: {}/1.0 UPnP/1.0 Larafin/{}\r\n", std::env::consts::OS, env!("CARGO_PKG_VERSION"))
}

/// The address of the server's description for `peer`: the one this machine speaks to it from.
async fn location(config: &Dlna, peer: SocketAddr) -> laravel::Result<String> {
    let address = match config.address.parse::<IpAddr>() {
        Ok(address) => address,
        Err(_) => {
            let route = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
            route.connect(peer).await?;
            route.local_addr()?.ip()
        }
    };
    Ok(format!("http://{address}:{}/dlna/description.xml", config.port))
}

/// Other programs of the machine may listen on the port too: it is shared.
fn socket(config: &Dlna) -> std::io::Result<UdpSocket> {
    let interface = config.address.parse().unwrap_or(Ipv4Addr::UNSPECIFIED);
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    #[cfg(unix)]
    socket.set_reuse_port(true)?;
    socket.set_nonblocking(true)?;
    socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, PORT)).into())?;
    socket.join_multicast_v4(&GROUP, &interface)?;
    if interface != Ipv4Addr::UNSPECIFIED {
        socket.set_multicast_if_v4(&interface)?;
    }
    socket.set_multicast_ttl_v4(4)?;
    UdpSocket::from_std(socket.into())
}

/// The first tick of the server starts listening, when DLNA is on; a port that cannot be had is logged, not fatal.
pub async fn start() -> laravel::Result<()> {
    let config = laravel::config().section::<Dlna>().clone();
    if config.user.is_empty() || laravel::resolve::<Listening>().await?.started.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let socket = match socket(&config) {
        Ok(socket) => socket,
        Err(error) => {
            tracing::error!(%error, "dlna: not listening for searches");
            return Ok(());
        }
    };
    tracing::info!(port = config.port, "dlna: on");
    laravel::task::spawn(async move {
        let group = SocketAddr::from((GROUP, PORT));
        let mut buffer = [0; 2048];
        let mut next = tokio::time::interval(EVERY);
        loop {
            tokio::select! {
                _ = next.tick() => {
                    if let Err(error) = announce(&socket, &config, group).await {
                        tracing::warn!(%error, "dlna: not announced");
                    }
                }
                heard = socket.recv_from(&mut buffer) => match heard {
                    Ok((length, peer)) => {
                        let names = asked(&String::from_utf8_lossy(&buffer[..length]));
                        // Never an address outside: the answer is longer than the question.
                        if !names.is_empty() && larafin_accounts::private(peer.ip()) && let Err(error) = answer(&socket, &config, peer, &names).await {
                            tracing::warn!(%error, "dlna: search not answered");
                        }
                    }
                    Err(error) => {
                        tracing::error!(%error, "dlna: receive failed");
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                }
            }
        }
    });
    Ok(())
}

async fn answer(socket: &UdpSocket, config: &Dlna, peer: SocketAddr, names: &[String]) -> laravel::Result<()> {
    let about = about(&location(config, peer).await?);
    for name in names {
        let message = format!("HTTP/1.1 200 OK\r\n{about}EXT:\r\nST: {name}\r\nUSN: {}\r\n\r\n", unique(name));
        socket.send_to(message.as_bytes(), peer).await?;
    }
    Ok(())
}

async fn announce(socket: &UdpSocket, config: &Dlna, group: SocketAddr) -> laravel::Result<()> {
    let about = about(&location(config, group).await?);
    for name in names() {
        let message = format!("NOTIFY * HTTP/1.1\r\nHOST: {group}\r\n{about}NTS: ssdp:alive\r\nNT: {name}\r\nUSN: {}\r\n\r\n", unique(&name));
        socket.send_to(message.as_bytes(), group).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::asked;

    #[test]
    fn a_search_is_answered_by_what_it_asks_for() {
        let search = |target: &str| asked(&format!("M-SEARCH * HTTP/1.1\r\nHost: 239.255.255.250:1900\r\nMan: \"ssdp:discover\"\r\nMX: 3\r\nST: {target}\r\n\r\n"));
        assert_eq!(search("ssdp:all").len(), 6);
        assert_eq!(search("urn:schemas-upnp-org:device:MediaServer:1"), ["urn:schemas-upnp-org:device:MediaServer:1"]);
        assert!(search("urn:schemas-upnp-org:device:MediaRenderer:1").is_empty());
        assert!(asked("NOTIFY * HTTP/1.1\r\nST: ssdp:all\r\n\r\n").is_empty());
    }
}
