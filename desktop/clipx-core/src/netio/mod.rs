//! Networking and transport glue for peer discovery and data exchange.
//!
//! The network runtime is responsible for locating peers, maintaining socket
//! sessions, and relaying clipboard and device events between machines.

/// Peer discovery and local network announcements.
pub mod discovery;
/// Local IPC service used by desktop clients and the UI shell.
pub mod ipc;
/// Windows Wi-Fi Direct link: hosts a legacy group and joins other Clipx hosts.
#[cfg(windows)]
pub mod p2p_windows;
/// TLS 1.3 mutual-auth layer: certificates derived from the device identity.
pub mod tls;
/// Connection transport and low-level socket handling.
pub mod transport;

pub mod transport_profile;

/// Cross-platform network link manager.
///
/// Coordinates network-link discovery, availability, selection, lifecycle,
/// and readiness across supported platforms.
///
/// Platform-specific implementations provide the capabilities required by
/// the manager through the common interfaces defined in `netlink::platform`.
/// This allows the core networking logic to remain platform-independent.
pub mod netlink;
