use crate::device::identity::DeviceIdentity;
use crate::message::proto;
use crate::netio::netlink::{LinkId, LinkKind, NetworkLinkManager};
use prost::Message;
use socket2::{Domain, Socket, Type};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Instant;
use tokio::{
    net::UdpSocket,
    sync::{mpsc, watch},
    task::JoinHandle,
    time::Duration,
};

/// A known route to a peer through one of the local network links.
///
/// A peer may have several paths through different local links, and one
/// local link may provide paths to several peers.
///
/// This type relates a local link to a remote peer. It lives here only as
/// an initial shared model; peer-path tracking will ultimately belong to
/// discovery or the peer registry, not to [`NetworkLinkManager`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerPath {
    /// Local link this path goes through, or `None` when no known link's
    /// subnet contains the sender (for example before Netlink has its first
    /// snapshot). The next announcement refreshes it.
    pub link_id: Option<LinkId>,
    /// Sender's IP with the WebSocket port it announced: what gets dialed.
    pub remote_addr: SocketAddr,
    /// The peer advertised TLS on this path's announcement.
    pub supports_tls: bool,
    /// When was the last announcement seen from this peer through this path
    pub last_seen: Instant,
}

/// What discovery tells the Controller about itself.
///
/// Discovery only reports facts. It does not decide what they mean: whether
/// a quiet network is worth telling the user about is the Controller's call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscoveryObservation {
    /// The listener and broadcaster are up.
    Started,
    /// Discovery could not start, so it will never see an announcement.
    /// Silence is then no evidence about the network.
    Unavailable,
    /// A valid announcement arrived. `link` is the local link it came in on,
    /// or `None` when no known link's subnet contains the sender.
    Heard { link: Option<LinkId> },
}

/// A validated announcement: who the peer is and one path to it.
#[derive(Debug, Clone)]
pub struct DiscoveredPeer {
    pub peer_id: String,
    pub name: String,
    pub device_type: proto::DeviceType,
    pub peer_path: PeerPath,
}

/// Validates an announcement and ties it to a local link. Returns `None` for
/// malformed announcements (they are logged and dropped).
fn discovered_peer(
    announce: proto::Announce,
    src_addr: SocketAddr,
    network_link_manager: &NetworkLinkManager,
) -> Option<DiscoveredPeer> {
    let Ok(device_type) = proto::DeviceType::try_from(announce.device_type) else {
        tracing::warn!(
            "Unknown device_type {} from {src_addr}",
            announce.device_type
        );
        return None;
    };
    let Ok(fingerprint): Result<[u8; 32], _> = announce.fingerprint.as_slice().try_into() else {
        tracing::warn!("malformed public key fingerprint from {src_addr}, ignoring announce");
        return None;
    };
    let Ok(ws_port) = u16::try_from(announce.ws_port) else {
        tracing::warn!(
            "invalid ws_port {} from {src_addr}, ignoring announce",
            announce.ws_port
        );
        return None;
    };
    let supports_tls = announce.hello.as_ref().is_some_and(|h| {
        h.capabilities
            .contains(&(proto::PeerCapabilities::CapabilityTls as i32))
    });
    let ip = src_addr.ip();
    Some(DiscoveredPeer {
        peer_id: hex::encode(fingerprint),
        name: announce.device_name,
        device_type,
        peer_path: PeerPath {
            link_id: network_link_manager.link_for_addr(ip),
            remote_addr: SocketAddr::new(ip, ws_port),
            supports_tls,
            last_seen: Instant::now(),
        },
    })
}

/// Sets up discovery's socket and spawns both the broadcaster and listener
/// tasks. Also returns the shared socket and pending-requests map, since
/// DeviceManager needs both to send its own challenge requests on the same
/// socket and correlate their responses.
pub fn spawn(
    shutdown_rx: watch::Receiver<bool>,
    identity: Arc<DeviceIdentity>,
    network_link_manager: NetworkLinkManager,
    discovered_tx: mpsc::UnboundedSender<DiscoveredPeer>,
    observations_tx: mpsc::UnboundedSender<DiscoveryObservation>,
) -> std::io::Result<Vec<JoinHandle<()>>> {
    let socket = Arc::new(make_shared_socket()?);

    let broadcast_task = {
        let socket = socket.clone();
        let shutdown_rx = shutdown_rx.clone();
        let identity = identity.clone();
        let links = network_link_manager.clone();
        tokio::spawn(async move { broadcast_presence(shutdown_rx, identity, socket, links).await })
    };

    let listen_task = {
        let socket = socket.clone();
        tokio::spawn(async move {
            listen_for_devices(
                shutdown_rx,
                identity,
                network_link_manager,
                discovered_tx,
                observations_tx,
                socket,
            )
            .await
        })
    };

    Ok(vec![broadcast_task, listen_task])
}

/// SO_REUSEADDR (+ SO_REUSEPORT on unix) so a second local process — another
/// clipx-core instance, or the tests/emulator tool — can bind this same port
/// on the same machine instead of failing outright. Self-discovery is still
/// safe: the listener below filters by identity fingerprint, not by IP/port,
/// so a second local instance is just seen as another (real) peer.
fn make_shared_socket() -> std::io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, None)?;
    socket.set_reuse_address(true)?;
    #[cfg(unix)]
    let _ = socket.set_reuse_port(true);
    socket.set_broadcast(true)?;
    socket.set_nonblocking(true)?;
    socket.bind(&"0.0.0.0:9999".parse::<SocketAddr>().unwrap().into())?;
    UdpSocket::from_std(socket.into())
}

/// Directed broadcast address of every non-loopback IPv4 interface, re-read on
/// each call so interfaces appearing/disappearing are picked up automatically.
/// The global broadcast stays as a fallback (also covers "no interfaces").
fn broadcast_targets() -> Vec<Ipv4Addr> {
    let mut targets: Vec<Ipv4Addr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|iface| !iface.is_loopback())
        .filter_map(|iface| match iface.addr {
            if_addrs::IfAddr::V4(v4) => v4.broadcast,
            _ => None,
        })
        .collect();
    targets.push(Ipv4Addr::BROADCAST);
    targets.sort();
    targets.dedup();
    targets
}

/// The directed broadcast address of `address/prefix_len`, for a subnet that
/// has one. Host routes and point-to-point prefixes (/31, /32) have none, and
/// link-local, loopback and unspecified addresses are never announced on.
fn directed_broadcast(address: Ipv4Addr, prefix_len: u8) -> Option<Ipv4Addr> {
    if address.is_loopback() || address.is_unspecified() || address.is_link_local() {
        return None;
    }
    if !(1..=30).contains(&prefix_len) {
        return None;
    }
    let mask = u32::MAX << (32 - u32::from(prefix_len));
    Some(Ipv4Addr::from(u32::from(address) | !mask))
}

/// Announces once on every link that can carry local peers, through a socket
/// bound to that link.
///
/// The shared socket sends over whatever network the system picks by default.
/// On a phone that is not the network a hotspot or Wi-Fi Direct group is on,
/// so peers there would never hear this device. Used only on platforms that
/// bind sockets to links.
async fn announce_on_links(links: &NetworkLinkManager, message: &[u8]) {
    for link in links.ready_links() {
        if matches!(link.kind, LinkKind::Cellular | LinkKind::Tunnel) {
            continue;
        }
        for address in &link.addresses {
            let IpAddr::V4(local) = address.address else {
                continue;
            };
            let Some(target) = directed_broadcast(local, address.prefix_len) else {
                continue;
            };
            if let Err(error) = announce_via_link(links, &link.id, target, message).await {
                tracing::debug!(link = %link.id.0, %target, %error, "link announcement failed");
            } else {
                tracing::trace!(link = %link.id.0, %target, "link announcement sent");
            }
        }
    }
}

async fn announce_via_link(
    links: &NetworkLinkManager,
    link_id: &LinkId,
    target: Ipv4Addr,
    message: &[u8],
) -> std::io::Result<()> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, None)?;
    socket.set_broadcast(true)?;
    links
        .bind_socket_to_link(&socket, link_id)
        .await
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    socket.set_nonblocking(true)?;
    let udp = UdpSocket::from_std(socket.into())?;
    udp.send_to(message, (target, 9999)).await?;
    Ok(())
}

async fn broadcast_presence(
    mut shutdown_rx: watch::Receiver<bool>,
    identity: Arc<DeviceIdentity>,
    socket: Arc<UdpSocket>,
    links: NetworkLinkManager,
) {
    let device_type = crate::device::config::get_current_device_type() as i32;
    let announce = proto::Announce {
        fingerprint: identity.get_this_device_fingerprint().to_vec(),
        device_name: crate::device::config::get_hostname(),
        device_type,
        ws_port: crate::device::config::get_effective_ws_port(),
        hello: Some(crate::device::config::local_hello()),
    };

    let mut message: Vec<u8> = vec![];
    announce.encode(&mut message).unwrap();

    tracing::info!("Udp broadcasting to 255.255.255.255:9999 after each 2 sec");
    loop {
        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() { break; }
            }
            _ = tokio::time::sleep(Duration::from_secs(2)) => {
                // One packet per interface broadcast address: a single send to
                // 255.255.255.255 leaves via one NIC only, so peers reachable
                // only through another interface (e.g. Wi-Fi P2P) never hear us.
                let targets = broadcast_targets();
                tracing::trace!(targets = targets.len(), bytes = message.len(), "sending discovery announcement");
                for target in targets {
                    match socket.send_to(&message, (target, 9999)).await {
                        Ok(sent) => tracing::trace!(%target, bytes = sent, "discovery announcement sent"),
                        Err(error) => tracing::debug!(%target, %error, "discovery announcement send failed"),
                    }
                }
                // Where sockets must be bound to a link to use it (Android), the
                // sends above only reach the default network. Also announce
                // on each link directly.
                if links.requires_socket_binding() {
                    announce_on_links(&links, &message).await;
                }
            }
        }
    }
    tracing::info!("broadcaster stopped");
}

async fn listen_for_devices(
    mut shutdown_rx: watch::Receiver<bool>,
    identity: Arc<DeviceIdentity>,
    network_link_manager: NetworkLinkManager,
    discovered_tx: mpsc::UnboundedSender<DiscoveredPeer>,
    observations_tx: mpsc::UnboundedSender<DiscoveryObservation>,
    socket: Arc<UdpSocket>,
) {
    let mut buf = [0u8; 1024];

    tracing::info!("Udp listening to peer broadcasts/announces");
    loop {
        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() { break; }
            }
            result = socket.recv_from(&mut buf) => {
                let (len, src_addr) = match result {
                    Ok(value) => value,
                    Err(error) => {
                        tracing::debug!(%error, "discovery receive failed");
                        continue;
                    }
                };
                tracing::trace!(%src_addr, bytes = len, "discovery packet received");

                let announce = match proto::Announce::decode(&buf[..len]) {
                    Ok(e) => e,
                    Err(e) => {
                        tracing::warn!("failed to decode envelope from {src_addr}: {e}");
                        continue;
                    }
                };

                if announce.fingerprint == identity.get_this_device_fingerprint() {
                    tracing::trace!("discovery packet detected as a loopback, skipping the packet");
                    continue;
                }
                tracing::trace!(
                    %src_addr,
                    device_type=?proto::DeviceType::try_from(announce.device_type),
                    device_name=announce.device_name,
                    peer_hello=?announce.hello,
                    "peer announcement decoded"
                );
                if let Some(peer) = discovered_peer(announce, src_addr, &network_link_manager) {
                    let _ = observations_tx.send(DiscoveryObservation::Heard {
                        link: peer.peer_path.link_id.clone(),
                    });
                    let _ = discovered_tx.send(peer);
                }
            }
        }
    }
    tracing::info!("listener stopped");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directed_broadcast_follows_the_prefix() {
        let addr: Ipv4Addr = "192.168.49.1".parse().unwrap();
        assert_eq!(
            directed_broadcast(addr, 24),
            Some("192.168.49.255".parse().unwrap())
        );
        assert_eq!(
            directed_broadcast("10.1.2.3".parse().unwrap(), 20),
            Some("10.1.15.255".parse().unwrap())
        );
    }

    #[test]
    fn directed_broadcast_skips_addresses_that_have_none() {
        assert_eq!(directed_broadcast("10.1.10.1".parse().unwrap(), 32), None);
        assert_eq!(directed_broadcast("10.1.10.1".parse().unwrap(), 31), None);
        assert_eq!(directed_broadcast("10.1.10.1".parse().unwrap(), 0), None);
        assert_eq!(directed_broadcast("127.0.0.1".parse().unwrap(), 8), None);
        assert_eq!(directed_broadcast("169.254.3.4".parse().unwrap(), 16), None);
    }
}
