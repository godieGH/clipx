use std::sync::Arc;

use super::adapter::{ActivationCompletion, DisconnectCompletion, NetworkChangeSink};

#[uniffi::export(with_foreign)]
pub trait ClipboardPlatform: Send + Sync {
    fn write_clipboard(&self, content: String);
    fn write_rich_text(&self, text: String, html: String);
    fn write_image(&self, width: u32, height: u32, rgba: Vec<u8>);
    fn save_file(&self, name: String, mime_type: String, data: Vec<u8>) -> String;
    fn save_file_from_path(&self, name: String, mime_type: String, source_path: String) -> String;
}

#[derive(uniffi::Enum)]
pub enum NotifierDecision {
    PairDecision(u8),
    IncomingClipboardDecision(u8),
}

#[uniffi::export(with_foreign)]
pub trait NotificationPlatform: Send + Sync {
    fn show_pair_request(&self, prompt_id: String, device_name: String);
    fn show_pair_code(&self, prompt_id: String, device_name: String, code: String);
    fn show_received_clipboard(
        &self,
        prompt_id: String,
        device_name: String,
        action: String,
        content: String,
        is_link: bool,
    );
    fn notify_info(&self, title: String, message: String);
}

#[uniffi::export(with_foreign)]
pub trait ClipxEventListener: Send + Sync {
    fn on_device_change(&self);
    fn on_clipboard_change(&self);
    fn on_pairing_change(&self, device_id: String, state: u8, message: String);
    fn on_file_transfer(
        &self,
        entry_id: String,
        file_id: String,
        file_name: String,
        direction: String,
        done: u64,
        total: u64,
        state: String,
        message: String,
        device_id: String,
        device_name: String,
        can_pause: bool,
    );
}

// ---------------------------------------------------------------------------
// Network provider contract
//
// Implemented by the host (Kotlin on Android). The adapter in `adapter.rs`
// turns these into the core's `MobileNetwork` interface. Every method is
// total: the host reports problems as values (`error`/`Failure` fields)
// instead of throwing, so a host bug can never unwind through Rust.
//
// Integers are signed so Kotlin does not have to deal with unsigned types.
// The adapter range-checks them.
// ---------------------------------------------------------------------------

/// Networking technology of an interface.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MobileLinkKind {
    Ethernet,
    Wifi,
    WifiDirect,
    Cellular,
    Tunnel,
    Other,
}

/// How this device uses an interface in its network.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MobileNetworkRole {
    Infrastructure,
    Hotspot,
    WifiDirectGroupOwner,
    WifiDirectClient,
    Unknown,
}

/// Operational state of an interface.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MobileLinkState {
    Unknown,
    Down,
    Up,
}

/// An IP address on an interface. `address` is a literal without a scope
/// suffix (no `%wlan0`).
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct MobileLinkAddress {
    pub address: String,
    pub prefix_len: i32,
}

/// Nominal link quality. `None` means the platform does not know.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct MobileLinkMetrics {
    /// Negotiated speed in bits per second.
    pub link_speed_bps: Option<i64>,
    /// Signal quality from 0 to 100.
    pub signal_percent: Option<i32>,
    pub metered: Option<bool>,
}

/// One interface as the host sees it. Readiness is not reported: the core
/// derives it.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct MobileNetworkLink {
    /// Stable, non-empty and unique among the links of one snapshot.
    pub id: String,
    pub name: String,
    pub kind: MobileLinkKind,
    pub role: MobileNetworkRole,
    pub state: MobileLinkState,
    pub addresses: Vec<MobileLinkAddress>,
    pub metrics: MobileLinkMetrics,
}

/// Result of reading the links. `error` is set when they could not be read.
#[derive(uniffi::Record, Clone, Debug)]
pub struct MobileLinksResult {
    pub links: Vec<MobileNetworkLink>,
    pub error: Option<String>,
}

/// Result of an operation with nothing to return. `error` is `None` on
/// success.
#[derive(uniffi::Record, Clone, Debug)]
pub struct MobileOperationResult {
    pub error: Option<String>,
}

/// What kind of change the host observed.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MobileNetworkChange {
    Appear,
    Disappear,
    StateChanged,
    AddressChanged,
    WifiConnected,
    WifiDisconnected,
    NetworkAvailable,
    NetworkLost,
    MetricsChanged,
    Other,
}

/// The optional operations the host supports. Support, not permission.
#[derive(uniffi::Record, Clone, Copy, Debug)]
pub struct MobileProviderCapabilities {
    pub reports_metrics: bool,
    pub can_enable_wifi: bool,
    pub can_host_hotspot: bool,
    pub can_host_wifi_direct_group: bool,
    pub can_join_network: bool,
    pub can_wifi_direct_p2p: bool,
}

/// A request to create, enable or join a network.
///
/// Deliberately has no `Debug`: `JoinNetwork` carries a password.
#[derive(uniffi::Enum, Clone)]
pub enum MobileActivationRequest {
    EnableWifi,
    StartHotspot,
    StartWifiDirectGroup,
    JoinNetwork {
        ssid: String,
        passphrase: String,
        /// The band the network really uses, if known.
        band: Option<MobileWifiBand>,
    },
    StartWifiDirectDiscovery,
    ConnectWifiDirectPeer {
        peer_id: String,
    },
    AcceptWifiDirectRequest {
        request_id: String,
    },
}

/// Whether a request is possible at all.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MobileSupportStatus {
    Supported,
    TemporarilyUnavailable,
    Unsupported,
}

/// What a request needs right now. The flags combine.
#[derive(uniffi::Record, Clone, Debug)]
pub struct MobileActivationSupport {
    pub status: MobileSupportStatus,
    /// A runtime permission has to be granted first.
    pub requires_permission: bool,
    /// The user has to complete a system prompt or settings screen.
    pub requires_user_interaction: bool,
    /// Works, with platform limitations described in `detail`.
    pub limited: bool,
    /// Text suitable for showing to the user.
    pub detail: Option<String>,
}

/// Credentials for joining a network, in either direction: given to the
/// host to join one, or returned by the host for a network it started.
///
/// Deliberately has no `Debug`: it carries a password.
#[derive(uniffi::Record, Clone)]
pub struct MobileJoinCredentials {
    pub ssid: String,
    pub passphrase: String,
    /// The band the network really uses, if known. `None`: do not force one.
    pub band: Option<MobileWifiBand>,
}

/// The band a Wi-Fi network is actually using (an observation, not a
/// preference).
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MobileWifiBand {
    Ghz24,
    Ghz5,
    Ghz6,
}

/// Why an activation did not happen.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MobileActivationFailure {
    /// The platform cannot do this.
    Unsupported,
    /// Blocked by a system or hardware condition, or no way to ask the user.
    Unavailable,
    /// The user refused a required runtime permission.
    PermissionDenied,
    /// The user declined or dismissed the system prompt.
    UserDeclined,
    /// The host gave up waiting.
    TimedOut,
    /// Anything else.
    Failed,
}

/// The final result of an activation.
///
/// Deliberately has no `Debug`: `Success` may carry a password.
#[derive(uniffi::Enum, Clone)]
pub enum MobileActivationResult {
    Success {
        /// Opaque token for `deactivate`. Must not be empty.
        handle: String,
        /// `false` when the platform was already in the requested state.
        changed_system: bool,
        /// For requests that host a network.
        credentials: Option<MobileJoinCredentials>,
    },
    Failure {
        reason: MobileActivationFailure,
        /// Text suitable for showing to the user.
        message: String,
    },
}

/// Implemented by the host to supply the core's network provider.
///
/// Called from core threads. None of these may wait for the user except by
/// returning from `activate` and completing later.
#[uniffi::export(with_foreign)]
pub trait NetworkPlatform: Send + Sync {
    /// Called once, before the core starts. Keep `sink` and use it to
    /// report changes. Start platform callbacks here.
    fn attach(&self, sink: Arc<NetworkChangeSink>);

    /// Called after the core has stopped. Release `sink` and every
    /// callback and resource still held.
    fn detach(&self);

    fn get_links(&self) -> MobileLinksResult;

    fn capabilities(&self) -> MobileProviderCapabilities;

    fn activation_support(&self, request: MobileActivationRequest) -> MobileActivationSupport;

    /// Whether the Wi-Fi radio is on. Cheap: the core asks every second.
    fn wifi_radio_state(&self) -> MobileWifiRadio;

    /// Binds the socket with descriptor `fd` to the link. The descriptor
    /// belongs to the core: do not close or keep it.
    fn bind_socket(&self, fd: i32, link_id: String) -> MobileOperationResult;

    /// Starts the request and returns at once. Call `completion.complete`
    /// exactly once, from any thread, when it has finished.
    fn activate(&self, request: MobileActivationRequest, completion: Arc<ActivationCompletion>);

    fn deactivate(&self, handle: String) -> MobileOperationResult;

    /// Whether the activation behind `handle` is still in effect. `None`
    /// means the host cannot tell.
    fn activation_alive(&self, handle: String) -> Option<bool>;

    /// Leaves the Wi-Fi Direct group Clipx formed, if any. Returns at once;
    /// call `completion.complete` when the group is confirmed gone or the
    /// removal failed.
    fn disconnect_wifi_direct(&self, completion: Arc<DisconnectCompletion>);
}

/// Whether the Wi-Fi radio is on.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MobileWifiRadio {
    Unknown,
    On,
    Off,
    Unavailable,
}

/// How turning Wi-Fi on went.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MobileWifiFlow {
    Idle,
    Enabling,
    Waiting,
    Connected,
    NotConnected,
}

#[derive(uniffi::Record, Clone, Debug)]
pub struct MobileGuidanceLink {
    pub name: String,
    pub kind: MobileLinkKind,
}

/// What the core's Controller observed about the network: independent facts
/// the UI turns into whatever it shows. It says nothing about layout.
///
/// Deliberately has no `Debug`: it carries the shared network's password.
#[derive(uniffi::Record, Clone)]
pub struct MobileNetworkGuidance {
    pub wifi_radio: MobileWifiRadio,
    pub no_network: bool,
    pub quiet_network: bool,
    pub wifi_flow: MobileWifiFlow,
    pub join_may_disconnect: bool,
    pub links: Vec<MobileGuidanceLink>,
    pub can_enable_wifi: bool,
    pub can_start_group: bool,
    pub can_start_hotspot: bool,
    pub can_join_network: bool,
    /// Nearby Clipx devices can be found over Wi-Fi Direct.
    pub can_wifi_direct_p2p: bool,
    /// The action in progress, or empty.
    pub busy: String,
    /// Why the last action did not work, or empty.
    pub last_error: String,
    pub group_exists: bool,
    /// Empty unless `group_exists`.
    pub hosted_ssid: String,
    pub hosted_passphrase: String,
    /// Clipx is looking for nearby devices over Wi-Fi Direct.
    pub p2p_active: bool,
}

/// Tells the host that the guidance changed. The host fetches it again.
#[uniffi::export(with_foreign)]
pub trait NetworkGuidanceListener: Send + Sync {
    fn on_guidance_changed(&self);
}
