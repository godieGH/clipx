//! Adapters between UniFFI platform objects and core platform traits.

use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use clipx_core::netio::netlink::mobile::{
    ActivationDone, DisconnectDone, MobileChangeNotifier, MobileNetwork,
};
use clipx_core::netio::netlink::platform::{
    ActivationOutcome, ActivationRequest, ActivationSupport, JoinCredentials, NetworkChange,
    P2pPeerId, P2pRequestId, PlatformLink, PlatformNetworkError, ProviderCapabilities,
    SupportStatus, WifiBand, WifiRadioState,
};
use clipx_core::netio::netlink::{
    LinkAddress, LinkId, LinkKind, LinkMetrics, LinkState, NetworkRole,
};

use super::{
    ClipboardPlatform, ClipxEventListener, MobileActivationFailure, MobileActivationRequest,
    MobileActivationResult, MobileActivationSupport, MobileGuidanceLink, MobileLinkKind,
    MobileLinkState, MobileNetworkChange, MobileNetworkGuidance, MobileNetworkLink,
    MobileNetworkRole, MobileOperationResult, MobileProviderCapabilities, MobileSupportStatus,
    MobileWifiBand, MobileWifiFlow, MobileWifiRadio, NetworkGuidanceListener, NetworkPlatform,
    NotificationPlatform,
};

#[derive(Clone)]
pub struct ClipboardSinkAdapter(pub Arc<dyn ClipboardPlatform>);

impl clipx_core::platform::ClipboardSink for ClipboardSinkAdapter {
    fn write_text(&self, content: String) {
        self.0.write_clipboard(content);
    }
    fn write_rich_text(&self, text: String, html: String) {
        self.0.write_rich_text(text, html);
    }
    fn write_image(&self, width: u32, height: u32, rgba: Vec<u8>) {
        self.0.write_image(width, height, rgba);
    }
    fn save_file(&self, name: &str, mime_type: &str, data: &[u8]) -> Result<String, String> {
        Ok(self
            .0
            .save_file(name.to_string(), mime_type.to_string(), data.to_vec()))
    }
    fn save_file_from_path(
        &self,
        name: &str,
        mime_type: &str,
        source: &std::path::Path,
    ) -> Result<String, String> {
        Ok(self.0.save_file_from_path(
            name.to_string(),
            mime_type.to_string(),
            source.to_string_lossy().into_owned(),
        ))
    }
}

#[derive(Clone)]
pub struct NotificationAdapter(pub Arc<dyn NotificationPlatform>);

impl clipx_core::platform::NotificationPrompter for NotificationAdapter {
    fn show_pair_request(&self, prompt_id: String, peer_name: String) {
        self.0.show_pair_request(prompt_id, peer_name);
    }

    fn show_pair_code(&self, prompt_id: String, peer_name: String, code: String) {
        self.0.show_pair_code(prompt_id, peer_name, code);
    }

    fn show_received_clipboard(
        &self,
        prompt_id: String,
        peer_name: String,
        action: String,
        content: String,
        is_link: bool,
    ) {
        self.0
            .show_received_clipboard(prompt_id, peer_name, action, content, is_link);
    }

    fn notify_info(&self, title: String, message: String) {
        self.0.notify_info(title, message);
    }
}

#[derive(Clone)]
pub struct ClipxEventAdapter(
    pub Arc<dyn ClipxEventListener>,
    pub Arc<dyn NetworkGuidanceListener>,
);

impl clipx_core::platform::CoreEventListener for ClipxEventAdapter {
    fn on_clipboard_change(&self) {
        self.0.on_clipboard_change();
    }

    fn on_device_change(&self) {
        self.0.on_device_change();
    }

    fn on_pairing_change(&self, device_id: String, state: u8, message: String) {
        self.0.on_pairing_change(device_id, state, message);
    }

    fn on_network_guidance_change(&self) {
        self.1.on_guidance_changed();
    }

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
    ) {
        self.0.on_file_transfer(
            entry_id,
            file_id,
            file_name,
            direction,
            done,
            total,
            state,
            message,
            device_id,
            device_name,
            can_pause,
        );
    }
}

// ---------------------------------------------------------------------------
// Network provider adapter
// ---------------------------------------------------------------------------

/// Given to the host so it can report network changes to the core.
#[derive(uniffi::Object)]
pub struct NetworkChangeSink {
    notifier: MobileChangeNotifier,
}

impl NetworkChangeSink {
    fn new(notifier: MobileChangeNotifier) -> Self {
        Self { notifier }
    }
}

#[uniffi::export]
impl NetworkChangeSink {
    /// Reports that the network environment changed. Safe to call from any
    /// thread. The core re-reads the links afterwards.
    pub fn notify(&self, change: MobileNetworkChange) {
        self.notifier.notify(change_from_ffi(change));
    }
}

/// Given to the host with each activation request. The host calls
/// `complete` exactly once when the request has finished. Dropping it
/// without completing makes the activation fail in the core.
#[derive(uniffi::Object)]
pub struct ActivationCompletion {
    done: Mutex<Option<ActivationDone>>,
}

impl ActivationCompletion {
    fn new(done: ActivationDone) -> Self {
        Self {
            done: Mutex::new(Some(done)),
        }
    }
}

#[uniffi::export]
impl ActivationCompletion {
    /// Reports the final result. Only the first call has an effect.
    pub fn complete(&self, result: MobileActivationResult) {
        let done = self.done.lock().unwrap_or_else(|p| p.into_inner()).take();
        if let Some(done) = done {
            done(outcome_from_ffi(result));
        }
    }
}

/// Given to the host with a Wi-Fi Direct disconnect. The host calls
/// `complete` once Android has removed the group, or failed to.
#[derive(uniffi::Object)]
pub struct DisconnectCompletion {
    done: Mutex<Option<DisconnectDone>>,
}

#[uniffi::export]
impl DisconnectCompletion {
    /// Reports the final result. Only the first call has an effect.
    pub fn complete(&self, result: MobileOperationResult) {
        let done = self.done.lock().unwrap_or_else(|p| p.into_inner()).take();
        if let Some(done) = done {
            done(match result.error {
                None => Ok(()),
                Some(error) => Err(PlatformNetworkError::new(error)),
            });
        }
    }
}

/// Adapts the host's [`NetworkPlatform`] to the core's [`MobileNetwork`].
///
/// Conversions only. Timeouts, threading, change signalling and registration
/// are the core's job (`netio::netlink::mobile`).
#[derive(Clone)]
pub struct NetworkPlatformAdapter(pub Arc<dyn NetworkPlatform>);

impl MobileNetwork for NetworkPlatformAdapter {
    fn attach(&self, notifier: MobileChangeNotifier) {
        self.0.attach(Arc::new(NetworkChangeSink::new(notifier)));
    }

    fn detach(&self) {
        self.0.detach();
    }

    fn links(&self) -> Result<Vec<PlatformLink>, PlatformNetworkError> {
        let result = self.0.get_links();
        if let Some(error) = result.error {
            return Err(PlatformNetworkError::new(error));
        }
        Ok(result.links.into_iter().map(link_from_ffi).collect())
    }

    fn capabilities(&self) -> ProviderCapabilities {
        let c: MobileProviderCapabilities = self.0.capabilities();
        ProviderCapabilities {
            reports_metrics: c.reports_metrics,
            can_enable_wifi: c.can_enable_wifi,
            can_host_hotspot: c.can_host_hotspot,
            can_choose_hotspot_band: false,
            can_host_wifi_direct_group: c.can_host_wifi_direct_group,
            can_join_network: c.can_join_network,
            can_wifi_direct_p2p: c.can_wifi_direct_p2p,
        }
    }

    fn activation_support(&self, request: &ActivationRequest) -> ActivationSupport {
        let Some(request) = request_to_ffi(request) else {
            return ActivationSupport::unsupported(
                "this request is not supported on this platform",
            );
        };
        support_from_ffi(self.0.activation_support(request))
    }

    fn wifi_radio_state(&self) -> WifiRadioState {
        match self.0.wifi_radio_state() {
            MobileWifiRadio::Unknown => WifiRadioState::Unknown,
            MobileWifiRadio::On => WifiRadioState::On,
            MobileWifiRadio::Off => WifiRadioState::Off,
            MobileWifiRadio::Unavailable => WifiRadioState::Unavailable,
        }
    }

    fn activation_alive(&self, handle: &str) -> Option<bool> {
        self.0.activation_alive(handle.to_string())
    }

    fn disconnect_wifi_direct(&self, done: DisconnectDone) {
        self.0
            .disconnect_wifi_direct(Arc::new(DisconnectCompletion {
                done: Mutex::new(Some(done)),
            }));
    }

    fn bind_socket_fd(&self, fd: i32, link_id: &LinkId) -> Result<(), PlatformNetworkError> {
        match self.0.bind_socket(fd, link_id.0.clone()).error {
            None => Ok(()),
            Some(error) => Err(PlatformNetworkError::new(error)),
        }
    }

    fn activate(&self, request: ActivationRequest, done: ActivationDone) {
        let Some(ffi_request) = request_to_ffi(&request) else {
            done(Err(PlatformNetworkError::unsupported(request.kind_name())));
            return;
        };
        self.0
            .activate(ffi_request, Arc::new(ActivationCompletion::new(done)));
    }

    fn deactivate(&self, handle: &str) -> Result<(), PlatformNetworkError> {
        match self.0.deactivate(handle.to_string()).error {
            None => Ok(()),
            Some(error) => Err(PlatformNetworkError::new(error)),
        }
    }
}

fn change_from_ffi(change: MobileNetworkChange) -> NetworkChange {
    match change {
        MobileNetworkChange::Appear => NetworkChange::Appear,
        MobileNetworkChange::Disappear => NetworkChange::Disappear,
        MobileNetworkChange::StateChanged => NetworkChange::StateChanged,
        MobileNetworkChange::AddressChanged => NetworkChange::AddressChanged,
        MobileNetworkChange::WifiConnected => NetworkChange::WifiConnected,
        MobileNetworkChange::WifiDisconnected => NetworkChange::WifiDisconnected,
        MobileNetworkChange::NetworkAvailable => NetworkChange::NetworkAvailable,
        MobileNetworkChange::NetworkLost => NetworkChange::NetworkLost,
        MobileNetworkChange::MetricsChanged => NetworkChange::MetricsChanged,
        MobileNetworkChange::Other => NetworkChange::Other,
    }
}

fn link_from_ffi(link: MobileNetworkLink) -> PlatformLink {
    // Addresses the core cannot represent are dropped rather than guessed.
    let addresses: Vec<LinkAddress> = link
        .addresses
        .into_iter()
        .filter_map(|a| {
            let literal = a.address.split('%').next().unwrap_or("");
            let address = literal.parse::<IpAddr>().ok()?;
            let prefix_len = u8::try_from(a.prefix_len).ok()?;
            Some(LinkAddress {
                address,
                prefix_len,
            })
        })
        .collect();

    PlatformLink {
        id: LinkId(link.id),
        name: link.name,
        kind: match link.kind {
            MobileLinkKind::Ethernet => LinkKind::Ethernet,
            MobileLinkKind::Wifi => LinkKind::Wifi,
            MobileLinkKind::WifiDirect => LinkKind::WifiDirect,
            MobileLinkKind::Cellular => LinkKind::Cellular,
            MobileLinkKind::Tunnel => LinkKind::Tunnel,
            MobileLinkKind::Other => LinkKind::Other,
        },
        role: match link.role {
            MobileNetworkRole::Infrastructure => NetworkRole::Infrastructure,
            MobileNetworkRole::Hotspot => NetworkRole::Hotspot,
            MobileNetworkRole::WifiDirectGroupOwner => NetworkRole::WifiDirectGroupOwner,
            MobileNetworkRole::WifiDirectClient => NetworkRole::WifiDirectClient,
            MobileNetworkRole::Unknown => NetworkRole::Unknown,
        },
        state: match link.state {
            MobileLinkState::Unknown => LinkState::Unknown,
            MobileLinkState::Down => LinkState::Down,
            MobileLinkState::Up => LinkState::Up,
        },
        addresses,
        metrics: LinkMetrics {
            link_speed_bps: link
                .metrics
                .link_speed_bps
                .and_then(|v| u64::try_from(v).ok()),
            signal_percent: link.metrics.signal_percent.map(|v| v.clamp(0, 100) as u8),
            metered: link.metrics.metered,
        },
    }
}

/// Returns `None` for a request kind this bridge does not know about.
fn request_to_ffi(request: &ActivationRequest) -> Option<MobileActivationRequest> {
    Some(match request {
        ActivationRequest::EnableWifi => MobileActivationRequest::EnableWifi,
        // The band preference is desktop-only: a phone's local-only hotspot
        // does not take one.
        ActivationRequest::StartHotspot { .. } => MobileActivationRequest::StartHotspot,
        ActivationRequest::StartWifiDirectGroup => MobileActivationRequest::StartWifiDirectGroup,
        ActivationRequest::JoinNetwork(JoinCredentials {
            ssid,
            passphrase,
            band,
        }) => MobileActivationRequest::JoinNetwork {
            ssid: ssid.clone(),
            passphrase: passphrase.clone(),
            band: band.map(band_to_ffi),
        },
        ActivationRequest::StartWifiDirectDiscovery => {
            MobileActivationRequest::StartWifiDirectDiscovery
        }
        ActivationRequest::ConnectWifiDirectPeer(P2pPeerId(peer)) => {
            MobileActivationRequest::ConnectWifiDirectPeer {
                peer_id: peer.clone(),
            }
        }
        ActivationRequest::AcceptWifiDirectRequest(P2pRequestId(id)) => {
            MobileActivationRequest::AcceptWifiDirectRequest {
                request_id: id.clone(),
            }
        }
        // `ActivationRequest` is non-exhaustive: a newer core may add kinds
        // that this bridge cannot express yet.
        _ => return None,
    })
}

fn band_to_ffi(band: WifiBand) -> MobileWifiBand {
    match band {
        WifiBand::Ghz24 => MobileWifiBand::Ghz24,
        WifiBand::Ghz5 => MobileWifiBand::Ghz5,
        WifiBand::Ghz6 => MobileWifiBand::Ghz6,
    }
}

fn band_from_ffi(band: MobileWifiBand) -> WifiBand {
    match band {
        MobileWifiBand::Ghz24 => WifiBand::Ghz24,
        MobileWifiBand::Ghz5 => WifiBand::Ghz5,
        MobileWifiBand::Ghz6 => WifiBand::Ghz6,
    }
}

fn support_from_ffi(support: MobileActivationSupport) -> ActivationSupport {
    ActivationSupport {
        status: match support.status {
            MobileSupportStatus::Supported => SupportStatus::Supported,
            MobileSupportStatus::TemporarilyUnavailable => SupportStatus::TemporarilyUnavailable,
            MobileSupportStatus::Unsupported => SupportStatus::Unsupported,
        },
        requires_permission: support.requires_permission,
        requires_user_interaction: support.requires_user_interaction,
        limited: support.limited,
        detail: support.detail,
    }
}

/// Turns the host's final answer into the core's result. A failure keeps
/// its reason in the message, because the core's error type is a string.
fn outcome_from_ffi(
    result: MobileActivationResult,
) -> Result<ActivationOutcome, PlatformNetworkError> {
    match result {
        MobileActivationResult::Success {
            handle,
            changed_system,
            credentials,
        } => {
            if handle.is_empty() {
                return Err(PlatformNetworkError::new(
                    "the platform reported success without an activation handle",
                ));
            }
            Ok(ActivationOutcome {
                handle,
                credentials: credentials.map(|c| JoinCredentials {
                    ssid: c.ssid,
                    passphrase: c.passphrase,
                    band: c.band.map(band_from_ffi),
                }),
                changed_system,
            })
        }
        MobileActivationResult::Failure { reason, message } => {
            let prefix = match reason {
                MobileActivationFailure::Unsupported => "not supported",
                MobileActivationFailure::Unavailable => "unavailable",
                MobileActivationFailure::PermissionDenied => "permission denied",
                MobileActivationFailure::UserDeclined => "declined by the user",
                MobileActivationFailure::TimedOut => "timed out",
                MobileActivationFailure::Failed => "failed",
            };
            if message.is_empty() {
                Err(PlatformNetworkError::new(prefix))
            } else {
                Err(PlatformNetworkError::new(format!("{prefix}: {message}")))
            }
        }
    }
}

/// Turns the Controller's facts into the record the host reads.
pub fn guidance_to_ffi(g: clipx_core::controller::NetworkGuidance) -> MobileNetworkGuidance {
    use clipx_core::controller::WifiFlow;
    let (hosted_ssid, hosted_passphrase) = match g.hosted {
        Some(hosted) => (hosted.ssid, hosted.passphrase),
        None => (String::new(), String::new()),
    };
    MobileNetworkGuidance {
        wifi_radio: match g.wifi_radio {
            WifiRadioState::Unknown => MobileWifiRadio::Unknown,
            WifiRadioState::On => MobileWifiRadio::On,
            WifiRadioState::Off => MobileWifiRadio::Off,
            WifiRadioState::Unavailable => MobileWifiRadio::Unavailable,
        },
        no_network: g.no_network,
        quiet_network: g.quiet_network,
        wifi_flow: match g.wifi_flow {
            WifiFlow::Idle => MobileWifiFlow::Idle,
            WifiFlow::Enabling => MobileWifiFlow::Enabling,
            WifiFlow::Waiting => MobileWifiFlow::Waiting,
            WifiFlow::Connected => MobileWifiFlow::Connected,
            WifiFlow::NotConnected => MobileWifiFlow::NotConnected,
        },
        join_may_disconnect: g.join_may_disconnect,
        links: g
            .links
            .into_iter()
            .map(|l| MobileGuidanceLink {
                name: l.name,
                kind: match l.kind {
                    LinkKind::Ethernet => MobileLinkKind::Ethernet,
                    LinkKind::Wifi => MobileLinkKind::Wifi,
                    LinkKind::WifiDirect => MobileLinkKind::WifiDirect,
                    LinkKind::Cellular => MobileLinkKind::Cellular,
                    LinkKind::Tunnel => MobileLinkKind::Tunnel,
                    LinkKind::Other => MobileLinkKind::Other,
                },
            })
            .collect(),
        can_enable_wifi: g.offers.can_enable_wifi,
        can_start_group: g.offers.can_start_group,
        can_start_hotspot: g.offers.can_start_hotspot,
        can_join_network: g.offers.can_join_network,
        can_wifi_direct_p2p: g.offers.can_wifi_direct_p2p,
        busy: g.busy.map(|b| b.as_str().to_string()).unwrap_or_default(),
        last_error: g.last_error.unwrap_or_default(),
        group_exists: g.group_exists,
        hosted_ssid,
        hosted_passphrase,
        p2p_active: g.p2p_active,
    }
}
