//! Cross-platform network link management and orchestration.
//!
//! This module provides the common architecture for managing the network
//! links used by ClipX. It coordinates link availability, readiness,
//! selection, activation, monitoring, switching, and fallback.
//!
//! # Platform integration
//!
//! The shared platform contracts are defined in `netlink::platform`.
//! Each supported platform provides an implementation of these contracts
//! according to its own operating-system networking APIs and capabilities.
//!
//! Platform implementations are organized under `netlink/`:
//!
//! - `platform.rs` defines the common traits and interfaces required by
//!   the network link manager.
//! - `windows.rs` provides Windows-specific networking integration.
//! - `linux.rs` provides Linux-specific networking integration.
//! - `mobile.rs` provides mobile platform integration through the native
//!   platform layer and FFI.
//! - `macos.rs` will provide macOS-specific integration.
//!
//! Platform implementations are responsible for translating native
//! networking capabilities and events into the common interfaces. The
//! network link manager coordinates them without depending on their
//! platform-specific details.
//!
//! ## intended structure
//! ```
//!     netio/
//!     ├── mod.rs # the netio module entry point
//!     ├── netlink.rs # the netlink entry point
//!     └── netlink/
//!         ├── platform.rs
//!         ├── windows.rs
//!         ├── linux.rs
//!         ├── mobile.rs
//!         └── macos.rs
//! ```
//!
//! # Responsibilities
//!
//! - Discover and monitor available network links.
//! - Coordinate platform-specific networking capabilities.
//! - Select and prioritize suitable links based on connectivity and policy.
//! - Activate or establish alternative links where supported.
//! - Track link availability, readiness, degradation, and loss.
//! - Expose active link information and lifecycle events to discovery
//!   and transport.
//! - Support link switching, fallback, and user-requested preferences.
//!
//! # Startup and readiness
//!
//! Network link management is initialized as part of core startup.
//! Other non-network core services may continue operating while networking
//! is being established, but discovery and transport must not start until
//! the manager reports a usable networking state.
//!
//! An available network interface does not necessarily represent a usable
//! network link. Readiness must reflect whether the link can actually be
//! used for ClipX communication.
//!
//! # Relationship with discovery and transport
//!
//! Network link management is independent of discovery and transport
//! protocols. These layers consume the network capabilities exposed by
//! this module rather than independently managing platform networking.
//!
//! # Migration
//!
//! Existing platform-specific networking implementations, including
//! `p2p_windows`, are intended to be migrated into this architecture.
//! Their responsibilities will eventually be handled by the corresponding
//! platform implementations under `netlink/`.

use std::net::IpAddr;

pub mod platform;

/// A local network interface known to the operating system and tracked by ClipX.
///
/// A `NetworkLink` represents a local networking resource, not necessarily an
/// established connection to another device or even an active network attachment.
///
/// An interface may exist while disconnected, down, or without any assigned IP
/// addresses. These conditions are represented separately by `state`,
/// `readiness`, and `addresses`.
///
/// Netlink tracks all relevant interfaces, including interfaces that are not
/// currently usable by ClipX. This allows it to detect when an interface becomes
/// available or changes its configuration.
#[derive(Debug, Clone)]
pub struct NetworkLink {
    /// Stable identifier for this interface within the platform.
    ///
    /// This should identify the interface itself, not its IP address, since
    /// addresses can change while the interface remains the same.
    pub id: LinkId,

    /// Human-readable interface name or description provided by the platform.
    ///
    /// Examples include "Wi-Fi", "Ethernet", or a Wi-Fi Direct virtual adapter.
    pub name: String,

    /// The underlying networking technology used by this interface.
    pub kind: LinkKind,

    /// The local role of this interface in its network.
    ///
    /// For example, a Wi-Fi interface may be connected to an infrastructure
    /// network or operating as a hotspot.
    pub role: NetworkRole,

    /// Operational state reported by the platform.
    ///
    /// This describes the interface itself, not whether a remote peer is
    /// reachable through it.
    pub state: LinkState,

    /// Whether the interface is currently suitable for ClipX networking.
    ///
    /// Readiness is distinct from operational state: an interface may be up
    /// but not yet configured or otherwise usable by ClipX.
    ///
    /// A ready link does not imply that any ClipX peers have been discovered.
    pub readiness: LinkReadiness,

    /// IP addresses currently assigned to this interface.
    ///
    /// An interface may have no addresses, for example when it is disconnected
    /// or has not yet received network configuration. Addresses may be assigned
    /// statically, through DHCP, or through other platform mechanisms.
    ///
    /// The prefix length describes the size of the corresponding IP subnet.
    pub addresses: Vec<LinkAddress>,
}

/// Identifies a local network interface.
///
/// The identifier should remain stable across changes to the interface's
/// addresses or operational state, for as long as the platform can identify
/// it as the same interface.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LinkId(pub String);

/// The underlying networking technology of a local interface.
///
/// ClipX primarily uses Ethernet, Wi-Fi, and Wi-Fi Direct for local device
/// communication. Other interface types may still be reported by the platform
/// even when ClipX does not currently use them.
///
/// A mobile hotspot is not a separate link kind: it is generally represented
/// by a Wi-Fi interface with a [`NetworkRole::Hotspot`] role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    Ethernet,
    Wifi,
    WifiDirect,

    /// A cellular interface.
    ///
    /// Usually not used for local ClipX device discovery or transfers, but may
    /// become useful for future networking features such as cloud connectivity.
    Cellular,

    /// A virtual network tunnel, such as a VPN interface.
    Tunnel,

    /// An interface whose technology is not covered by the known variants.
    Other,
}

/// Describes the local role of an interface in its network.
///
/// This is separate from [`LinkKind`]: the kind describes the technology,
/// while the role describes how the local device is using that technology.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkRole {
    /// Connected as a client to an infrastructure network, such as a router.
    Infrastructure,

    /// Providing a network to other devices through a hotspot.
    Hotspot,

    /// Acting as the group owner in a Wi-Fi Direct group.
    WifiDirectGroupOwner,

    /// Participating as a client in a Wi-Fi Direct group.
    WifiDirectClient,

    /// The platform could not determine the interface's network role.
    Unknown,
}

/// Operational state of a local network interface.
///
/// This describes what the platform reports about the interface itself.
/// It does not establish that the interface has an IP address, a usable route,
/// Internet connectivity, or reachability to a particular peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkState {
    /// The platform could not determine the interface state.
    Unknown,

    /// The interface is not operational.
    Down,

    /// The interface is operational according to the platform.
    Up,
}

/// Whether a local network interface is currently usable by ClipX.
///
/// Readiness is determined by Netlink using platform information and ClipX's
/// networking requirements. It is separate from interface state and peer
/// reachability.
///
/// For example, an interface may be up but not ready because it has not yet
/// received the configuration required for ClipX to use it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkReadiness {
    /// Readiness could not be determined.
    Unknown,

    /// The interface is not currently suitable for ClipX networking.
    NotReady,

    /// The interface is suitable for ClipX networking.
    ///
    /// This does not guarantee that any remote peer is reachable through it.
    Ready,
}

/// An IP address assigned to a network interface, including its subnet prefix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkAddress {
    /// The assigned IPv4 or IPv6 address.
    pub address: IpAddr,

    /// The number of network-prefix bits.
    ///
    /// For example, an IPv4 address with a `/24` prefix has `prefix_len = 24`.
    pub prefix_len: u8,
}

/// Central manager for the local network interfaces known to ClipX.
///
/// `NetworkLinkManager` obtains interface information from a platform provider,
/// maintains the current link snapshot, and monitors changes to those links.
///
/// It owns the cross-platform interpretation of link state and readiness.
/// Platform-specific APIs and mechanisms are kept behind the provider boundary.
///
/// Netlink manages local networking resources; it does not own remote peer
/// discovery, peer identities, or peer paths.
pub struct NetworkLinkManager {
    /// Current snapshot of the network interfaces tracked by ClipX.
    ///
    /// This may include interfaces that are down, disconnected, or do not yet
    /// have assigned IP addresses.
    _links: Vec<NetworkLink>,
}

/// A known route to a particular peer through one of the local network links.
///
/// A peer may have multiple paths through different local links. Likewise,
/// one local link may provide paths to multiple peers.
///
/// This type describes the relationship between a local link and a remote
/// peer. It is included here as an initial shared model; peer-path tracking
/// will ultimately belong to discovery or the peer registry, rather than
/// `NetworkLinkManager`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerPath {
    /// Identity of the remote ClipX device.
    pub peer_id: String,

    /// Local network link through which this peer was discovered or is reachable.
    pub link_id: LinkId,

    /// Remote socket address used to reach the peer through this path.
    pub remote_addr: std::net::SocketAddr,
}

/// Events describing changes to the local network links tracked by Netlink.
///
/// These are ClipX-level events produced by `NetworkLinkManager` after it
/// processes information from the platform provider. They are not raw
/// operating-system events.
///
/// The manager may use these events internally to coordinate its own work.
/// Other components only need to subscribe if they have a concrete reason
/// to react to local network-link changes.
#[derive(Debug, Clone)]
pub enum LinkEvent {
    /// A new local network interface has been added to the manager's snapshot.
    Added(NetworkLink),

    /// A previously tracked interface has been removed.
    Removed(LinkId),

    /// The operational state of an interface has changed.
    StateChanged { link_id: LinkId, state: LinkState },

    /// The ClipX readiness of an interface has changed.
    ReadinessChanged {
        link_id: LinkId,
        readiness: LinkReadiness,
    },
}
