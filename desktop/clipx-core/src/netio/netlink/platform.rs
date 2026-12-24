//! Platform integration for Netlink.
//!
//! This module defines the interfaces through which Netlink uses the
//! networking facilities of each operating system. It translates
//! OS-specific networking APIs into ClipX's cross-platform link model.
//!
//! The platform layer is responsible for:
//!
//! - discovering local network interfaces and reading their properties and
//!   state,
//! - detecting platform-level network changes, and
//! - performing platform-specific operations when needed, such as binding a
//!   socket to a particular network or starting a hotspot.
//!
//! Each platform implements these capabilities in its own way. Windows and
//! Linux can use native Rust implementations, while Android networking
//! requires calling Android APIs through the Kotlin/UniFFI boundary.
//!
//! Platform-specific details must stay inside this layer. The rest of
//! Netlink should depend only on the common types and traits defined here,
//! never directly on operating-system APIs.
//!
//! # Responsibilities
//!
//! - Enumerate local network interfaces and report their properties.
//! - Report interface state, assigned addresses, and any other available
//!   network information.
//! - Notify callers when interfaces or their state change.
//! - Provide platform-specific operations, such as binding sockets to a
//!   link or creating and joining networks.
//! - Convert platform-specific failures into [`PlatformNetworkError`].
//!
//! # Architecture
//!
//! Implementations of [`NetworkLinkProvider`] supply the platform
//! capabilities used by [`super::NetworkLinkManager`]. Providers report
//! facts as [`PlatformLink`]s. The manager owns the common link model,
//! derives readiness, and coordinates link management independently of the
//! underlying operating system.
//!
//! This layer deals only with *local* networking capabilities and
//! resources. Remote peer discovery, peer identities, and peer-path
//! selection are outside its scope.

use socket2::Socket;
use tokio::sync::watch;

use super::{LinkAddress, LinkId, LinkKind, LinkMetrics, LinkState, NetworkRole};

use core::fmt;
use std::error::Error;

/// A link as reported by a platform provider.
///
/// This has every property of a [`NetworkLink`](super::NetworkLink) except
/// readiness. The `NetworkLinkManager` derives readiness from the state and
/// addresses reported here, so a provider cannot get it wrong.
///
/// Use `Unknown` (or `None` for metrics) for any property the platform
/// cannot determine. Never guess.
#[derive(Debug, Clone, PartialEq)]
pub struct PlatformLink {
    /// Stable identifier of the interface within the platform.
    ///
    /// Must be non-empty and unique among the links of one snapshot; the
    /// manager drops violations.
    pub id: LinkId,

    /// Human-readable interface name or description.
    pub name: String,

    /// The networking technology of the interface.
    pub kind: LinkKind,

    /// How the local device uses the interface in its network.
    pub role: NetworkRole,

    /// Operational state reported by the platform.
    pub state: LinkState,

    /// IP addresses currently assigned to the interface. May be empty.
    pub addresses: Vec<LinkAddress>,

    /// Nominal quality figures. Fill in only what the platform reports, and
    /// set [`ProviderCapabilities::reports_metrics`] accordingly.
    pub metrics: LinkMetrics,
}

/// Platform-specific source of local network-link information and
/// operations.
///
/// Each supported platform provides an implementation that can enumerate
/// network interfaces and convert platform data into [`PlatformLink`]s.
///
/// The provider gathers information and performs platform operations. The
/// `NetworkLinkManager` maintains the current link snapshot, derives
/// readiness, interprets changes, and coordinates link management.
///
/// Implementations may use different operating-system APIs, but callers
/// must not need to know which ones.
#[async_trait::async_trait]
pub trait NetworkLinkProvider: Send + Sync {
    /// Returns the network interfaces currently known to the platform.
    ///
    /// The result is a point-in-time snapshot, not a stream of changes; use
    /// [`watch`](Self::watch) to learn when to fetch a new one. Interfaces
    /// are included even if they are down, disconnected, or have no IP
    /// address assigned.
    ///
    /// Each returned link should contain every property the platform can
    /// determine. Properties that cannot be determined should be reported
    /// as `Unknown`.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformNetworkError`] if the platform cannot provide the
    /// interface information.
    async fn get_links(&self) -> Result<Vec<PlatformLink>, PlatformNetworkError>;

    /// Subscribes to network changes reported by the platform.
    ///
    /// This does not wait for anything: it returns a receiver immediately.
    /// Providers that need setup work, such as registering platform
    /// callbacks, should do it when they are created, not here.
    ///
    /// The returned receiver is updated whenever the provider detects a
    /// change in the local network environment. Examples include:
    ///
    /// - an interface appearing or disappearing,
    /// - Wi-Fi connecting or disconnecting,
    /// - an IP address changing,
    /// - a Wi-Fi Direct group being created or removed,
    /// - the network becoming available or losing connectivity.
    ///
    /// A `watch` channel only retains the latest value, so rapid changes
    /// may be coalesced. Treat a notification as a signal that something
    /// changed, and call [`get_links`](Self::get_links) to obtain the
    /// current state instead of reconstructing it from individual
    /// [`NetworkChange`] values.
    fn watch(&self) -> watch::Receiver<NetworkChange>;

    /// Binds `socket` to the link identified by `link_id`, so that its
    /// traffic is sent and received over that link.
    ///
    /// This hides platform differences in how binding is done. It is
    /// especially important on Android, where a socket must be bound
    /// through the platform's network APIs to use a specific network.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformNetworkError`] if the link does not exist, no
    /// longer exists, or the platform refuses or cannot perform the binding.
    async fn bind_socket(
        &self,
        socket: &Socket,
        link_id: &LinkId,
    ) -> Result<(), PlatformNetworkError>;

    /// Whether a socket must be bound to a link for its traffic to use it.
    ///
    /// On Android a network the app joined for itself (a hotspot or a
    /// Wi-Fi Direct group hosted by another device) is not the default
    /// network. A socket that is not bound to it goes out over the default
    /// network instead, so connections cannot be started toward peers on that
    /// link, even though connections the peer starts still work. Providers
    /// for such platforms return `true`, and the transport and discovery then
    /// bind their outgoing sockets with [`bind_socket`](Self::bind_socket).
    ///
    /// Desktop platforms route by address and return `false` (the default),
    /// which leaves their sockets untouched.
    fn requires_socket_binding(&self) -> bool {
        false
    }

    /// Whether the activation behind `handle` is still in effect. `None` means
    /// the provider cannot tell (the default); callers must then assume it is.
    async fn activation_alive(&self, _handle: &str) -> Option<bool> {
        None
    }

    /// Leaves the Wi-Fi Direct group formed with nearby devices, if any.
    async fn disconnect_wifi_direct(&self) -> Result<(), PlatformNetworkError> {
        Err(PlatformNetworkError::unsupported("Wi-Fi Direct disconnect"))
    }

    /// Returns the optional operations this provider supports.
    ///
    /// Capabilities differ between platforms and OS versions. They say
    /// whether an operation is supported, not whether it can run without
    /// the user: newer Android versions do not let an app turn Wi-Fi on
    /// directly, but can ask the user to, and that still counts as
    /// supported. Use [`activation_support`](Self::activation_support) to
    /// learn what a request needs right now. Callers should check this
    /// before calling [`activate`](Self::activate).
    ///
    /// The default implementation reports no capabilities.
    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities::default()
    }

    /// Whether the Wi-Fi radio is on. Defaults to unknown, which callers
    /// treat as "do not claim anything".
    async fn wifi_radio_state(&self) -> WifiRadioState {
        WifiRadioState::Unknown
    }

    /// Describes what `request` needs right now before it can run.
    ///
    /// [`capabilities`](Self::capabilities) answers whether the platform
    /// supports an operation at all. This answers a different question:
    /// whether the operation can run immediately, or only after the user
    /// grants a permission or completes a system prompt, or whether it is
    /// blocked for now. A user-mediated operation is still a supported one,
    /// so a provider that can only ask the user to turn Wi-Fi on declares
    /// `can_enable_wifi` and reports `requires_user_interaction` here.
    ///
    /// The answer reflects the current state, so it can change between
    /// calls (a permission gets granted, Wi-Fi gets switched on).
    ///
    /// The manager only calls [`activate`](Self::activate) for requests
    /// whose status is [`SupportStatus::Supported`]. Providers must keep
    /// this consistent with [`capabilities`](Self::capabilities): a request
    /// the capabilities do not declare is never reported as supported.
    ///
    /// The default implementation reports every declared capability as
    /// immediately executable and everything else as unsupported.
    fn activation_support(&self, request: &ActivationRequest) -> ActivationSupport {
        if self.capabilities().supports(request) {
            ActivationSupport::immediate()
        } else {
            ActivationSupport::unsupported(format!(
                "{} is not supported on this platform",
                request.kind_name()
            ))
        }
    }

    /// Performs a platform operation that creates, enables, or joins a
    /// network, as described by an [`ActivationRequest`].
    ///
    /// This single entry point keeps the trait small: new platform features
    /// are added as [`ActivationRequest`] variants rather than as new trait
    /// methods.
    ///
    /// Not every provider supports every request. Check
    /// [`capabilities`](Self::capabilities) (see
    /// [`ProviderCapabilities::supports`]) before calling.
    ///
    /// The returned [`ActivationOutcome`] contains a handle that must later
    /// be passed to [`deactivate`](Self::deactivate) to undo the operation.
    ///
    /// The default implementation always fails with an "unsupported" error.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformNetworkError`] if the request is unsupported or
    /// the platform fails to carry it out.
    async fn activate(
        &self,
        _request: ActivationRequest,
    ) -> Result<ActivationOutcome, PlatformNetworkError> {
        Err(PlatformNetworkError::unsupported("link activation"))
    }

    /// Undoes a previous [`activate`](Self::activate) call.
    ///
    /// `handle` is the opaque value returned in
    /// [`ActivationOutcome::handle`]. It tells the provider which resource
    /// to release. Its format is private to the provider and callers must
    /// not interpret it.
    ///
    /// The default implementation always fails with an "unsupported" error.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformNetworkError`] if the handle is unknown, the
    /// operation is unsupported, or the platform fails to undo the change.
    async fn deactivate(&self, _handle: &str) -> Result<(), PlatformNetworkError> {
        Err(PlatformNetworkError::unsupported("link deactivation"))
    }

    /// Subscribes to Wi-Fi Direct discovery changes, or `None` if unsupported.
    /// Like [`watch`](Self::watch), this is a bare "something changed" signal;
    /// call [`p2p_snapshot`](Self::p2p_snapshot) for the state.
    fn watch_p2p(&self) -> Option<watch::Receiver<()>> {
        None
    }

    /// Returns nearby devices and pending incoming requests.
    async fn p2p_snapshot(&self) -> Result<P2pSnapshot, PlatformNetworkError> {
        Err(PlatformNetworkError::unsupported("Wi-Fi Direct discovery"))
    }
}

/// A change in the local network environment, reported by the platform
/// through [`NetworkLinkProvider::watch`].
///
/// Providers should send the most specific variant they can, and use
/// [`Other`](Self::Other) only as a fallback. The manager treats every
/// variant, including unknown future ones, as a signal to re-read the links.
///
/// This enum is `#[non_exhaustive]`: new variants may be added in the
/// future, so `match` expressions need a wildcard arm.
#[non_exhaustive]
#[derive(Debug, Clone, Eq, PartialEq)]
pub enum NetworkChange {
    /// No change has been reported yet. This is the initial value of the
    /// watch channel.
    Initial,
    /// A network interface became available.
    Appear,
    /// A network interface was removed or became unavailable.
    Disappear,
    /// An interface went up or down, or its carrier/link state changed.
    StateChanged,
    /// An IP address was added to, removed from, or changed on an interface.
    AddressChanged,
    /// Wi-Fi connected to a network.
    WifiConnected,
    /// Wi-Fi disconnected from a network.
    WifiDisconnected,
    /// A Wi-Fi Direct group was created.
    WifiDirectGroupCreated,
    /// A Wi-Fi Direct group was removed.
    WifiDirectGroupRemoved,
    /// The device gained network connectivity.
    NetworkAvailable,
    /// The device lost network connectivity.
    NetworkLost,
    /// Link metrics changed (signal strength, speed, metered status).
    MetricsChanged,
    /// A change the provider detected but cannot classify, for example when
    /// it only notices that the set of links differs from the previous one.
    /// Call [`get_links`](NetworkLinkProvider::get_links) to see the current
    /// state.
    Other,
}

/// The optional operations a provider supports beyond reporting links.
///
/// Every capability defaults to `false`. Providers must set a flag to
/// `true` only if the corresponding operation works on the current platform
/// and OS version.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProviderCapabilities {
    /// The provider fills in [`LinkMetrics`] (speed, signal strength, and
    /// whether the connection is metered).
    pub reports_metrics: bool,
    /// The provider can turn Wi-Fi on ([`ActivationRequest::EnableWifi`]).
    pub can_enable_wifi: bool,
    /// The provider can start a hotspot ([`ActivationRequest::StartHotspot`]).
    pub can_host_hotspot: bool,
    /// The hotspot can be asked to use the 5 GHz band
    /// ([`HotspotBand::FiveGhz`]). This can change while the program runs,
    /// because it depends on the connection the hotspot would share.
    pub can_choose_hotspot_band: bool,
    /// The provider can create a Wi-Fi Direct group
    /// ([`ActivationRequest::StartWifiDirectGroup`]).
    pub can_host_wifi_direct_group: bool,
    /// The provider can join a network hosted by another device
    /// ([`ActivationRequest::JoinNetwork`]).
    pub can_join_network: bool,
    /// The provider supports real (non-legacy) Wi-Fi Direct: discovery,
    /// negotiated connect, and accepting requests.
    pub can_wifi_direct_p2p: bool,
}

impl ProviderCapabilities {
    /// Returns `true` if the provider supports the given activation request.
    pub fn supports(&self, request: &ActivationRequest) -> bool {
        match request {
            ActivationRequest::EnableWifi => self.can_enable_wifi,
            ActivationRequest::StartHotspot { .. } => self.can_host_hotspot,
            ActivationRequest::StartWifiDirectGroup => self.can_host_wifi_direct_group,
            ActivationRequest::JoinNetwork(_) => self.can_join_network,
            ActivationRequest::StartWifiDirectDiscovery
            | ActivationRequest::ConnectWifiDirectPeer(_)
            | ActivationRequest::AcceptWifiDirectRequest(_) => self.can_wifi_direct_p2p,
        }
    }
}

/// Whether the Wi-Fi radio is on, as reported by
/// [`NetworkLinkProvider::wifi_radio_state`].
///
/// This is an observation, not a request: it says nothing about whether the
/// radio is connected to a network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WifiRadioState {
    /// The platform cannot tell. Callers must not assume either way.
    #[default]
    Unknown,
    On,
    Off,
    /// There is no Wi-Fi radio at all.
    Unavailable,
}

/// Whether the platform can carry out a request at all, as reported by
/// [`NetworkLinkProvider::activation_support`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupportStatus {
    /// The request can be made. It may still need a permission or a user
    /// action first; see [`ActivationSupport`].
    Supported,
    /// The platform supports the request, but a system or hardware
    /// condition blocks it right now (for example Wi-Fi is off, or a
    /// required system service is disabled). It may become available later.
    TemporarilyUnavailable,
    /// The platform cannot perform the request.
    Unsupported,
}

/// What a request needs before it can run, as reported by
/// [`NetworkLinkProvider::activation_support`].
///
/// Support is not the same as permission to run immediately. The
/// requirement flags describe what has to happen first, and they combine:
/// an operation can need a runtime permission and a system prompt, and also
/// carry limitations.
///
/// The core uses this to decide what to offer and how to explain it. The
/// details of how the platform satisfies a requirement stay inside the
/// provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivationSupport {
    /// Whether the request is supported, blocked for now, or impossible.
    pub status: SupportStatus,
    /// A runtime permission has to be granted first. The provider asks for
    /// it itself when the request runs.
    pub requires_permission: bool,
    /// The user has to complete a system prompt or settings screen. The
    /// provider starts it when the request runs, and the result reports
    /// what the user actually did.
    pub requires_user_interaction: bool,
    /// The operation works but with platform-specific limitations that the
    /// caller should know about. Explained in `detail`.
    pub limited: bool,
    /// A short explanation, suitable for showing to users, of the
    /// requirement, limitation or reason.
    pub detail: Option<String>,
}

impl ActivationSupport {
    /// Supported, with nothing to do first.
    pub fn immediate() -> Self {
        Self {
            status: SupportStatus::Supported,
            requires_permission: false,
            requires_user_interaction: false,
            limited: false,
            detail: None,
        }
    }

    /// The platform cannot perform the request.
    pub fn unsupported(detail: impl Into<String>) -> Self {
        Self {
            status: SupportStatus::Unsupported,
            detail: Some(detail.into()),
            ..Self::immediate()
        }
    }

    /// The platform supports the request, but not right now.
    pub fn temporarily_unavailable(detail: impl Into<String>) -> Self {
        Self {
            status: SupportStatus::TemporarilyUnavailable,
            detail: Some(detail.into()),
            ..Self::immediate()
        }
    }

    /// Returns `true` if the request can be made now, possibly after a
    /// permission prompt or user action.
    pub fn is_supported(&self) -> bool {
        self.status == SupportStatus::Supported
    }

    /// Returns `true` if the request can run without any permission or
    /// user action.
    pub fn is_immediately_executable(&self) -> bool {
        self.is_supported() && !self.requires_permission && !self.requires_user_interaction
    }
}

/// The band a Wi-Fi network is actually using.
///
/// This is an observation about a network that exists. It is not a
/// preference: see [`HotspotBand`] for what a hotspot should be asked to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WifiBand {
    Ghz24,
    Ghz5,
    Ghz6,
}

impl WifiBand {
    /// The band of a channel frequency in MHz. Use the frequency, never the
    /// channel number: channel numbers overlap between 5 and 6 GHz.
    pub fn from_mhz(mhz: u32) -> Option<Self> {
        match mhz {
            2400..=2500 => Some(Self::Ghz24),
            5150..=5895 => Some(Self::Ghz5),
            5925..=7125 => Some(Self::Ghz6),
            _ => None,
        }
    }
}

/// The network name and password needed to join a Wi-Fi network.
///
/// These are the values encoded in the "scan to join" QR code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinCredentials {
    /// The network name (SSID).
    pub ssid: String,
    /// The network password.
    pub passphrase: String,
    /// The band the network really uses, if known. `None` means the joiner
    /// must not force one.
    pub band: Option<WifiBand>,
}

/// Opaque identifier of a nearby Wi-Fi Direct device found by discovery.
/// Only the provider interprets it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct P2pPeerId(pub String);

/// Opaque identifier of an incoming Wi-Fi Direct connection request.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct P2pRequestId(pub String);

/// A nearby device found by Wi-Fi Direct discovery. This is a device, not
/// a link: no interface exists until a group forms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct P2pPeer {
    pub id: P2pPeerId,
    /// Name the device advertises, for showing to the user.
    pub name: String,
}

/// A nearby device asking to connect to this one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct P2pIncomingRequest {
    pub id: P2pRequestId,
    pub from: P2pPeer,
}

/// Point-in-time view of Wi-Fi Direct discovery.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct P2pSnapshot {
    pub peers: Vec<P2pPeer>,
    pub incoming_requests: Vec<P2pIncomingRequest>,
}

/// Which Wi-Fi band a hotspot should use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HotspotBand {
    /// Let the system choose. This is what every hotspot did before the
    /// band could be asked for, and it never changes the system's own setting.
    #[default]
    Auto,
    /// Ask for 5 GHz. If the hotspot cannot use it, starting fails with an
    /// error instead of quietly using another band.
    FiveGhz,
}

/// A request to create, enable, or join a network, passed to
/// [`NetworkLinkProvider::activate`].
///
/// Requests must always be initiated by the user (see `netlink.md`, 13).
/// Never issue one automatically.
///
/// This enum is `#[non_exhaustive]`: more request types may be added in the
/// future.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivationRequest {
    /// Turn Wi-Fi on.
    EnableWifi,
    /// Start a hotspot hosted by this device. `band` is a preference that
    /// only a provider reporting
    /// [`can_choose_hotspot_band`](ProviderCapabilities::can_choose_hotspot_band)
    /// honors; the others ignore it.
    StartHotspot { band: HotspotBand },
    /// Create a Wi-Fi Direct group with this device as the group owner,
    /// exposed to other devices as a legacy access point.
    StartWifiDirectGroup,
    /// Join a network hosted by another device (the QR-code flow).
    JoinNetwork(JoinCredentials),
    /// Start discovering, and being discoverable by, nearby Wi-Fi Direct devices.
    StartWifiDirectDiscovery,
    /// Connect to a discovered device. The group owner is negotiated.
    ConnectWifiDirectPeer(P2pPeerId),
    /// Accept an incoming request, after the user has confirmed it.
    AcceptWifiDirectRequest(P2pRequestId),
}

impl ActivationRequest {
    /// A short, stable name for the kind of request, for logs and error
    /// messages. Unlike the `Debug` output, it never includes credentials.
    pub fn kind_name(&self) -> &'static str {
        match self {
            ActivationRequest::EnableWifi => "enable Wi-Fi",
            ActivationRequest::StartHotspot { .. } => "start hotspot",
            ActivationRequest::StartWifiDirectGroup => "start Wi-Fi Direct group",
            ActivationRequest::JoinNetwork(_) => "join network",
            ActivationRequest::StartWifiDirectDiscovery => "start Wi-Fi Direct discovery",
            ActivationRequest::ConnectWifiDirectPeer(_) => "connect Wi-Fi Direct peer",
            ActivationRequest::AcceptWifiDirectRequest(_) => "accept Wi-Fi Direct request",
        }
    }
}

/// The result of a successful [`NetworkLinkProvider::activate`] call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivationOutcome {
    /// Opaque token identifying what was activated. Pass it to
    /// [`NetworkLinkProvider::deactivate`] to undo the activation.
    pub handle: String,
    /// For requests that host a network, the credentials another device
    /// needs in order to join it. `None` for requests that do not host one.
    pub credentials: Option<JoinCredentials>,
    /// `false` if the platform was already in the requested state, meaning
    /// this activation changed nothing. Only activations that changed the
    /// system should be undone on cleanup, so that state the user set up
    /// themselves is left alone.
    pub changed_system: bool,
}

/// An error returned by a platform-specific implementation while obtaining
/// network information or performing a network operation.
///
/// This type is the common error boundary of the platform layer. It lets
/// platform failures reach the `NetworkLinkManager` without exposing
/// OS-specific error types through the common Netlink API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformNetworkError(pub String);

impl PlatformNetworkError {
    /// Creates an error with the given description.
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }

    /// Creates an error stating that `operation` is not supported on the
    /// current platform.
    pub fn unsupported(operation: &str) -> Self {
        Self(format!("{operation} is not supported on this platform"))
    }
}

impl fmt::Display for PlatformNetworkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Platform network error: {}", self.0)
    }
}

impl Error for PlatformNetworkError {}
