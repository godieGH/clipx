use std::sync::Arc;

use clipx_core::clipboard::manager::SendOrigin;
use clipx_core::device::manager::{DeviceCommands, SeenMode, TransferAction};
use clipx_core::message::proto::{ConnectionState, DeviceType};
use clipx_core::notification::platform::{PlatformNotificationEngine, PromptResult};
use tokio::task::JoinHandle;

use clipx_core::netio::netlink::mobile::{self as mobile_netlink, MobileLinkProvider};

use crate::platform::{
    ClipboardPlatform, ClipboardSinkAdapter, ClipxEventListener, NetworkGuidanceListener,
    NetworkPlatform, NetworkPlatformAdapter, NotificationAdapter, NotificationPlatform,
    NotifierDecision,
};

fn incoming_clipboard_decision_from_ffi(
    value: u8,
) -> clipx_core::notification::IncomingClipboardDecision {
    match value {
        0 => clipx_core::notification::IncomingClipboardDecision::Copy,
        2 => clipx_core::notification::IncomingClipboardDecision::Open,
        _ => clipx_core::notification::IncomingClipboardDecision::Ignore,
    }
}

/// Device metadata returned to the host app after the core initializes.
#[derive(uniffi::Record, Clone)]
pub struct MobileIdentity {
    pub id: String,
    pub name: String,
    pub fingerprint: String,
    pub device_type: String,
    pub ip_address: String,
    pub ws_port: u32,
}

/// One live transfer: an offer going to, or coming from, one device.
#[derive(uniffi::Record, Clone)]
pub struct MobileTransfer {
    pub device_id: String,
    pub device_name: String,
    pub entry_id: String,
    pub file_id: String,
    pub file_name: String,
    /// "download" or "send".
    pub direction: String,
    pub done: u64,
    pub total: u64,
    pub state: String,
    /// False when the peer is an older build without pause/resume.
    pub can_pause: bool,
}

/// Peer device information for the paired list presented by the UI.
#[derive(uniffi::Record, Clone)]
pub struct MobilePairedDevice {
    pub id: String,
    pub name: String,
    pub device_type: String,
    pub connection: String,
    pub ip_address: String,
    pub ws_port: u32,
    pub auto_connect: bool,
    /// Auto-send clipboard changes to this device.
    pub auto_send: bool,
    /// Kinds auto-send may send: bitmask 1 text, 2 image, 4 file, 8 link.
    pub send_kinds: u32,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct MobileSettings {
    pub settings_json: String,
    pub restart_required: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct MobileActionResult {
    pub ok: bool,
    pub message: String,
    pub restart_required: bool,
    pub data_json: String,
}

fn mobile_settings(reply: clipx_core::device::manager::SettingsReply) -> MobileSettings {
    MobileSettings {
        settings_json: serde_json::to_string(&reply.settings).unwrap_or_default(),
        restart_required: reply.restart_required,
    }
}

/// Auto-send settings now in effect for a paired device.
#[derive(uniffi::Record, Clone)]
pub struct MobileSendPrefs {
    pub auto_send: bool,
    pub send_kinds: u32,
}

/// Remote peer discovered on the local network but not yet paired.
#[derive(uniffi::Record, Clone)]
pub struct MobileAvailableDevice {
    pub id: String,
    pub name: String,
    pub device_type: String,
}

/// Single clipboard item surfaced through the bridge to the mobile app.
#[derive(uniffi::Record, Clone)]
pub struct MobileClipItem {
    pub id: String,
    pub content: String,
    pub source_device: String,
    pub received_at_ms: u64,
    pub kind: String,
    pub html: String,
    pub file_id: String,
    pub file_name: String,
    pub mime_type: String,
    pub file_size: u64,
    pub file_expires_at_ms: u64,
    pub file_downloaded: bool,
    pub local_file_path: String,
}

fn device_type_name(value: DeviceType) -> String {
    match value {
        DeviceType::Windows => "windows",
        DeviceType::Android => "android",
        DeviceType::Linux => "linux",
        DeviceType::Macos => "macos",
        DeviceType::Ios => "ios",
        DeviceType::Unspecified => "unknown",
    }
    .to_string()
}

#[derive(uniffi::Error, Debug, thiserror::Error)]
#[uniffi(flat_error)]
pub enum BridgeError {
    #[error("{reason}")]
    Message { reason: String },
}

impl From<String> for BridgeError {
    fn from(reason: String) -> Self {
        tracing::warn!(%reason, "bridge call failed");
        Self::Message { reason }
    }
}

impl From<&str> for BridgeError {
    fn from(reason: &str) -> Self {
        tracing::warn!(%reason, "bridge call failed");
        Self::Message {
            reason: reason.to_string(),
        }
    }
}

fn connection_name(value: ConnectionState) -> String {
    match value {
        ConnectionState::Disconnected => "disconnected",
        ConnectionState::Connecting => "connecting",
        ConnectionState::Connected => "connected",
        ConnectionState::Unavailable => "unavailable",
    }
    .to_string()
}

/// The FFI bridge wrapper for the running core.
///
/// It owns the background task handles and exposes platform-neutral commands and
/// events to Android and iOS host applications.
#[derive(uniffi::Object)]
pub struct BridgeService {
    inner: tokio::sync::Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    tasks: Vec<JoinHandle<()>>,
    shutdown_tx: Option<tokio::sync::watch::Sender<bool>>,
    clipboard_cmd_tx: Option<
        tokio::sync::mpsc::UnboundedSender<clipx_core::clipboard::manager::ClipboardCommand>,
    >,
    device_tx: Option<tokio::sync::mpsc::UnboundedSender<DeviceCommands>>,
    /// The network provider registered for this run, so `stop` can detach
    /// the host and unregister exactly this one.
    network_provider: Option<Arc<MobileLinkProvider>>,
    network_link_manager: Option<clipx_core::netio::netlink::NetworkLinkManager>,
    /// The Controller of the current run, for network guidance.
    controller: Option<clipx_core::controller::ControllerHandle>,
}

#[uniffi::export(async_runtime = "tokio")]
impl BridgeService {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: tokio::sync::Mutex::new(Inner::default()),
        })
    }

    /// Returns the core's maximum allowed inline RGBA image size.
    pub fn inline_image_cap_bytes(&self) -> u32 {
        clipx_core::device::config::INLINE_IMAGE_CAP_BYTES as u32
    }

    pub async fn start(
        &self,
        data_dir: String,
        device_name: String,
        clipboard: Arc<dyn ClipboardPlatform>,
        notifier: Arc<dyn NotificationPlatform>,
        network: Arc<dyn NetworkPlatform>,
        guidance: Arc<dyn NetworkGuidanceListener>,
        event: Arc<dyn ClipxEventListener>,
    ) {
        let mut inner = self.inner.lock().await;
        if inner.shutdown_tx.is_some() {
            tracing::debug!("core already running; start ignored");
            return;
        }

        tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting core");
        clipx_core::device::config::set_config_root(std::path::PathBuf::from(data_dir));
        clipx_core::device::config::set_device_name_override(device_name);

        let clipboard_adapter = ClipboardSinkAdapter(clipboard);
        let notifier_adapter = NotificationAdapter(notifier);
        let notification_engine = PlatformNotificationEngine::new(Arc::new(notifier_adapter));
        let core_event_listener: Arc<dyn clipx_core::platform::CoreEventListener> =
            Arc::new(crate::platform::ClipxEventAdapter(event, guidance));

        // The host's network provider must be registered before the core
        // starts: the core asks `default_provider` for it while starting.
        // Creating the provider attaches the host, which starts its platform
        // callbacks.
        let network_provider = Arc::new(MobileLinkProvider::new(Arc::new(NetworkPlatformAdapter(
            network,
        ))));
        mobile_netlink::register_provider(network_provider.clone());

        let (
            tasks,
            shutdown_tx,
            clipboard_cmd_tx,
            device_tx,
            _core_events_tx,
            network_link_manager,
            controller,
        ) = clipx_core::service::spawn_core_tasks(
            clipboard_adapter,
            notification_engine,
            Some(core_event_listener),
        )
        .expect("failed to start the core");

        inner.tasks = tasks;
        inner.shutdown_tx = Some(shutdown_tx);
        inner.clipboard_cmd_tx = Some(clipboard_cmd_tx);
        inner.device_tx = Some(device_tx);
        inner.network_provider = Some(network_provider);
        inner.network_link_manager = Some(network_link_manager);
        inner.controller = Some(controller);
        tracing::info!("core started");
    }

    pub fn resolve_prompt(&self, prompt_id: String, result: NotifierDecision) {
        tracing::debug!(operation = "resolve_prompt", "bridge call");
        let result = match result {
            NotifierDecision::PairDecision(value) => {
                let decision = match value {
                    0 => clipx_core::notification::PairDecision::Allow,
                    1 => clipx_core::notification::PairDecision::Deny,
                    _ => clipx_core::notification::PairDecision::NoResponse,
                };
                PromptResult::Pair(decision)
            }
            NotifierDecision::IncomingClipboardDecision(value) => {
                PromptResult::Clipboard(incoming_clipboard_decision_from_ffi(value))
            }
        };

        clipx_core::notification::platform::resolve_prompt(prompt_id, result);
    }

    pub async fn report_clipboard_changed(&self, content: String) {
        tracing::debug!(operation = "report_clipboard_changed", "bridge call");
        let tx = self.inner.lock().await.clipboard_cmd_tx.clone();
        if let Some(tx) = tx {
            let _ = tx.send(
                clipx_core::clipboard::manager::ClipboardCommand::LocalChangeDetected {
                    payload: clipx_core::clipboard::manager::ClipboardPayload::Text(content),
                },
            );
        }
    }

    /// Errors unless something is connected and, when `targets` names devices,
    /// every one of them is connected. Empty `targets` means "all connected".
    async fn require_connected_device(&self, targets: &[String]) -> Result<(), BridgeError> {
        let tx = self.device_sender().await?;
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        tx.send(DeviceCommands::Connected { reply_to: reply_tx })
            .map_err(|_| BridgeError::from("core device manager is stopped"))?;
        let devices = reply_rx
            .await
            .map_err(|_| BridgeError::from("core device manager is stopped"))?;
        if devices.is_empty() {
            return Err(BridgeError::from("No connected devices"));
        }
        let missing = targets
            .iter()
            .filter(|t| !devices.iter().any(|d| &d.id == *t))
            .count();
        match missing {
            0 => Ok(()),
            1 if targets.len() == 1 => Err(BridgeError::from("That device is not connected")),
            n => Err(BridgeError::Message {
                reason: format!("{n} of the selected devices are not connected"),
            }),
        }
    }

    /// Auto-sync variants of the `send_*` calls. They go through the core's
    /// local-change path, which drops payloads the core itself just wrote to
    /// the system clipboard (e.g. a clip received from a peer), so background
    /// syncing never echoes them back. Use `send_*` for explicit user sends.
    pub async fn auto_sync_text(&self, content: String) -> Result<(), BridgeError> {
        tracing::debug!(operation = "auto_sync_text", "bridge call");
        self.submit_local_change(clipx_core::clipboard::manager::ClipboardPayload::Text(
            content,
        ))
        .await
    }

    pub async fn auto_sync_rich_text(&self, text: String, html: String) -> Result<(), BridgeError> {
        tracing::debug!(operation = "auto_sync_rich_text", "bridge call");
        self.submit_local_change(clipx_core::clipboard::manager::ClipboardPayload::RichText {
            text,
            html,
        })
        .await
    }

    pub async fn auto_sync_image(
        &self,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    ) -> Result<(), BridgeError> {
        tracing::debug!(operation = "auto_sync_image", "bridge call");
        self.submit_local_change(clipx_core::clipboard::manager::ClipboardPayload::Image {
            width,
            height,
            rgba,
        })
        .await
    }

    /// Explicit user-initiated clipboard send from the mobile UI.
    /// This bypasses local-change deduplication because pressing Send is
    /// deliberate, including when the text is identical to a previous send.
    pub async fn send_clipboard(
        &self,
        content: String,
        targets: Vec<String>,
    ) -> Result<(), BridgeError> {
        tracing::debug!(operation = "send_clipboard", "bridge call");
        self.require_connected_device(&targets).await?;
        let tx = self
            .inner
            .lock()
            .await
            .clipboard_cmd_tx
            .clone()
            .ok_or_else(|| "core clipboard manager is stopped".to_string())?;
        tx.send(
            clipx_core::clipboard::manager::ClipboardCommand::SendLocal {
                payload: clipx_core::clipboard::manager::ClipboardPayload::Text(content),
                targets,
            },
        )
        .map_err(|_| "core clipboard manager is stopped".to_string())
        .map_err(BridgeError::from)
    }

    pub async fn send_rich_text(
        &self,
        text: String,
        html: String,
        targets: Vec<String>,
    ) -> Result<(), BridgeError> {
        tracing::debug!(operation = "send_rich_text", "bridge call");
        self.require_connected_device(&targets).await?;
        let tx = self
            .inner
            .lock()
            .await
            .clipboard_cmd_tx
            .clone()
            .ok_or_else(|| "core clipboard manager is stopped".to_string())?;
        tx.send(
            clipx_core::clipboard::manager::ClipboardCommand::SendLocal {
                payload: clipx_core::clipboard::manager::ClipboardPayload::RichText { text, html },
                targets,
            },
        )
        .map_err(|_| BridgeError::from("core clipboard manager is stopped"))
    }

    pub async fn send_link(
        &self,
        content: String,
        targets: Vec<String>,
    ) -> Result<(), BridgeError> {
        tracing::debug!(operation = "send_link", "bridge call");
        let link =
            clipx_core::clipboard::link::normalize_link(&content).map_err(BridgeError::from)?;
        self.require_connected_device(&targets).await?;
        let tx = self
            .inner
            .lock()
            .await
            .clipboard_cmd_tx
            .clone()
            .ok_or_else(|| "core clipboard manager is stopped".to_string())?;
        tx.send(
            clipx_core::clipboard::manager::ClipboardCommand::SendLocal {
                payload: clipx_core::clipboard::manager::ClipboardPayload::Link(link),
                targets,
            },
        )
        .map_err(|_| "core clipboard manager is stopped".to_string())
        .map_err(BridgeError::from)
    }

    pub fn normalize_link(&self, input: String) -> Result<String, BridgeError> {
        clipx_core::clipboard::link::normalize_link(&input).map_err(BridgeError::from)
    }

    pub async fn send_image(
        &self,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        targets: Vec<String>,
    ) -> Result<(), BridgeError> {
        tracing::debug!(operation = "send_image", "bridge call");
        self.require_connected_device(&targets).await?;
        let tx = self
            .inner
            .lock()
            .await
            .clipboard_cmd_tx
            .clone()
            .ok_or_else(|| "core clipboard manager is stopped".to_string())?;
        tx.send(
            clipx_core::clipboard::manager::ClipboardCommand::SendLocal {
                payload: clipx_core::clipboard::manager::ClipboardPayload::Image {
                    width,
                    height,
                    rgba,
                },
                targets,
            },
        )
        .map_err(|_| BridgeError::from("core clipboard manager is stopped"))
    }

    pub async fn send_file(
        &self,
        name: String,
        mime_type: String,
        data: Vec<u8>,
        targets: Vec<String>,
    ) -> Result<(), BridgeError> {
        tracing::debug!(operation = "send_file", "bridge call");
        self.require_connected_device(&targets).await?;
        let tx = self
            .inner
            .lock()
            .await
            .clipboard_cmd_tx
            .clone()
            .ok_or_else(|| "core clipboard manager is stopped".to_string())?;
        tx.send(
            clipx_core::clipboard::manager::ClipboardCommand::SendLocal {
                payload: clipx_core::clipboard::manager::ClipboardPayload::FileBytes {
                    name,
                    mime_type,
                    data,
                },
                targets,
            },
        )
        .map_err(|_| BridgeError::from("core clipboard manager is stopped"))
    }

    /// Send a file by staging/copying its path in the core instead of loading the file into a byte array.
    /// The file at `path` is left untouched.
    pub async fn send_file_path(
        &self,
        name: String,
        mime_type: String,
        path: String,
        targets: Vec<String>,
    ) -> Result<(), BridgeError> {
        tracing::debug!(operation = "send_file_path", "bridge call");
        self.send_file_path_inner(name, mime_type, path, false, SendOrigin::Manual { targets })
            .await
    }

    /// Like `send_file_path`, but `path` is a private temporary file that the
    /// caller no longer needs, so the core may move it into staging instead of
    /// copying it again. The file may be gone afterwards; callers can still
    /// delete it unconditionally. Never pass a file the user owns.
    pub async fn send_temp_file_path(
        &self,
        name: String,
        mime_type: String,
        path: String,
        targets: Vec<String>,
    ) -> Result<(), BridgeError> {
        tracing::debug!(operation = "send_temp_file_path", "bridge call");
        self.send_file_path_inner(name, mime_type, path, true, SendOrigin::Manual { targets })
            .await
    }

    /// Background-sync variant of `send_temp_file_path`. Per-device auto-send
    /// settings (on/off and allowed types) apply to it; they do not apply to
    /// the explicit `send_*` calls.
    pub async fn auto_sync_temp_file_path(
        &self,
        name: String,
        mime_type: String,
        path: String,
    ) -> Result<(), BridgeError> {
        tracing::debug!(operation = "auto_sync_temp_file_path", "bridge call");
        self.send_file_path_inner(name, mime_type, path, true, SendOrigin::Auto)
            .await
    }

    pub async fn download_clipboard_file(&self, id: String) -> Result<String, BridgeError> {
        tracing::debug!(operation = "download_clipboard_file", "bridge call");
        let tx = self
            .inner
            .lock()
            .await
            .clipboard_cmd_tx
            .clone()
            .ok_or_else(|| "core clipboard manager is stopped".to_string())?;
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        tx.send(
            clipx_core::clipboard::manager::ClipboardCommand::DownloadHistoryFile {
                entry_id: id,
                reply_to: reply_tx,
            },
        )
        .map_err(|_| BridgeError::from("core clipboard manager is stopped"))?;
        reply_rx
            .await
            .map_err(|_| BridgeError::from("core clipboard manager is stopped"))
    }

    pub async fn copy_clipboard_entry(&self, id: String) -> Result<(), BridgeError> {
        tracing::debug!(operation = "copy_clipboard_entry", "bridge call");
        let tx = self
            .inner
            .lock()
            .await
            .clipboard_cmd_tx
            .clone()
            .ok_or_else(|| "core clipboard manager is stopped".to_string())?;

        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();

        tx.send(
            clipx_core::clipboard::manager::ClipboardCommand::CopyHistoryEntry {
                id,
                reply_to: reply_tx,
            },
        )
        .map_err(|_| BridgeError::from("core clipboard manager is stopped"))?;

        reply_rx
            .await
            .map_err(|_| BridgeError::from("core clipboard manager is stopped"))?
            .map_err(BridgeError::from)
    }

    pub async fn save_clipboard_image(&self, id: String) -> Result<String, BridgeError> {
        tracing::debug!(operation = "save_clipboard_image", "bridge call");
        let tx = self
            .inner
            .lock()
            .await
            .clipboard_cmd_tx
            .clone()
            .ok_or_else(|| "core clipboard manager is stopped".to_string())?;

        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();

        tx.send(
            clipx_core::clipboard::manager::ClipboardCommand::SaveHistoryImage {
                id,
                reply_to: reply_tx,
            },
        )
        .map_err(|_| BridgeError::from("core clipboard manager is stopped"))?;

        reply_rx
            .await
            .map_err(|_| BridgeError::from("core clipboard manager is stopped"))?
            .map_err(BridgeError::from)
    }

    /// Pause a running transfer. A paused download keeps its partial data and
    /// history entry; continue it with `resume_transfer` (an upload the sender
    /// paused) or `download_clipboard_file` (a download). `device_id` picks one
    /// transfer when the same offer is going to several devices. A peer that
    /// is an older build cannot pause: the returned message says so.
    pub async fn pause_transfer(
        &self,
        file_id: String,
        device_id: Option<String>,
    ) -> Result<String, BridgeError> {
        tracing::debug!(operation = "pause_transfer", "bridge call");
        self.control_transfer_inner(file_id, device_id, TransferAction::Pause)
            .await
    }

    /// Resume an upload this device paused: the receiver is asked to continue.
    pub async fn resume_transfer(
        &self,
        file_id: String,
        device_id: Option<String>,
    ) -> Result<String, BridgeError> {
        tracing::debug!(operation = "resume_transfer", "bridge call");
        self.control_transfer_inner(file_id, device_id, TransferAction::Resume)
            .await
    }

    /// Cancel a running or paused transfer (download or upload) without
    /// removing its history entry. A cancelled download discards its partial
    /// data and can be downloaded again while its offer is valid. Works with
    /// every peer, old builds included.
    pub async fn cancel_transfer(
        &self,
        file_id: String,
        device_id: Option<String>,
    ) -> Result<String, BridgeError> {
        tracing::debug!(operation = "cancel_transfer", "bridge call");
        self.control_transfer_inner(file_id, device_id, TransferAction::Cancel)
            .await
    }

    /// Every live transfer right now, for a screen that opens after they
    /// started (later changes arrive as `on_file_transfer` events).
    pub async fn list_transfers(&self) -> Result<Vec<MobileTransfer>, BridgeError> {
        let tx = self.device_sender().await?;
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        tx.send(DeviceCommands::ListTransfers { reply_to: reply_tx })
            .map_err(|_| "core device manager is stopped".to_string())?;
        let rows = reply_rx
            .await
            .map_err(|_| "core device manager is stopped".to_string())?;
        Ok(rows
            .into_iter()
            .map(|t| MobileTransfer {
                device_id: t.device_id,
                device_name: t.device_name,
                entry_id: t.entry_id,
                file_id: t.file_id,
                file_name: t.file_name,
                direction: t.direction,
                done: t.done,
                total: t.total,
                state: t.state,
                can_pause: t.can_pause,
            })
            .collect())
    }

    pub async fn get_identity(&self) -> Result<MobileIdentity, BridgeError> {
        let tx = self.device_sender().await?;
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        tx.send(DeviceCommands::GetIdentity { reply_to: reply_tx })
            .map_err(|_| "core device manager is stopped".to_string())?;
        let identity = reply_rx
            .await
            .map_err(|_| "core device manager is stopped".to_string())?;
        Ok(MobileIdentity {
            fingerprint: identity.device_id.clone(),
            id: identity.device_id,
            name: identity.device_name,
            device_type: device_type_name(identity.device_type),
            ip_address: identity.ip_addr,
            ws_port: identity.ws_port,
        })
    }

    pub async fn get_paired_devices(&self) -> Result<Vec<MobilePairedDevice>, BridgeError> {
        let tx = self.device_sender().await?;
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        tx.send(DeviceCommands::GetPaired { reply_to: reply_tx })
            .map_err(|_| "core device manager is stopped".to_string())?;
        let devices = reply_rx
            .await
            .map_err(|_| "core device manager is stopped".to_string())?;
        devices
            .into_iter()
            .map(|device| {
                let connection = ConnectionState::try_from(device.connection)
                    .map_err(|_| format!("invalid connection state {}", device.connection))?;
                let device_type = DeviceType::try_from(device.device_type)
                    .map_err(|_| format!("invalid device type {}", device.device_type))?;
                Ok(MobilePairedDevice {
                    id: device.id,
                    name: device.name,
                    device_type: device_type_name(device_type),
                    connection: connection_name(connection),
                    ip_address: device.address,
                    ws_port: device.ws_port,
                    auto_connect: device.auto_connect,
                    auto_send: device.auto_send,
                    send_kinds: device.send_kinds,
                })
            })
            .collect::<Result<Vec<_>, String>>()
            .map_err(BridgeError::from)
    }

    pub async fn get_available_devices(&self) -> Result<Vec<MobileAvailableDevice>, BridgeError> {
        let tx = self.device_sender().await?;
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        tx.send(DeviceCommands::GetSeen {
            mode: SeenMode::Untrusted,
            reply_to: reply_tx,
        })
        .map_err(|_| "core device manager is stopped".to_string())?;
        let devices = reply_rx
            .await
            .map_err(|_| "core device manager is stopped".to_string())?;
        Ok(devices
            .into_iter()
            .map(|device| MobileAvailableDevice {
                id: device.id,
                name: device.name,
                device_type: device_type_name(device.device_type),
            })
            .collect())
    }

    pub async fn pair_device(&self, device_id: String) -> Result<String, BridgeError> {
        tracing::debug!(operation = "pair_device", "bridge call");
        let tx = self.device_sender().await?;
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        tx.send(DeviceCommands::Pair {
            device_id,
            reply_to: reply_tx,
        })
        .map_err(|_| "core device manager is stopped".to_string())?;
        reply_rx
            .await
            .map_err(|_| "core device manager is stopped".to_string())
            .map_err(BridgeError::from)
    }

    pub async fn connect_device(&self, device_id: String) -> Result<String, BridgeError> {
        tracing::debug!(operation = "connect_device", "bridge call");
        let tx = self.device_sender().await?;
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        tx.send(DeviceCommands::Connect {
            device_id,
            reply_to: reply_tx,
        })
        .map_err(|_| "core device manager is stopped".to_string())?;
        reply_rx
            .await
            .map_err(|_| "core device manager is stopped".to_string())
            .map_err(BridgeError::from)
    }

    pub async fn disconnect_device(&self, device_id: String) -> Result<String, BridgeError> {
        tracing::debug!(operation = "disconnect_device", "bridge call");
        let tx = self.device_sender().await?;
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        tx.send(DeviceCommands::Disconnect {
            device_id,
            reply_to: reply_tx,
        })
        .map_err(|_| "core device manager is stopped".to_string())?;
        reply_rx
            .await
            .map_err(|_| "core device manager is stopped".to_string())
            .map_err(BridgeError::from)
    }

    pub async fn set_auto_connect(
        &self,
        device_id: String,
        auto_connect: bool,
    ) -> Result<bool, BridgeError> {
        tracing::debug!(operation = "set_auto_connect", "bridge call");
        let tx = self.device_sender().await?;
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        tx.send(DeviceCommands::SetAutoConnect {
            device_id,
            auto_connect,
            reply_to: reply_tx,
        })
        .map_err(|_| "core device manager is stopped".to_string())?;
        reply_rx
            .await
            .map_err(|_| "core device manager is stopped".to_string())
            .map_err(BridgeError::from)
    }

    /// Updates auto-send settings; `None` leaves that setting unchanged.
    /// Returns the values now in effect.
    pub async fn set_send_prefs(
        &self,
        device_id: String,
        auto_send: Option<bool>,
        send_kinds: Option<u32>,
    ) -> Result<MobileSendPrefs, BridgeError> {
        tracing::debug!(operation = "set_send_prefs", "bridge call");
        let tx = self.device_sender().await?;
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        tx.send(DeviceCommands::SetSendPrefs {
            device_id,
            auto_send,
            send_kinds,
            reply_to: reply_tx,
        })
        .map_err(|_| "core device manager is stopped".to_string())?;
        let result = reply_rx
            .await
            .map_err(|_| "core device manager is stopped".to_string())?;
        match result {
            Some((auto_send, send_kinds)) => Ok(MobileSendPrefs {
                auto_send,
                send_kinds,
            }),
            None => Err(BridgeError::from("device is not paired")),
        }
    }

    pub async fn forget_device(&self, device_id: String) -> Result<String, BridgeError> {
        tracing::debug!(operation = "forget_device", "bridge call");
        let tx = self.device_sender().await?;
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        tx.send(DeviceCommands::ForgetDevice {
            device_id,
            reply_to: reply_tx,
        })
        .map_err(|_| "core device manager is stopped".to_string())?;
        reply_rx
            .await
            .map_err(|_| "core device manager is stopped".to_string())
            .map_err(BridgeError::from)
    }

    /// The core settings as JSON.
    pub async fn get_settings(&self) -> Result<MobileSettings, BridgeError> {
        let tx = self.device_sender().await?;
        let (reply_to, reply) = tokio::sync::oneshot::channel();
        tx.send(DeviceCommands::GetSettings { reply_to })
            .map_err(|_| "core device manager is stopped".to_string())?;
        let reply = reply
            .await
            .map_err(|_| "core device manager is stopped".to_string())?;
        Ok(mobile_settings(reply))
    }

    /// Changes the settings named in the `patch_json` object.
    pub async fn update_settings(&self, patch_json: String) -> Result<MobileSettings, BridgeError> {
        tracing::debug!(operation = "update_settings", "bridge call");
        let tx = self.device_sender().await?;
        let (reply_to, reply) = tokio::sync::oneshot::channel();
        tx.send(DeviceCommands::UpdateSettings {
            patch_json,
            reply_to,
        })
        .map_err(|_| "core device manager is stopped".to_string())?;
        let reply = reply
            .await
            .map_err(|_| "core device manager is stopped".to_string())??;
        Ok(mobile_settings(reply))
    }

    /// Runs a settings action. If `restart_required`, stop and start the service.
    pub async fn run_action(&self, action: String) -> Result<MobileActionResult, BridgeError> {
        tracing::debug!(operation = "run_action", "bridge call");
        let tx = self.device_sender().await?;
        let (reply_to, reply) = tokio::sync::oneshot::channel();
        tx.send(DeviceCommands::RunAction { action, reply_to })
            .map_err(|_| "core device manager is stopped".to_string())?;
        let reply = reply
            .await
            .map_err(|_| "core device manager is stopped".to_string())?;
        Ok(MobileActionResult {
            ok: reply.ok,
            message: reply.message,
            restart_required: reply.restart_required,
            data_json: reply.data_json,
        })
    }

    pub async fn get_clipboard_history(
        &self,
        limit: u32,
    ) -> Result<Vec<MobileClipItem>, BridgeError> {
        let tx = self
            .inner
            .lock()
            .await
            .clipboard_cmd_tx
            .clone()
            .ok_or_else(|| "core clipboard manager is stopped".to_string())?;
        let limit = if limit == 0 {
            None
        } else {
            Some(limit as usize)
        };
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        tx.send(
            clipx_core::clipboard::manager::ClipboardCommand::GetHistory {
                limit,
                reply_to: reply_tx,
            },
        )
        .map_err(|_| "core clipboard manager is stopped".to_string())?;
        let items = reply_rx
            .await
            .map_err(|_| "core clipboard manager is stopped".to_string())
            .map_err(BridgeError::from)?;
        Ok(items
            .into_iter()
            .map(|item| MobileClipItem {
                id: item.id,
                content: item.content,
                source_device: item.source_device,
                received_at_ms: item.received_at_ms,
                kind: match item.kind {
                    clipx_core::clipboard::clipstore::ClipKind::Text => "text",
                    clipx_core::clipboard::clipstore::ClipKind::RichText => "rich_text",
                    clipx_core::clipboard::clipstore::ClipKind::Image => "image",
                    clipx_core::clipboard::clipstore::ClipKind::File => "file",
                    clipx_core::clipboard::clipstore::ClipKind::Link => "link",
                }
                .into(),
                html: item.html.unwrap_or_default(),
                file_id: item.file_id.unwrap_or_default(),
                file_name: item.file_name.unwrap_or_default(),
                mime_type: item.mime_type.unwrap_or_default(),
                file_size: item.file_size,
                file_expires_at_ms: item.file_expires_at_ms,
                file_downloaded: item.file_downloaded,
                local_file_path: item.local_file_path.unwrap_or_default(),
            })
            .collect())
    }

    pub async fn remove_clipboard_entry(&self, id: String) -> Result<bool, BridgeError> {
        tracing::debug!(operation = "remove_clipboard_entry", "bridge call");
        let tx = self
            .inner
            .lock()
            .await
            .clipboard_cmd_tx
            .clone()
            .ok_or_else(|| "core clipboard manager is stopped".to_string())?;
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        tx.send(
            clipx_core::clipboard::manager::ClipboardCommand::RemoveEntry {
                id,
                reply_to: reply_tx,
            },
        )
        .map_err(|_| "core clipboard manager is stopped".to_string())?;
        reply_rx
            .await
            .map_err(|_| "core clipboard manager is stopped".to_string())
            .map_err(BridgeError::from)
    }

    pub async fn clear_clipboard_history(&self) -> Result<(), BridgeError> {
        tracing::debug!(operation = "clear_clipboard_history", "bridge call");
        let tx = self
            .inner
            .lock()
            .await
            .clipboard_cmd_tx
            .clone()
            .ok_or_else(|| "core clipboard manager is stopped".to_string())?;
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        tx.send(
            clipx_core::clipboard::manager::ClipboardCommand::ClearHistory { reply_to: reply_tx },
        )
        .map_err(|_| "core clipboard manager is stopped".to_string())?;
        reply_rx
            .await
            .map_err(|_| "core clipboard manager is stopped".to_string())
            .map_err(BridgeError::from)
    }

    /// The network guidance the core has now, or `None` while it is not
    /// running. Facts, not layout: see `clipx_core::controller`.
    pub async fn network_guidance(&self) -> Option<crate::platform::MobileNetworkGuidance> {
        let controller = self.inner.lock().await.controller.clone()?;
        Some(crate::platform::guidance_to_ffi(controller.guidance()))
    }

    /// Asks the core to do something about the network for the user.
    /// `action` is `enable_wifi`, `start_group`, `start_hotspot`,
    /// `stop_group`, `join`, `start_p2p`,
    /// `stop_p2p` or `disconnect_p2p`. Returns once the core accepted or refused it;
    /// the outcome arrives as guidance.
    pub async fn network_action(
        &self,
        action: String,
        ssid: Option<String>,
        passphrase: Option<String>,
    ) -> Result<(), BridgeError> {
        tracing::debug!(operation = "network_action", "bridge call");
        use clipx_core::controller::NetworkAction;
        let controller = self
            .inner
            .lock()
            .await
            .controller
            .clone()
            .ok_or("Clipx core is not ready")?;
        let action = match action.as_str() {
            "enable_wifi" => NetworkAction::EnableWifi,
            "start_group" => NetworkAction::StartGroup,
            "start_hotspot" => NetworkAction::StartHotspot { prefer_5ghz: false },
            "stop_group" => NetworkAction::StopGroup,
            "start_p2p" => NetworkAction::StartP2p,
            "stop_p2p" => NetworkAction::StopP2p,
            "disconnect_p2p" => NetworkAction::DisconnectP2p,
            "join" => NetworkAction::Join {
                ssid: ssid.unwrap_or_default(),
                passphrase: passphrase.unwrap_or_default(),
            },
            other => return Err(format!("Unknown network action: {other}").into()),
        };
        controller
            .request_action(action)
            .await
            .map_err(BridgeError::from)
    }

    /// Tells the core whether the user can see the app.
    pub async fn set_ui_visible(&self, visible: bool) {
        let controller = self.inner.lock().await.controller.clone();
        if let Some(controller) = controller {
            controller.set_ui_visible(visible);
        }
    }

    pub async fn stop(&self) {
        let (shutdown_tx, tasks, network_provider) = {
            let mut inner = self.inner.lock().await;
            let shutdown_tx = inner.shutdown_tx.take();
            inner.clipboard_cmd_tx = None;
            inner.device_tx = None;
            inner.network_link_manager = None;
            inner.controller = None;
            (
                shutdown_tx,
                std::mem::take(&mut inner.tasks),
                inner.network_provider.take(),
            )
        };

        tracing::info!(running = shutdown_tx.is_some(), "stopping core");
        if let Some(tx) = shutdown_tx {
            let _ = tx.send(true);
        }
        for task in tasks {
            if let Err(error) = task.await {
                tracing::error!(%error, "core task ended abnormally");
            }
        }
        tracing::info!("core stopped");

        // Only after the tasks have finished: stopping the network manager
        // undoes its activations through the host, which therefore has to
        // stay attached until then.
        if let Some(provider) = network_provider {
            mobile_netlink::unregister_provider(&provider);
            provider.detach();
        }
    }
}

impl BridgeService {
    async fn submit_local_change(
        &self,
        payload: clipx_core::clipboard::manager::ClipboardPayload,
    ) -> Result<(), BridgeError> {
        self.require_connected_device(&[]).await?;
        let tx = self
            .inner
            .lock()
            .await
            .clipboard_cmd_tx
            .clone()
            .ok_or_else(|| "core clipboard manager is stopped".to_string())?;
        tx.send(clipx_core::clipboard::manager::ClipboardCommand::LocalChangeDetected { payload })
            .map_err(|_| BridgeError::from("core clipboard manager is stopped"))
    }

    async fn control_transfer_inner(
        &self,
        file_id: String,
        device_id: Option<String>,
        action: TransferAction,
    ) -> Result<String, BridgeError> {
        let tx = self.device_sender().await?;
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        tx.send(DeviceCommands::ControlTransfer {
            device_id,
            file_id,
            action,
            reply_to: reply_tx,
        })
        .map_err(|_| "core device manager is stopped".to_string())?;
        reply_rx
            .await
            .map_err(|_| "core device manager is stopped".to_string())?
            .map_err(BridgeError::from)
    }

    async fn send_file_path_inner(
        &self,
        name: String,
        mime_type: String,
        path: String,
        take_ownership: bool,
        origin: SendOrigin,
    ) -> Result<(), BridgeError> {
        let targets = match &origin {
            SendOrigin::Manual { targets } => targets.clone(),
            SendOrigin::Auto => Vec::new(),
        };
        self.require_connected_device(&targets).await?;
        let tx = self
            .inner
            .lock()
            .await
            .clipboard_cmd_tx
            .clone()
            .ok_or_else(|| "core clipboard manager is stopped".to_string())?;
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        tx.send(
            clipx_core::clipboard::manager::ClipboardCommand::SendFilePath {
                name,
                mime_type,
                path: std::path::PathBuf::from(path),
                take_ownership,
                origin,
                reply_to: reply_tx,
            },
        )
        .map_err(|_| BridgeError::from("core clipboard manager is stopped"))?;
        reply_rx
            .await
            .map_err(|_| BridgeError::from("core clipboard manager is stopped"))?
            .map_err(BridgeError::from)
    }

    async fn device_sender(
        &self,
    ) -> Result<tokio::sync::mpsc::UnboundedSender<DeviceCommands>, String> {
        self.inner
            .lock()
            .await
            .device_tx
            .clone()
            .ok_or_else(|| "core device manager is stopped".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_incoming_clipboard_values_match_the_core_decisions() {
        use clipx_core::notification::IncomingClipboardDecision as Decision;

        assert_eq!(incoming_clipboard_decision_from_ffi(0), Decision::Copy);
        assert_eq!(incoming_clipboard_decision_from_ffi(1), Decision::Ignore);
        assert_eq!(incoming_clipboard_decision_from_ffi(2), Decision::Open);
        assert_eq!(incoming_clipboard_decision_from_ffi(255), Decision::Ignore);
    }
}
