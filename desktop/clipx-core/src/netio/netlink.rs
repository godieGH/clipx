//! Cross-platform network link management and orchestration.
//!
//! This module provides the common architecture for managing the network
//! links used by Clipx. It coordinates link availability, readiness,
//! selection, activation, monitoring, switching, and fallback.
//!
//! # Platform integration
//!
//! The shared platform contracts are defined in [`platform`]. Each
//! supported platform implements them using its own operating-system
//! networking APIs and capabilities.
//!
//! Platform implementations are organized under `netlink/`:
//!
//! - `platform.rs` defines the common traits and types the manager needs.
//! - `generic.rs` is the portable fallback provider, used when no
//!   OS-specific provider exists.
//! - `windows.rs` provides Windows-specific networking integration.
//! - `linux.rs` provides Linux-specific networking integration.
//! - `mobile.rs` provides mobile integration through the native platform
//!   layer and FFI.
//! - `macos.rs` will provide macOS-specific integration.
//!
//! Platform implementations translate native networking capabilities and
//! events into the common interfaces. The manager coordinates them without
//! depending on any platform-specific detail.
//!
//! ## Intended structure
//!
//! ```text
//! netio/
//! ├── mod.rs          # the netio module entry point
//! ├── netlink.rs      # the netlink entry point (this file)
//! └── netlink/
//!     ├── platform.rs
//!     ├── generic.rs
//!     ├── windows.rs
//!     ├── linux.rs
//!     ├── mobile.rs
//!     └── macos.rs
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
//! Network link management is initialized as part of core startup. Other,
//! non-network core services may keep running while networking is being
//! established, but discovery and transport must not start until the
//! manager reports a usable networking state ([`NetworkStatus::HasReadyLink`]).
//!
//! An available network interface is not necessarily a usable link.
//! Readiness reflects whether the link can actually be used for Clipx
//! communication, and is derived by the manager, never reported by
//! platforms.
//!
//! # Relationship with discovery and transport
//!
//! Network link management is independent of discovery and transport
//! protocols. Those layers consume the capabilities exposed by this module
//! instead of managing platform networking themselves.
//!
//! # Migration
//!
//! Existing platform-specific networking implementations, including
//! `p2p_windows`, are intended to be migrated into this architecture. Their
//! responsibilities will eventually be handled by the corresponding
//! platform implementations under `netlink/`.

use std::{
    collections::HashSet,
    fmt,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex, MutexGuard, RwLock},
    time::Duration,
};

pub mod generic;
pub mod mobile;
pub mod platform;

#[cfg(windows)]
#[path = "netlink/windows.rs"]
pub mod windows_provider;

use platform::{
    ActivationOutcome, ActivationRequest, ActivationSupport, NetworkLinkProvider, P2pSnapshot,
    PlatformLink, PlatformNetworkError, ProviderCapabilities, SupportStatus, WifiRadioState,
};
use socket2::{SockAddr, Socket};
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;

/// How long to wait after a change notification before re-reading links.
///
/// Operating systems emit bursts of events for one logical change (connect,
/// DHCP, route update). Waiting briefly means a burst costs one read.
const CHANGE_DEBOUNCE: Duration = Duration::from_millis(250);

/// Returns the provider used on this platform.
///
/// This is the single place where an OS-specific provider replaces the
/// generic one. Windows builds its provider directly. Android and iOS cannot,
/// because their provider is implemented in native code outside the core;
/// the host registers it with [`mobile::register_provider`] before the core
/// starts, and it is returned here. If nothing was registered, the generic
/// provider is used. Other platforms never read the registry.
///
/// # Panics
///
/// Panics if called outside a Tokio runtime, because the generic provider
/// starts a background task.
pub fn default_provider() -> Arc<dyn NetworkLinkProvider> {
    #[cfg(windows)]
    {
        Arc::new(windows_provider::WindowsLinkProvider::new())
    }

    // Mobile: the host registered its provider before the core started.
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let provider: Arc<dyn NetworkLinkProvider> = match mobile::registered_provider() {
            Some(provider) => provider,
            None => Arc::new(generic::GenericLinkProvider::new()),
        };
        provider
    }

    // Everything else. Linux and macOS providers get their own arm above
    // and are excluded here when they exist.
    #[cfg(not(any(windows, target_os = "android", target_os = "ios")))]
    {
        Arc::new(generic::GenericLinkProvider::new())
    }
}

/// A local network interface known to the operating system and tracked by
/// Clipx.
///
/// A `NetworkLink` is a local networking resource, not necessarily an
/// established connection to another device or even an active network
/// attachment.
///
/// An interface may exist while disconnected, down, or without any IP
/// address. These conditions are described separately by `state`,
/// `readiness` and `addresses`.
///
/// Netlink tracks all relevant interfaces, including ones Clipx cannot use
/// right now. This lets it notice when an interface becomes available or
/// changes configuration.
///
/// Providers report [`PlatformLink`]; the manager turns it into a
/// `NetworkLink` by deriving `readiness`.
#[derive(Debug, Clone, PartialEq)]
pub struct NetworkLink {
    /// Stable identifier for this interface within the platform.
    ///
    /// This identifies the interface itself, not its IP address, because
    /// addresses can change while the interface stays the same.
    pub id: LinkId,

    /// Human-readable interface name or description from the platform.
    ///
    /// Examples: "Wi-Fi", "Ethernet", or a Wi-Fi Direct virtual adapter.
    pub name: String,

    /// The networking technology used by this interface.
    pub kind: LinkKind,

    /// How the local device uses this interface in its network.
    ///
    /// For example, a Wi-Fi interface may be a client of an infrastructure
    /// network or may be acting as a hotspot.
    pub role: NetworkRole,

    /// Operational state reported by the platform.
    ///
    /// This describes the interface itself, not whether a remote peer is
    /// reachable through it.
    pub state: LinkState,

    /// Whether the interface is currently suitable for Clipx networking.
    ///
    /// Readiness is derived by the manager and is distinct from operational
    /// state: an interface may be up but not yet configured for use.
    ///
    /// A ready link does not imply that any Clipx peer has been discovered.
    pub readiness: LinkReadiness,

    /// IP addresses currently assigned to this interface.
    ///
    /// May be empty, for example while disconnected or before the interface
    /// has received configuration. Addresses may be static, assigned by
    /// DHCP, or obtained by other platform mechanisms.
    ///
    /// Each address carries its prefix length, which gives the subnet size.
    pub addresses: Vec<LinkAddress>,

    /// Nominal quality figures for this link (speed, signal, metering).
    ///
    /// Every figure is optional; `None` means the platform could not
    /// determine it.
    pub metrics: LinkMetrics,
}

impl NetworkLink {
    /// Builds the manager's view of a provider-reported link.
    ///
    /// All fields are copied unchanged, and `readiness` is derived from the
    /// link's state and addresses using [`derive_readiness`].
    fn from_platform(link: PlatformLink) -> Self {
        let readiness = derive_readiness(link.state, &link.addresses);
        Self {
            id: link.id,
            name: link.name,
            kind: link.kind,
            role: link.role,
            state: link.state,
            readiness,
            addresses: link.addresses,
            metrics: link.metrics,
        }
    }
}

/// Formats as a one-line, labeled summary for logs, for example:
/// `name="Wi-Fi" id={EB0B...} kind/role=Wifi/Infrastructure state=Up readiness=Ready addrs=[192.168.0.181/24]`.
/// Metrics are omitted; use `Debug` for every field.
impl fmt::Display for NetworkLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "name={:?} id={} kind+role={:?}/{:?} state={:?} readiness={:?} addrs=[",
            self.name, self.id, self.kind, self.role, self.state, self.readiness
        )?;
        for (i, a) in self.addresses.iter().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            write!(f, "{a}")?;
        }
        f.write_str("]")
    }
}

/// Identifies a local network interface.
///
/// The identifier stays the same when the interface's addresses or
/// operational state change, for as long as the platform can recognize it
/// as the same interface.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LinkId(pub String);

impl fmt::Display for LinkId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The networking technology of a local interface.
///
/// Clipx primarily uses Ethernet, Wi-Fi and Wi-Fi Direct for local device
/// communication. The platform may report other interface types that Clipx
/// does not currently use.
///
/// A mobile hotspot is not a separate kind: it is a Wi-Fi interface whose
/// role is [`NetworkRole::Hotspot`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    /// A wired Ethernet interface.
    Ethernet,

    /// A Wi-Fi interface.
    Wifi,

    /// A Wi-Fi Direct (peer-to-peer) interface.
    WifiDirect,

    /// A cellular interface.
    ///
    /// Usually not used for local device discovery or transfers, but may
    /// become useful for future features such as cloud connectivity.
    Cellular,

    /// A virtual network tunnel, such as a VPN interface.
    Tunnel,

    /// An interface whose technology is not covered by the other variants,
    /// or that the provider could not classify.
    Other,
}

/// The role of an interface in its network.
///
/// This is separate from [`LinkKind`]: the kind is the technology, the role
/// is how the local device uses it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkRole {
    /// Connected as a client to an infrastructure network, such as a router.
    Infrastructure,

    /// Providing a network to other devices as a hotspot.
    Hotspot,

    /// Acting as the group owner of a Wi-Fi Direct group.
    WifiDirectGroupOwner,

    /// Participating as a client in a Wi-Fi Direct group.
    WifiDirectClient,

    /// The platform could not determine the interface's role.
    Unknown,
}

/// Operational state of a local network interface.
///
/// This is what the platform reports about the interface itself. It does
/// not establish that the interface has an IP address, a usable route,
/// Internet access, or reachability to any particular peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkState {
    /// The platform could not determine the interface state.
    Unknown,

    /// The interface is not operational.
    Down,

    /// The interface is operational according to the platform.
    Up,
}

/// Whether a local network interface is currently usable by Clipx.
///
/// Readiness is derived by Netlink from platform information and Clipx's
/// networking requirements. It is separate from interface state and from
/// peer reachability.
///
/// For example, an interface may be up but not ready because it has no
/// address Clipx can use yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkReadiness {
    /// Readiness has not been determined.
    ///
    /// Reserved: the manager currently always derives either `Ready` or
    /// `NotReady`.
    Unknown,

    /// The interface is not currently suitable for Clipx networking.
    NotReady,

    /// The interface is suitable for Clipx networking.
    ///
    /// This does not guarantee that any remote peer is reachable through it.
    Ready,
}

/// An IP address assigned to a network interface, with its subnet prefix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkAddress {
    /// The assigned IPv4 or IPv6 address.
    pub address: IpAddr,

    /// The number of network-prefix bits.
    ///
    /// For example, an IPv4 address with a `/24` prefix has
    /// `prefix_len = 24`.
    pub prefix_len: u8,
}

impl LinkAddress {
    /// Returns `true` if `ip` lies inside this address's subnet.
    ///
    /// A zero-length prefix matches nothing: a default-route style address
    /// says nothing about which peers are on-link. Addresses of different
    /// IP versions never match.
    pub fn contains(&self, ip: IpAddr) -> bool {
        if self.prefix_len == 0 {
            return false;
        }
        match (self.address, ip) {
            (IpAddr::V4(a), IpAddr::V4(b)) => {
                let bits = u32::from(self.prefix_len.min(32));
                let mask = u32::MAX << (32 - bits);
                (u32::from(a) & mask) == (u32::from(b) & mask)
            }
            (IpAddr::V6(a), IpAddr::V6(b)) => {
                let bits = u32::from(self.prefix_len.min(128));
                let mask = u128::MAX << (128 - bits);
                (u128::from(a) & mask) == (u128::from(b) & mask)
            }
            _ => false,
        }
    }
}

impl fmt::Display for LinkAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.address, self.prefix_len)
    }
}

/// What the platform can tell about a link's quality.
///
/// Every field is optional; `None` means unknown. The figures are nominal,
/// not measured throughput. They exist so features such as "move this large
/// transfer to a faster link" can compare links.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LinkMetrics {
    /// Negotiated link speed in bits per second.
    pub link_speed_bps: Option<u64>,

    /// Signal quality from 0 to 100, for wireless links.
    pub signal_percent: Option<u8>,

    /// Whether the connection is billed by volume.
    pub metered: Option<bool>,
}

/// Aggregate network state used by startup logic.
///
/// Waiting for a ready link must never block activation requests. Otherwise
/// a machine with no LAN could never create one.
///
/// This gives core startup a chance to create a new network when none is
/// available, so Clipx has something to work with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkStatus {
    /// The first snapshot has not been read yet.
    Starting,

    /// A snapshot exists, but none of its links is ready.
    NoReadyLink,

    /// At least one link is ready.
    HasReadyLink,
}

/// A change to the local network links tracked by Netlink.
///
/// These are Clipx-level events produced by [`NetworkLinkManager`] after it
/// processes provider data. They are not raw operating-system events.
///
/// Events are published after the snapshot has been updated, and they are
/// not a complete history: consumers can always read the current snapshot
/// with [`NetworkLinkManager::links`]. A subscriber that falls behind
/// should do the same.
///
/// Changes to a link's name, kind or metrics update the snapshot silently
/// and produce no event.
///
/// Components should subscribe only if they have a concrete reason to react
/// to link changes.
#[derive(Debug, Clone)]
pub enum LinkEvent {
    /// A new interface was added to the snapshot.
    Added(NetworkLink),

    /// A previously tracked interface was removed.
    Removed(LinkId),

    /// The operational state of an interface changed.
    StateChanged {
        /// The interface that changed.
        link_id: LinkId,
        /// Its new state.
        state: LinkState,
    },

    /// The Clipx readiness of an interface changed.
    ReadinessChanged {
        /// The interface that changed.
        link_id: LinkId,
        /// Its new readiness.
        readiness: LinkReadiness,
    },

    /// The set of addresses on an interface changed.
    AddressesChanged {
        /// The interface that changed.
        link_id: LinkId,
        /// The complete new address list, not just the difference.
        addresses: Vec<LinkAddress>,
    },

    /// The role of an interface changed.
    RoleChanged {
        /// The interface that changed.
        link_id: LinkId,
        /// Its new role.
        role: NetworkRole,
    },
}

impl fmt::Display for LinkEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Added(link) => write!(f, "added: {link}"),
            Self::Removed(id) => write!(f, "removed: {id}"),
            Self::StateChanged { link_id, state } => {
                write!(f, "state changed: {link_id} -> {state:?}")
            }
            Self::ReadinessChanged { link_id, readiness } => {
                write!(f, "readiness changed: {link_id} -> {readiness:?}")
            }
            Self::AddressesChanged { link_id, addresses } => {
                write!(f, "addresses changed: {link_id} -> [")?;
                for (i, a) in addresses.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{a}")?;
                }
                f.write_str("]")
            }
            Self::RoleChanged { link_id, role } => {
                write!(f, "role changed: {link_id} -> {role:?}")
            }
        }
    }
}

/// An error from a [`NetworkLinkManager`] operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetlinkError {
    /// The provider did not declare the capability this request needs, or
    /// reports it cannot perform it, so the platform was not called.
    Unsupported(ActivationRequest),

    /// The platform supports this request, but a system or hardware
    /// condition blocks it right now, so the platform was not called. The
    /// reason is suitable for showing to the user. Retrying later may work.
    Unavailable {
        /// The request that was refused.
        request: ActivationRequest,
        /// Why it is blocked.
        reason: String,
    },

    /// No activation with the given handle is currently recorded.
    ///
    /// The handle may be wrong, or the activation may already have been
    /// undone.
    UnknownActivation(String),

    /// The platform provider reported a failure.
    Platform(PlatformNetworkError),
}

impl fmt::Display for NetlinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported(request) => write!(f, "{request:?} is not supported here"),
            Self::Unavailable { request, reason } => {
                write!(
                    f,
                    "{} is unavailable right now: {reason}",
                    request.kind_name()
                )
            }
            Self::UnknownActivation(handle) => write!(f, "no active link with handle {handle}"),
            Self::Platform(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for NetlinkError {}

impl From<PlatformNetworkError> for NetlinkError {
    fn from(error: PlatformNetworkError) -> Self {
        Self::Platform(error)
    }
}

/// Derives Clipx readiness from a link's state and addresses.
///
/// A link is ready when it is not known to be down and has at least one
/// address that peers can reach (see [`is_usable`]). Link-local and
/// statically assigned addresses count; DHCP is not required. Discovery and
/// transport are IPv4-only today, so IPv6 addresses do not make a link
/// ready yet.
///
/// Readiness belongs to Netlink rather than to platforms, which is why
/// providers report [`PlatformLink`], a type with no readiness field.
fn derive_readiness(state: LinkState, addresses: &[LinkAddress]) -> LinkReadiness {
    if state == LinkState::Down {
        return LinkReadiness::NotReady;
    }
    if addresses.iter().any(|a| is_usable(a.address)) {
        LinkReadiness::Ready
    } else {
        LinkReadiness::NotReady
    }
}

/// Returns `true` if peers could reach a host at `ip`.
///
/// Unspecified, loopback, multicast and broadcast IPv4 addresses are not
/// usable. All IPv6 addresses are treated as unusable until discovery and
/// transport support IPv6.
fn is_usable(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            !(v4.is_unspecified() || v4.is_loopback() || v4.is_multicast() || v4.is_broadcast())
        }
        IpAddr::V6(_) => false,
    }
}

/// Enforces the provider contract at the boundary, so a faulty provider
/// cannot corrupt the snapshot.
///
/// - Links with an empty id are dropped.
/// - Links whose id was already seen are dropped (the first one wins).
/// - Addresses with an invalid prefix length are removed.
/// - Addresses are sorted and de-duplicated, and links are sorted by id, so
///   identical network states always compare equal and never look like
///   changes.
fn sanitize(links: Vec<PlatformLink>) -> Vec<PlatformLink> {
    let mut ids = HashSet::new();
    let mut clean = Vec::with_capacity(links.len());
    for mut link in links {
        if link.id.0.is_empty() {
            tracing::warn!(name = %link.name, "provider reported a link without an id; ignored");
            continue;
        }
        if !ids.insert(link.id.clone()) {
            tracing::warn!(id = %link.id.0, "provider reported a duplicate link id; ignored");
            continue;
        }
        link.addresses.retain(|a| {
            a.prefix_len
                <= match a.address {
                    IpAddr::V4(_) => 32,
                    IpAddr::V6(_) => 128,
                }
        });
        link.addresses.sort_by_key(|a| (a.address, a.prefix_len));
        link.addresses.dedup();
        clean.push(link);
    }
    clean.sort_by(|a, b| a.id.0.cmp(&b.id.0));
    clean
}

/// Computes the events needed to go from `old` to `new`.
///
/// Removals come first, so consumers drop dead paths before they see new
/// links. For links present in both, one event is produced per changed
/// property among state, readiness, addresses and role. Name, kind and
/// metrics changes produce no event.
fn diff(old: &[NetworkLink], new: &[NetworkLink]) -> Vec<LinkEvent> {
    let mut events = Vec::new();
    for prev in old {
        if !new.iter().any(|l| l.id == prev.id) {
            events.push(LinkEvent::Removed(prev.id.clone()));
        }
    }
    for link in new {
        let Some(prev) = old.iter().find(|o| o.id == link.id) else {
            events.push(LinkEvent::Added(link.clone()));
            continue;
        };
        if prev.state != link.state {
            events.push(LinkEvent::StateChanged {
                link_id: link.id.clone(),
                state: link.state,
            });
        }
        if prev.readiness != link.readiness {
            events.push(LinkEvent::ReadinessChanged {
                link_id: link.id.clone(),
                readiness: link.readiness,
            });
        }
        if prev.addresses != link.addresses {
            events.push(LinkEvent::AddressesChanged {
                link_id: link.id.clone(),
                addresses: link.addresses.clone(),
            });
        }
        if prev.role != link.role {
            events.push(LinkEvent::RoleChanged {
                link_id: link.id.clone(),
                role: link.role,
            });
        }
    }
    events
}

/// Bookkeeping for one successful activation.
struct ActivationRecord {
    /// The provider's opaque handle, passed back on deactivation.
    handle: String,
    /// Whether the activation changed the system. Only activations that did
    /// are undone, so state the user set up themselves is left alone.
    changed_system: bool,
}

/// State shared by all clones of a [`NetworkLinkManager`].
struct Inner {
    /// The platform provider that supplies links and operations.
    provider: Arc<dyn NetworkLinkProvider>,

    /// Current snapshot of the network interfaces tracked by Clipx.
    ///
    /// May include interfaces that are down, disconnected, or have no
    /// assigned IP addresses.
    links: RwLock<Vec<NetworkLink>>,

    /// Aggregate status, for startup logic.
    status: watch::Sender<NetworkStatus>,

    /// Publishes [`LinkEvent`]s to subscribers.
    events: broadcast::Sender<LinkEvent>,

    /// Activations this manager made and has not yet undone.
    activations: Mutex<Vec<ActivationRecord>>,
}

/// Central manager for the local network interfaces known to Clipx.
///
/// The manager obtains raw link information from a platform provider,
/// maintains the current link snapshot, derives readiness, publishes
/// [`LinkEvent`]s when the snapshot changes, and tracks the networks it has
/// created so it can undo them.
///
/// It owns the cross-platform interpretation of link state and readiness.
/// Platform-specific APIs stay behind the provider boundary. It does not
/// own remote peer discovery, peer identities or peer paths.
///
/// Cloning is cheap, and every clone sees the same snapshot.
#[derive(Clone)]
pub struct NetworkLinkManager {
    inner: Arc<Inner>,
}

impl NetworkLinkManager {
    /// Creates a manager around `provider`.
    ///
    /// The snapshot starts empty and the status is
    /// [`NetworkStatus::Starting`]. Nothing is read until [`spawn`](Self::spawn)
    /// or [`refresh`](Self::refresh) is called.
    pub fn new(provider: Arc<dyn NetworkLinkProvider>) -> Self {
        let (status, _) = watch::channel(NetworkStatus::Starting);
        let (events, _) = broadcast::channel(64);
        Self {
            inner: Arc::new(Inner {
                provider,
                links: RwLock::new(Vec::new()),
                status,
                events,
                activations: Mutex::new(Vec::new()),
            }),
        }
    }

    /// Starts monitoring in a background task.
    ///
    /// The task takes one snapshot immediately, then another after each
    /// provider change notification (debounced by a short delay). When
    /// `shutdown_rx` becomes `true`, the task stops and undoes every network
    /// this manager created.
    ///
    /// If the provider stops reporting changes, monitoring freezes with a
    /// warning and the task waits for shutdown.
    ///
    /// # Panics
    ///
    /// Panics if called outside a Tokio runtime.
    pub fn spawn(&self, mut shutdown_rx: watch::Receiver<bool>) -> JoinHandle<()> {
        let this = self.clone();
        tokio::spawn(async move {
            tracing::info!("network link manager started");
            let mut changes = this.inner.provider.watch();
            tracing::trace!("subscribed to network provider changes");
            this.refresh().await;
            loop {
                tokio::select! {
                    _ = shutdown_rx.changed() => {
                        tracing::debug!("network link manager shutdown requested");
                        if *shutdown_rx.borrow() { break; }
                    }
                    result = changes.changed() => {
                        tracing::trace!("network provider reported a change; debouncing");
                        if result.is_err() {
                            tracing::warn!("network provider stopped reporting changes; link monitoring is frozen");
                            while !*shutdown_rx.borrow() {
                                if shutdown_rx.changed().await.is_err() { break; }
                            }
                            break;
                        }
                        tokio::time::sleep(CHANGE_DEBOUNCE).await;
                        let _ = changes.borrow_and_update();
                        this.refresh().await;
                    }
                }
            }
            this.deactivate_all().await;
            tracing::info!("network link manager stopped");
        })
    }

    /// Re-reads the provider and updates the snapshot, status and events.
    ///
    /// The steps are:
    ///
    /// 1. Ask the provider for its links. On failure, keep the previous
    ///    snapshot and return. If this was the first read, leave
    ///    [`NetworkStatus::Starting`] so startup never waits forever.
    /// 2. Sanitize the links and derive each link's readiness.
    /// 3. Replace the snapshot and compute the events from the old one.
    /// 4. Update the aggregate [`NetworkStatus`].
    /// 5. Publish the events, after the snapshot is already updated.
    ///
    /// Refreshes that find no change are logged at `trace`, so the periodic
    /// polling does not fill the debug log.
    pub async fn refresh(&self) {
        tracing::trace!("refreshing network links");
        let platform_links = match self.inner.provider.get_links().await {
            Ok(links) => links,
            Err(error) => {
                tracing::warn!(%error, "could not read network links; keeping the last snapshot");
                // Never stay in `Starting` forever because the first read failed.
                let _ = self.inner.status.send_if_modified(|status| {
                    let starting = *status == NetworkStatus::Starting;
                    if starting {
                        *status = NetworkStatus::NoReadyLink;
                    }
                    starting
                });
                return;
            }
        };
        tracing::trace!(count = platform_links.len(), "provider returned links");

        let new_links: Vec<NetworkLink> = sanitize(platform_links)
            .into_iter()
            .map(NetworkLink::from_platform)
            .collect();

        // Count under the same lock that replaces the snapshot, so the events,
        // the counts and the status all describe the same snapshot.
        let (events, total, ready) = {
            let mut links = self.inner.links.write().unwrap_or_else(|p| p.into_inner());
            let events = diff(links.as_slice(), &new_links);
            let total = new_links.len();
            let ready = new_links
                .iter()
                .filter(|l| l.readiness == LinkReadiness::Ready)
                .count();
            *links = new_links;
            (events, total, ready)
        };

        let status = if ready == 0 {
            NetworkStatus::NoReadyLink
        } else {
            NetworkStatus::HasReadyLink
        };
        let _ = self.inner.status.send_if_modified(|current| {
            let changed = *current != status;
            if changed {
                tracing::info!(from = ?*current, to = ?status, "network status changed");
            }
            *current = status;
            changed
        });

        if events.is_empty() {
            tracing::trace!(
                links = total,
                ready,
                "network snapshot refreshed, no changes"
            );
        } else {
            tracing::debug!(
                links = total,
                ready,
                events = events.len(),
                "network snapshot refreshed"
            );
        }

        for event in events {
            tracing::debug!(%event, "network link event");
            let _ = self.inner.events.send(event);
        }
    }

    /// Returns a copy of the current snapshot of all tracked links.
    pub fn links(&self) -> Vec<NetworkLink> {
        self.inner
            .links
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Returns the link with the given id, if it is in the snapshot.
    pub fn link(&self, id: &LinkId) -> Option<NetworkLink> {
        self.links().into_iter().find(|l| &l.id == id)
    }

    /// Returns the links in the snapshot whose readiness is
    /// [`LinkReadiness::Ready`].
    pub fn ready_links(&self) -> Vec<NetworkLink> {
        self.links()
            .into_iter()
            .filter(|l| l.readiness == LinkReadiness::Ready)
            .collect()
    }

    /// Returns the current aggregate network status.
    pub fn status(&self) -> NetworkStatus {
        *self.inner.status.borrow()
    }

    /// Subscribes to aggregate status changes.
    ///
    /// Use this to wait for [`NetworkStatus::HasReadyLink`] before starting
    /// discovery and transport.
    pub fn watch_status(&self) -> watch::Receiver<NetworkStatus> {
        self.inner.status.subscribe()
    }

    /// Subscribes to [`LinkEvent`]s.
    ///
    /// A slow subscriber may miss events (`RecvError::Lagged`). It should
    /// then re-read [`links`](Self::links) instead of relying on events.
    pub fn subscribe(&self) -> broadcast::Receiver<LinkEvent> {
        self.inner.events.subscribe()
    }

    /// Returns the optional operations the underlying provider supports.
    pub fn capabilities(&self) -> ProviderCapabilities {
        self.inner.provider.capabilities()
    }

    /// Whether the Wi-Fi radio is on. [`WifiRadioState::Unknown`] where the
    /// platform cannot tell.
    pub async fn wifi_radio_state(&self) -> WifiRadioState {
        self.inner.provider.wifi_radio_state().await
    }

    /// Whether an activation is still in effect, if the provider can tell.
    pub async fn activation_alive(&self, handle: &str) -> Option<bool> {
        self.inner.provider.activation_alive(handle).await
    }

    /// Leaves the Wi-Fi Direct group formed with nearby devices. A group this
    /// device hosts for others to join by password is not affected.
    pub async fn disconnect_wifi_direct(&self) -> Result<(), NetlinkError> {
        Ok(self.inner.provider.disconnect_wifi_direct().await?)
    }

    /// Describes what `request` needs right now: supported or not, and
    /// whether it needs a permission or the user's involvement first.
    ///
    /// This is how callers learn that a request is supported but
    /// user-mediated, without knowing how the platform does it.
    pub fn activation_support(&self, request: &ActivationRequest) -> ActivationSupport {
        self.inner.provider.activation_support(request)
    }

    /// Subscribes to Wi-Fi Direct discovery changes, if the provider supports them.
    pub fn watch_p2p(&self) -> Option<watch::Receiver<()>> {
        self.inner.provider.watch_p2p()
    }

    /// Returns nearby Wi-Fi Direct devices and pending requests.
    pub async fn p2p_snapshot(&self) -> Result<P2pSnapshot, NetlinkError> {
        Ok(self.inner.provider.p2p_snapshot().await?)
    }

    /// Finds the local link whose subnet contains `ip`, preferring a ready
    /// link.
    ///
    /// This is how a received packet is tied to a link, because a wildcard
    /// socket reports the sender but not the interface. Two links on the
    /// same subnet cannot be told apart this way.
    pub fn link_for_addr(&self, ip: IpAddr) -> Option<LinkId> {
        self.links()
            .into_iter()
            .filter(|l| l.addresses.iter().any(|a| a.contains(ip)))
            .max_by_key(|l| l.readiness == LinkReadiness::Ready)
            .map(|l| l.id)
    }

    /// Whether outgoing sockets must be bound to a link (see
    /// [`NetworkLinkProvider::requires_socket_binding`]).
    pub fn requires_socket_binding(&self) -> bool {
        self.inner.provider.requires_socket_binding()
    }

    /// Binds `socket` to the link `link_id`, so its traffic leaves through it.
    ///
    /// The platform's own binding is tried first. A link the platform has no
    /// network for (a hotspot this device hosts, a Wi-Fi Direct interface)
    /// cannot be bound that way, so the socket is bound to the link's own
    /// address instead, which makes the system route it through that link.
    ///
    /// # Errors
    ///
    /// Returns the platform's error if neither way worked.
    pub async fn bind_socket_to_link(
        &self,
        socket: &Socket,
        link_id: &LinkId,
    ) -> Result<(), PlatformNetworkError> {
        let platform_error = match self.inner.provider.bind_socket(socket, link_id).await {
            Ok(()) => return Ok(()),
            Err(error) => error,
        };
        let Some(local) = self.local_addr_for(link_id) else {
            return Err(platform_error);
        };
        socket
            .bind(&SockAddr::from(SocketAddr::new(local, 0)))
            .map_err(|bind_error| {
                PlatformNetworkError::new(format!(
                    "{}; binding to {local} also failed: {bind_error}",
                    platform_error.0
                ))
            })
    }

    /// Binds `socket` to the link that reaches `peer`, if the platform needs
    /// that (see [`requires_socket_binding`](Self::requires_socket_binding)).
    ///
    /// Returns `Ok(true)` when the socket was bound, and `Ok(false)` when
    /// nothing had to be done: the platform routes by address, or no known
    /// link contains `peer`, so the system picks the route as before.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformNetworkError`] if a link was found but the socket
    /// could not be bound to it. Callers should fall back to an unbound
    /// socket rather than give up.
    pub async fn bind_socket_to_peer(
        &self,
        socket: &Socket,
        peer: IpAddr,
    ) -> Result<bool, PlatformNetworkError> {
        if !self.requires_socket_binding() {
            return Ok(false);
        }
        let Some(link_id) = self.link_for_addr(peer) else {
            return Ok(false);
        };
        self.bind_socket_to_link(socket, &link_id).await?;
        Ok(true)
    }

    /// Returns the local address to bind a socket to so that traffic leaves
    /// through link `id`.
    ///
    /// Returns `None` if the link is unknown or has no usable address.
    pub fn local_addr_for(&self, id: &LinkId) -> Option<IpAddr> {
        self.link(id)?
            .addresses
            .iter()
            .map(|a| a.address)
            .find(|ip| is_usable(*ip))
    }

    /// Locks the activation records, recovering from a poisoned lock.
    fn records(&self) -> MutexGuard<'_, Vec<ActivationRecord>> {
        self.inner
            .activations
            .lock()
            .unwrap_or_else(|p| p.into_inner())
    }

    /// Removes and returns the record for `handle`, if there is one.
    fn take_record(&self, handle: &str) -> Option<ActivationRecord> {
        let mut records = self.records();
        let position = records.iter().position(|r| r.handle == handle)?;
        Some(records.remove(position))
    }

    /// Creates, enables or joins a network.
    ///
    /// Requests must be user-initiated.
    ///
    /// A request that needs a permission or the user's involvement is still
    /// passed to the provider: the provider starts the prompt and the
    /// outcome reports what the user actually did. A user who declines
    /// produces [`NetlinkError::Platform`] with a message saying so.
    ///
    /// # Errors
    ///
    /// Returns [`NetlinkError::Unsupported`], without calling the platform,
    /// if the provider did not declare the needed capability or reports the
    /// request unsupported. Returns [`NetlinkError::Unavailable`], also
    /// without calling the platform, if the provider reports it blocked for
    /// now. Returns [`NetlinkError::Platform`] if the platform fails or the
    /// user declines.
    pub async fn activate(
        &self,
        request: ActivationRequest,
    ) -> Result<ActivationOutcome, NetlinkError> {
        if !self.capabilities().supports(&request) {
            tracing::debug!(
                request = request.kind_name(),
                "network activation unsupported by provider"
            );
            return Err(NetlinkError::Unsupported(request));
        }
        let support = self.activation_support(&request);
        match support.status {
            SupportStatus::Supported => {}
            SupportStatus::Unsupported => {
                tracing::debug!(
                    request = request.kind_name(),
                    "network activation unsupported by provider"
                );
                return Err(NetlinkError::Unsupported(request));
            }
            SupportStatus::TemporarilyUnavailable => {
                let reason = support
                    .detail
                    .unwrap_or_else(|| "the platform cannot do this right now".to_string());
                tracing::debug!(
                    request = request.kind_name(),
                    %reason,
                    "network activation temporarily unavailable"
                );
                return Err(NetlinkError::Unavailable { request, reason });
            }
        }
        if support.requires_permission || support.requires_user_interaction {
            tracing::debug!(
                request = request.kind_name(),
                requires_permission = support.requires_permission,
                requires_user_interaction = support.requires_user_interaction,
                "network activation needs the user; the provider will ask"
            );
        }
        let outcome = self.inner.provider.activate(request).await?;
        tracing::debug!(handle = %outcome.handle, changed_system = outcome.changed_system, "network activated");
        self.records().push(ActivationRecord {
            handle: outcome.handle.clone(),
            changed_system: outcome.changed_system,
        });
        Ok(outcome)
    }

    /// Undoes one activation, but only if it changed the system.
    ///
    /// If the activation changed nothing, the record is removed and the
    /// platform is not called.
    ///
    /// # Errors
    ///
    /// Returns [`NetlinkError::UnknownActivation`] if `handle` is not
    /// recorded, or [`NetlinkError::Platform`] if the platform fails to undo
    /// the change.
    pub async fn deactivate(&self, handle: &str) -> Result<(), NetlinkError> {
        tracing::debug!(handle, "deactivating network");
        let Some(record) = self.take_record(handle) else {
            return Err(NetlinkError::UnknownActivation(handle.to_string()));
        };
        if record.changed_system {
            self.inner.provider.deactivate(&record.handle).await?;
        } else {
            tracing::trace!(handle, "activation changed nothing; skipping platform undo");
        }
        Ok(())
    }

    /// Undoes everything this manager activated, newest first.
    ///
    /// Activations that changed nothing are skipped. Failures are logged and
    /// do not stop the remaining cleanup.
    pub async fn deactivate_all(&self) {
        let records: Vec<ActivationRecord> = self.records().drain(..).collect();
        let count = records.len();
        if count > 0 {
            tracing::debug!(count, "undoing network activations");
        }
        for record in records.into_iter().rev() {
            if !record.changed_system {
                continue;
            }
            if let Err(error) = self.inner.provider.deactivate(&record.handle).await {
                tracing::warn!(handle = %record.handle, %error, "failed to undo a network activation");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::platform::NetworkChange;
    use super::*;

    /// A provider whose links are set by the test.
    struct TestProvider {
        links: Mutex<Vec<PlatformLink>>,
        changed: watch::Sender<NetworkChange>,
    }

    impl TestProvider {
        fn new(links: Vec<PlatformLink>) -> Arc<Self> {
            let (changed, _) = watch::channel(NetworkChange::Initial);
            Arc::new(Self {
                links: Mutex::new(links),
                changed,
            })
        }

        /// Replaces the links and notifies subscribers.
        fn set(&self, links: Vec<PlatformLink>) {
            *self.links.lock().unwrap() = links;
            self.changed.send_replace(NetworkChange::Other);
        }
    }

    #[async_trait::async_trait]
    impl NetworkLinkProvider for TestProvider {
        async fn get_links(&self) -> Result<Vec<PlatformLink>, PlatformNetworkError> {
            Ok(self.links.lock().unwrap().clone())
        }

        fn watch(&self) -> watch::Receiver<NetworkChange> {
            self.changed.subscribe()
        }

        async fn bind_socket(
            &self,
            _socket: &socket2::Socket,
            _link_id: &LinkId,
        ) -> Result<(), PlatformNetworkError> {
            Err(PlatformNetworkError::unsupported("socket binding"))
        }
    }

    /// Builds a link with the given id, state and `(address, prefix)` pairs.
    fn link(id: &str, state: LinkState, addresses: &[(&str, u8)]) -> PlatformLink {
        PlatformLink {
            id: LinkId(id.to_string()),
            name: id.to_string(),
            kind: LinkKind::Other,
            role: NetworkRole::Unknown,
            state,
            addresses: addresses
                .iter()
                .map(|(ip, prefix_len)| LinkAddress {
                    address: ip.parse().unwrap(),
                    prefix_len: *prefix_len,
                })
                .collect(),
            metrics: LinkMetrics::default(),
        }
    }

    #[test]
    fn subnet_matching() {
        let addr = LinkAddress {
            address: "192.168.1.5".parse().unwrap(),
            prefix_len: 24,
        };
        assert!(addr.contains("192.168.1.200".parse().unwrap()));
        assert!(!addr.contains("192.168.2.1".parse().unwrap()));
        let any = LinkAddress {
            address: "10.0.0.1".parse().unwrap(),
            prefix_len: 0,
        };
        assert!(!any.contains("10.0.0.2".parse().unwrap()));
    }

    #[tokio::test]
    async fn refresh_derives_readiness_and_publishes_events() {
        let provider = TestProvider::new(vec![link("wifi", LinkState::Up, &[("192.168.1.5", 24)])]);
        let manager = NetworkLinkManager::new(provider.clone());
        let mut events = manager.subscribe();
        assert_eq!(manager.status(), NetworkStatus::Starting);

        manager.refresh().await;
        assert_eq!(manager.status(), NetworkStatus::HasReadyLink);
        assert!(matches!(
            events.try_recv(),
            Ok(LinkEvent::Added(l)) if l.readiness == LinkReadiness::Ready
        ));

        provider.set(vec![link("wifi", LinkState::Up, &[("10.0.0.2", 24)])]);
        manager.refresh().await;
        assert!(matches!(
            events.try_recv(),
            Ok(LinkEvent::AddressesChanged { .. })
        ));

        provider.set(vec![link("wifi", LinkState::Down, &[("10.0.0.2", 24)])]);
        manager.refresh().await;
        assert_eq!(manager.status(), NetworkStatus::NoReadyLink);

        provider.set(vec![]);
        manager.refresh().await;
        assert!(manager.links().is_empty());
    }

    #[tokio::test]
    async fn links_without_addresses_are_kept_but_not_ready() {
        let provider = TestProvider::new(vec![
            link("down", LinkState::Up, &[]),
            link("dup", LinkState::Up, &[("192.168.5.2", 24)]),
            link("dup", LinkState::Up, &[("192.168.6.2", 24)]),
        ]);
        let manager = NetworkLinkManager::new(provider);
        manager.refresh().await;
        let links = manager.links();
        assert_eq!(links.len(), 2, "duplicate ids are dropped");
        assert_eq!(
            manager.link(&LinkId("down".into())).unwrap().readiness,
            LinkReadiness::NotReady
        );
    }

    #[tokio::test]
    async fn link_for_addr_and_activation_gate() {
        let provider = TestProvider::new(vec![
            link("eth", LinkState::Up, &[("192.168.1.5", 24)]),
            link("hotspot", LinkState::Up, &[("192.168.137.1", 24)]),
        ]);
        let manager = NetworkLinkManager::new(provider);
        manager.refresh().await;
        assert_eq!(
            manager.link_for_addr("192.168.137.9".parse().unwrap()),
            Some(LinkId("hotspot".into()))
        );
        assert_eq!(manager.link_for_addr("172.16.0.1".parse().unwrap()), None);

        let error = manager
            .activate(ActivationRequest::StartHotspot {
                band: platform::HotspotBand::Auto,
            })
            .await
            .unwrap_err();
        assert!(matches!(error, NetlinkError::Unsupported(_)));
    }

    /// A provider like a phone's: sockets must be bound to a link, and it
    /// records which links it was asked to bind.
    struct BindingProvider {
        links: Vec<PlatformLink>,
        bound: Mutex<Vec<String>>,
        refuse: bool,
        changed: watch::Sender<NetworkChange>,
    }

    impl BindingProvider {
        fn new(links: Vec<PlatformLink>, refuse: bool) -> Arc<Self> {
            let (changed, _) = watch::channel(NetworkChange::Initial);
            Arc::new(Self {
                links,
                bound: Mutex::new(Vec::new()),
                refuse,
                changed,
            })
        }
    }

    #[async_trait::async_trait]
    impl NetworkLinkProvider for BindingProvider {
        async fn get_links(&self) -> Result<Vec<PlatformLink>, PlatformNetworkError> {
            Ok(self.links.clone())
        }

        fn watch(&self) -> watch::Receiver<NetworkChange> {
            self.changed.subscribe()
        }

        fn requires_socket_binding(&self) -> bool {
            true
        }

        async fn bind_socket(
            &self,
            _socket: &socket2::Socket,
            link_id: &LinkId,
        ) -> Result<(), PlatformNetworkError> {
            self.bound.lock().unwrap().push(link_id.0.clone());
            if self.refuse {
                Err(PlatformNetworkError::new("not an Android network"))
            } else {
                Ok(())
            }
        }
    }

    fn tcp_socket() -> socket2::Socket {
        socket2::Socket::new(
            socket2::Domain::IPV4,
            socket2::Type::STREAM,
            Some(socket2::Protocol::TCP),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn a_peer_is_bound_to_the_link_that_reaches_it() {
        let provider = BindingProvider::new(
            vec![
                link("wlan0", LinkState::Up, &[("192.168.0.101", 24)]),
                link("wlan1", LinkState::Up, &[("192.168.137.50", 24)]),
            ],
            false,
        );
        let manager = NetworkLinkManager::new(provider.clone());
        manager.refresh().await;
        assert!(manager.requires_socket_binding());

        let socket = tcp_socket();
        assert_eq!(
            manager
                .bind_socket_to_peer(&socket, "192.168.137.1".parse().unwrap())
                .await,
            Ok(true)
        );
        assert_eq!(provider.bound.lock().unwrap().as_slice(), ["wlan1"]);

        // A peer on no known link is left to the system's own routing.
        assert_eq!(
            manager
                .bind_socket_to_peer(&socket, "172.16.5.5".parse().unwrap())
                .await,
            Ok(false)
        );
        assert_eq!(provider.bound.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_link_the_platform_cannot_bind_falls_back_to_its_address() {
        let provider = BindingProvider::new(
            vec![link("ap0", LinkState::Up, &[("10.255.255.1", 24)])],
            true,
        );
        let manager = NetworkLinkManager::new(provider.clone());
        manager.refresh().await;

        // 10.255.255.1 is not an address this machine owns, so the address
        // bind fails too, and the error says that both ways were tried.
        let error = manager
            .bind_socket_to_peer(&tcp_socket(), "10.255.255.9".parse().unwrap())
            .await
            .unwrap_err();
        assert!(error.0.contains("not an Android network"), "{error}");
        assert!(error.0.contains("also failed"), "{error}");
    }

    #[tokio::test]
    async fn platforms_that_route_by_address_are_left_alone() {
        let provider = TestProvider::new(vec![link("eth", LinkState::Up, &[("192.168.1.5", 24)])]);
        let manager = NetworkLinkManager::new(provider);
        manager.refresh().await;
        assert!(!manager.requires_socket_binding());
        assert_eq!(
            manager
                .bind_socket_to_peer(&tcp_socket(), "192.168.1.9".parse().unwrap())
                .await,
            Ok(false)
        );
    }

    /// A provider that supports enabling Wi-Fi only with the user's help,
    /// and can be switched into a blocked state.
    struct UserMediatedProvider {
        blocked: std::sync::atomic::AtomicBool,
        activations: std::sync::atomic::AtomicUsize,
        changed: watch::Sender<NetworkChange>,
    }

    impl UserMediatedProvider {
        fn new() -> Arc<Self> {
            let (changed, _) = watch::channel(NetworkChange::Initial);
            Arc::new(Self {
                blocked: std::sync::atomic::AtomicBool::new(false),
                activations: std::sync::atomic::AtomicUsize::new(0),
                changed,
            })
        }
    }

    #[async_trait::async_trait]
    impl NetworkLinkProvider for UserMediatedProvider {
        async fn get_links(&self) -> Result<Vec<PlatformLink>, PlatformNetworkError> {
            Ok(Vec::new())
        }

        fn watch(&self) -> watch::Receiver<NetworkChange> {
            self.changed.subscribe()
        }

        async fn bind_socket(
            &self,
            _socket: &socket2::Socket,
            _link_id: &LinkId,
        ) -> Result<(), PlatformNetworkError> {
            Err(PlatformNetworkError::unsupported("socket binding"))
        }

        fn capabilities(&self) -> ProviderCapabilities {
            ProviderCapabilities {
                can_enable_wifi: true,
                ..ProviderCapabilities::default()
            }
        }

        fn activation_support(&self, request: &ActivationRequest) -> ActivationSupport {
            match request {
                ActivationRequest::EnableWifi => {
                    if self.blocked.load(std::sync::atomic::Ordering::SeqCst) {
                        ActivationSupport::temporarily_unavailable("Airplane mode is on")
                    } else {
                        ActivationSupport {
                            requires_user_interaction: true,
                            limited: true,
                            detail: Some("The system Wi-Fi panel asks the user".to_string()),
                            ..ActivationSupport::immediate()
                        }
                    }
                }
                _ => ActivationSupport::unsupported("not supported"),
            }
        }

        async fn activate(
            &self,
            _request: ActivationRequest,
        ) -> Result<ActivationOutcome, PlatformNetworkError> {
            self.activations
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(ActivationOutcome {
                handle: "wifi".to_string(),
                credentials: None,
                changed_system: true,
            })
        }
    }

    #[tokio::test]
    async fn user_mediated_request_is_supported_but_not_immediate() {
        let provider = UserMediatedProvider::new();
        let manager = NetworkLinkManager::new(provider.clone());

        let support = manager.activation_support(&ActivationRequest::EnableWifi);
        assert!(support.is_supported());
        assert!(support.requires_user_interaction);
        assert!(!support.is_immediately_executable());

        let outcome = manager
            .activate(ActivationRequest::EnableWifi)
            .await
            .unwrap();
        assert_eq!(outcome.handle, "wifi");
        assert_eq!(
            provider
                .activations
                .load(std::sync::atomic::Ordering::SeqCst),
            1
        );
    }

    #[tokio::test]
    async fn blocked_request_never_reaches_the_platform() {
        let provider = UserMediatedProvider::new();
        provider
            .blocked
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let manager = NetworkLinkManager::new(provider.clone());

        let error = manager
            .activate(ActivationRequest::EnableWifi)
            .await
            .unwrap_err();
        assert!(matches!(error, NetlinkError::Unavailable { .. }));
        assert_eq!(
            provider
                .activations
                .load(std::sync::atomic::Ordering::SeqCst),
            0
        );

        // A request the provider does not declare is unsupported, not blocked.
        let error = manager
            .activate(ActivationRequest::StartHotspot {
                band: platform::HotspotBand::Auto,
            })
            .await
            .unwrap_err();
        assert!(matches!(error, NetlinkError::Unsupported(_)));
    }
}
