use super::clipstore::{ClipItem, ClipKind, ClipboardStore};
use crate::device::config::INLINE_IMAGE_CAP_BYTES as MAX_IMAGE_BYTES;
use crate::device::settings::{MAX_FILE_OFFER_TTL_HOURS, SettingsStore};
use crate::message::proto;
use crate::notification::{
    IncomingClipboardDecision, IncomingClipboardKind, Prompt,
    platform::NotificationEngine as Engine,
};
use crate::platform::ClipboardSink;
use crate::platform::CoreEvent;
use std::collections::HashSet;
use std::sync::OnceLock;
use std::{
    collections::{VecDeque, hash_map::DefaultHasher},
    fs,
    hash::{Hash, Hasher},
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::{broadcast, mpsc, oneshot, watch};

/// The longest an offer can live, whatever the setting was when it was made.
const MAX_FILE_TTL_MS: u64 = MAX_FILE_OFFER_TTL_HOURS as u64 * 60 * 60 * 1000;
const MAX_CLIPBOARD_TEXT_BYTES: usize = 4 * 1024 * 1024;
const MAX_RICH_TEXT_BYTES: usize = 8 * 1024 * 1024;
const STAGING_CLEANUP_INTERVAL: Duration = Duration::from_secs(15 * 60);

/// Central clipboard processing pipeline for both local and remote content.
///
/// The clipboard manager is responsible for deduplicating changes, storing a
/// history window, prompting the user for remote clipboard approvals, and
/// translating file transfer requests into the correct outbound or inbound
/// actions.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct FileOfferManifest {
    name: String,
    mime_type: String,
    size: u64,
    expires_at_ms: u64,
}

#[derive(Debug, Clone)]
pub enum ClipboardPayload {
    Text(String),
    /// A URL the user chose to send as a link (validated before it is sent).
    Link(String),
    RichText {
        text: String,
        html: String,
    },
    Image {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    Files(Vec<String>),
    FileBytes {
        name: String,
        mime_type: String,
        data: Vec<u8>,
    },
    FilePath {
        path: PathBuf,
        name: String,
        mime_type: String,
    },
}

/// Where an outbound clipboard item came from. Per-device auto-send settings
/// (on/off and the allowed content kinds) only apply to `Auto`; an explicit
/// send by the user ignores them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendOrigin {
    /// Picked up by the clipboard watcher. Goes to every connected peer whose
    /// auto-send setting allows it.
    Auto,
    /// Sent on purpose (send button, CLI, drag and drop, Android overlay).
    /// `targets` are the device ids to send to; empty means every connected
    /// peer.
    Manual { targets: Vec<String> },
}

impl SendOrigin {
    /// A deliberate send to every connected peer.
    pub fn manual_all() -> Self {
        SendOrigin::Manual {
            targets: Vec::new(),
        }
    }
}

/// Outbound instructions emitted by the clipboard manager toward the network or
/// device layers.
#[derive(Debug)]
pub enum ClipboardOutbound {
    Payload(ClipboardPayload, SendOrigin),
    FileOffer {
        origin: SendOrigin,
        file_id: String,
        name: String,
        mime_type: String,
        size: u64,
        expires_at_ms: u64,
    },
    FileRequest {
        device_id: String,
        file_id: String,
        entry_id: String,
        file_name: String,
        total_size: u64,
        offer_expires_at_ms: u64,
    },
    FileDownloadFinished {
        file_id: String,
    },
    FileTransferCancel {
        device_id: String,
        file_id: String,
    },
    FileStream {
        device_id: String,
        file_id: String,
        file_name: String,
        path: PathBuf,
        total_size: u64,
        start_offset: u64,
    },
}

/// Result of the slow half of staging a local file, sent back to the manager
/// by the background task that did the disk work.
struct StagedFile {
    file_id: String,
    name: String,
    mime_type: String,
    /// `<file_id>.part`: the staged bytes, not yet visible as an offer.
    part: PathBuf,
    /// Size of the staged bytes, or why staging failed (nothing is left behind).
    result: Result<u64, String>,
    reply_to: Option<oneshot::Sender<Result<(), String>>>,
    origin: SendOrigin,
}

#[allow(unused)]
struct IncomingResolved {
    payload: IncomingPayload,
    source_device_name: String,
    source_device_id: String,
    entry_id: String,
    decision: IncomingClipboardDecision,
}

pub enum IncomingPayload {
    Text(String),
    /// A link from a peer; already validated by the device manager.
    Link(String),
    RichText {
        text: String,
        html: String,
    },
    Image {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    FileOffer {
        file: proto::FileOffer,
    },
}

/// Commands sent into the clipboard manager's async processing loop.
///
/// These calls describe local history queries, incoming remote content, and file
/// operations that need to be coordinated with the clipboard history store and the
/// user approval flow.
pub enum ClipboardCommand {
    /// Removes every file this device has staged for offers.
    ClearTransferData {
        reply_to: tokio::sync::oneshot::Sender<()>,
    },
    GetHistory {
        limit: Option<usize>,
        reply_to: oneshot::Sender<Vec<ClipItem>>,
    },
    RemoveEntry {
        id: String,
        reply_to: oneshot::Sender<bool>,
    },
    ClearHistory {
        reply_to: oneshot::Sender<()>,
    },
    IncomingRemote {
        payload: IncomingPayload,
        source_device_name: String,
        source_device_id: String,
    },
    IncomingFilePath {
        source_device_id: String,
        file_id: String,
        path: PathBuf,
    },
    LocalChangeDetected {
        payload: ClipboardPayload,
    },
    SendLocal {
        payload: ClipboardPayload,
        /// Device ids to send to; empty means every connected peer.
        targets: Vec<String>,
    },
    SendFilePath {
        name: String,
        mime_type: String,
        path: PathBuf,
        /// The caller hands the file over: it is a private temporary copy (for
        /// example Android's cache file), so the core may move it into staging
        /// instead of copying it a second time. Never set this for a file the
        /// user owns.
        take_ownership: bool,
        /// `Auto` for a background sync, `Manual` for an explicit send.
        origin: SendOrigin,
        reply_to: oneshot::Sender<Result<(), String>>,
    },
    PeerFileDownloadRequest {
        device_id: String,
        file_id: String,
        offset: u64,
    },
    DownloadHistoryFile {
        entry_id: String,
        reply_to: oneshot::Sender<String>,
    },
    /// Put a received text / rich-text history item back on the system
    /// clipboard exactly as it arrived (HTML preserved), registering the write
    /// so the watcher does not echo it back to the network.
    CopyHistoryEntry {
        id: String,
        reply_to: oneshot::Sender<Result<(), String>>,
    },
    /// Save a stored image-history PNG to the user's Downloads location.
    SaveHistoryImage {
        id: String,
        reply_to: oneshot::Sender<Result<String, String>>,
    },
    /// Open a received link history entry in the system browser.
    OpenHistoryLink {
        id: String,
        reply_to: oneshot::Sender<Result<(), String>>,
    },
    FileDownloadReleased {
        file_id: String,
    },
    ResumeDownload {
        entry_id: String,
        file_id: String,
    },
}

/// Runtime coordinator for clipboard content and transfer events.
pub struct ClipboardManager<E: Engine, S: ClipboardSink> {
    store: ClipboardStore,
    notification: E,
    clipboard_sink: S,
    recent_hashes: VecDeque<u64>,
    outbound_tx: mpsc::UnboundedSender<ClipboardOutbound>,
    resolved_tx: mpsc::UnboundedSender<IncomingResolved>,
    resolved_rx: mpsc::UnboundedReceiver<IncomingResolved>,
    staged_tx: mpsc::UnboundedSender<StagedFile>,
    staged_rx: mpsc::UnboundedReceiver<StagedFile>,
    events_tx: broadcast::Sender<CoreEvent>,
    files_dir: PathBuf,
    images_dir: PathBuf,
    active_downloads: std::collections::HashSet<String>,
    /// Ids whose `<id>.part` file is being written by a background task. The
    /// cleanup sweep must not touch those.
    staging_in_flight: std::collections::HashSet<String>,
    settings: SettingsStore,
}

impl<E: Engine + Clone + 'static, S: ClipboardSink + 'static> ClipboardManager<E, S> {
    pub fn new(
        history_path: PathBuf,
        max_history: usize,
        notification: E,
        clipboard_sink: S,
        outbound_tx: mpsc::UnboundedSender<ClipboardOutbound>,
        events_tx: broadcast::Sender<CoreEvent>,
    ) -> Self {
        let files_dir = crate::device::config::transfer_dir().join("clipboard-files");
        let _ = fs::create_dir_all(&files_dir);

        // Image history is stored alongside the persistent history database,
        // not in the temporary file-staging directory.
        let images_dir = history_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("clipboard-images");

        if let Err(error) = fs::create_dir_all(&images_dir) {
            tracing::warn!(
                path = ?images_dir,
                %error,
                "failed to create clipboard image history directory"
            );
        }

        let store = ClipboardStore::load(history_path, max_history);
        cleanup_orphaned_history_images(&images_dir, &store.history);
        let (resolved_tx, resolved_rx) = mpsc::unbounded_channel();
        let (staged_tx, staged_rx) = mpsc::unbounded_channel();
        Self {
            store,
            notification,
            clipboard_sink,
            recent_hashes: VecDeque::with_capacity(8),
            outbound_tx,
            resolved_tx,
            resolved_rx,
            staged_tx,
            staged_rx,
            events_tx,
            files_dir,
            images_dir,
            active_downloads: std::collections::HashSet::new(),
            staging_in_flight: std::collections::HashSet::new(),
            settings: SettingsStore::in_memory(),
        }
    }

    pub fn with_settings(mut self, settings: SettingsStore) -> Self {
        self.settings = settings;
        self.apply_history_limit();
        self
    }

    fn apply_history_limit(&mut self) {
        let limit = self.settings.get().history_limit as usize;
        if self.store.set_capacity(limit) {
            cleanup_orphaned_history_images(&self.images_dir, &self.store.history);
            self.notify_clipboard_changed();
        }
    }

    fn notify_clipboard_changed(&self) {
        let _ = self.events_tx.send(CoreEvent::ClipboardChanged);
    }

    fn notify_info(&self, title: &'static str, body: impl Into<String>) {
        let notification = self.notification.clone();
        let body = body.into();
        tokio::spawn(async move {
            notification.notify_info(title, body).await;
        });
    }
    fn notify_transfer(
        &self,
        device_id: &str,
        device_name: &str,
        entry_id: &str,
        file_id: &str,
        file_name: &str,
        direction: &str,
        done: u64,
        total: u64,
        state: &str,
        message: impl Into<String>,
    ) {
        let message = message.into();
        if matches!(
            state,
            "complete" | "failed" | "expired" | "cancelled" | "interrupted"
        ) {
            tracing::debug!(%file_id, direction, state, done, total, "clipboard file transfer state changed");
        } else {
            tracing::trace!(%file_id, direction, state, done, total, "clipboard file transfer progress");
        }
        let _ = self.events_tx.send(CoreEvent::FileTransferChanged {
            entry_id: entry_id.to_string(),
            file_id: file_id.to_string(),
            file_name: file_name.to_string(),
            direction: direction.to_string(),
            done,
            total,
            state: state.to_string(),
            message: message.clone(),
            device_id: device_id.to_string(),
            device_name: device_name.to_string(),
            // These are the saving/complete/failed states of a finished
            // download, where pausing no longer applies.
            can_pause: false,
        });

        // ClipboardManager owns the post-transfer stages (saving/complete)
        // after DeviceManager has finished receiving the bytes. Forward those
        // stages to the native notification engine too, otherwise the Windows
        // progress toast can remain at 100% with a "Downloading…" status.
        let notification_future = self.notification.notify_file_transfer(
            file_id.to_string(),
            file_name.to_string(),
            direction.to_string(),
            done,
            total,
            state.to_string(),
            message,
            None,
        );
        // Queue the native event before yielding to Tokio. This preserves the
        // state order: requesting -> receiving -> saving -> complete.
        tokio::spawn(notification_future);
    }

    pub async fn run(
        mut self,
        shutdown_rx: watch::Receiver<bool>,
        mut command_rx: mpsc::UnboundedReceiver<ClipboardCommand>,
    ) {
        tracing::info!("clipboard manager started");
        let (watcher_tx, mut watcher_rx) = mpsc::unbounded_channel();
        #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
        let watcher_task = tokio::spawn(super::watcher::watch_clipboard(
            shutdown_rx.clone(),
            watcher_tx,
        ));
        #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
        drop(watcher_tx);
        let mut shutdown_rx = shutdown_rx;
        let mut settings_rx = self.settings.subscribe();
        let mut cleanup_interval = tokio::time::interval(STAGING_CLEANUP_INTERVAL);
        cleanup_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => { if *shutdown_rx.borrow() { break; } }
                Some(payload) = watcher_rx.recv() => self.on_local_change(payload),
                Some(cmd) = command_rx.recv() => self.handle_command(cmd),
                Some(resolved) = self.resolved_rx.recv() => self.on_incoming_resolved(resolved),
                Some(staged) = self.staged_rx.recv() => self.on_file_staged(staged),
                _ = cleanup_interval.tick() => self.cleanup_expired_files(),
                Ok(()) = settings_rx.changed() => self.apply_history_limit(),
            }
        }
        #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
        let _ = watcher_task.await;
        tracing::info!("clipboard manager stopped");
    }

    fn handle_command(&mut self, cmd: ClipboardCommand) {
        tracing::trace!(
            command = clipboard_command_name(&cmd),
            "clipboard command received"
        );
        if clipboard_command_name(&cmd) != "get_history" {
            tracing::debug!(command = clipboard_command_name(&cmd), "clipboard command");
        }
        self.cleanup_expired_files();
        match cmd {
            ClipboardCommand::GetHistory { limit, reply_to } => {
                let v = self.history_snapshot();
                let v = v.into_iter().take(limit.unwrap_or(usize::MAX)).collect();
                let _ = reply_to.send(v);
            }
            ClipboardCommand::RemoveEntry { id, reply_to } => {
                let file = self
                    .store
                    .history
                    .iter()
                    .find(|item| item.id == id)
                    .and_then(|item| {
                        item.file_id
                            .as_ref()
                            .map(|file_id| (item.source_device_id.clone(), file_id.clone()))
                    });
                let removed = self.store.remove(&id);
                if removed {
                    if let Some((device_id, file_id)) = file {
                        self.cancel_file_transfer(device_id, file_id);
                    }
                    cleanup_orphaned_history_images(&self.images_dir, &self.store.history);
                    self.notify_clipboard_changed();
                }
                let _ = reply_to.send(removed);
            }
            ClipboardCommand::ClearTransferData { reply_to } => {
                if let Ok(entries) = fs::read_dir(&self.files_dir) {
                    for path in entries.flatten().map(|e| e.path()) {
                        let in_flight = path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .is_some_and(|id| self.staging_in_flight.contains(id));
                        if !in_flight {
                            let _ = fs::remove_file(path);
                        }
                    }
                }
                let _ = reply_to.send(());
            }
            ClipboardCommand::ClearHistory { reply_to } => {
                let files: Vec<(String, String)> = self
                    .store
                    .history
                    .iter()
                    .filter_map(|item| {
                        item.file_id
                            .as_ref()
                            .map(|file_id| (item.source_device_id.clone(), file_id.clone()))
                    })
                    .collect();
                let had = !self.store.history.is_empty();
                self.store.clear();
                cleanup_orphaned_history_images(&self.images_dir, &self.store.history);
                for (device_id, file_id) in files {
                    self.cancel_file_transfer(device_id, file_id);
                }
                if had {
                    self.notify_clipboard_changed();
                }
                let _ = reply_to.send(());
            }
            ClipboardCommand::IncomingRemote {
                payload,
                source_device_name,
                source_device_id,
            } => self.spawn_incoming_prompt(payload, source_device_name, source_device_id),
            ClipboardCommand::IncomingFilePath {
                source_device_id,
                file_id,
                path,
            } => self.finish_file_download(source_device_id, file_id, path),
            ClipboardCommand::LocalChangeDetected { payload } => self.on_local_change(payload),
            ClipboardCommand::SendLocal { payload, targets } => self.send_local(payload, targets),
            ClipboardCommand::SendFilePath {
                name,
                mime_type,
                path,
                take_ownership,
                origin,
                reply_to,
            } => {
                // Replies once the file is staged and offered; the manager keeps
                // serving other commands in the meantime.
                self.begin_file_offer(
                    path,
                    name,
                    mime_type,
                    take_ownership,
                    Some(reply_to),
                    origin,
                );
            }
            ClipboardCommand::PeerFileDownloadRequest {
                device_id,
                file_id,
                offset,
            } => self.send_file_for_peer(device_id, file_id, Some(offset)),
            ClipboardCommand::DownloadHistoryFile { entry_id, reply_to } => {
                let message = self.start_download(&entry_id);
                tracing::debug!(%entry_id, %message, "history file download");
                let _ = reply_to.send(message);
            }
            ClipboardCommand::CopyHistoryEntry { id, reply_to } => {
                let _ = reply_to.send(self.copy_history_entry(&id));
            }
            ClipboardCommand::SaveHistoryImage { id, reply_to } => {
                let _ = reply_to.send(self.save_history_image(&id));
            }
            ClipboardCommand::OpenHistoryLink { id, reply_to } => {
                let _ = reply_to.send(self.open_history_link(&id));
            }
            ClipboardCommand::FileDownloadReleased { file_id } => {
                self.release_download(&file_id);
            }
            ClipboardCommand::ResumeDownload { entry_id, file_id } => {
                self.resume_download(&entry_id, &file_id);
            }
        }
    }

    fn send_local(&mut self, payload: ClipboardPayload, targets: Vec<String>) {
        // Send the normalized link (scheme added, whitespace trimmed), not what
        // the user typed, so peers without link support get a usable URL as text.
        let payload = match payload {
            ClipboardPayload::Link(url) => match super::link::normalize_link(&url) {
                Ok(link) => ClipboardPayload::Link(link),
                Err(message) => {
                    self.notify_info("Not a valid link", message);
                    return;
                }
            },
            other => other,
        };
        if !self.validate_clipboard_payload(&payload) {
            return;
        }
        let (kind, bytes, items) = payload_metrics(&payload);
        tracing::debug!(
            kind,
            bytes,
            items,
            "local clipboard payload submitted for sending"
        );
        self.remember_hash(payload_hash(&payload));
        self.emit_local_payload(payload, SendOrigin::Manual { targets });
    }

    fn on_local_change(&mut self, payload: ClipboardPayload) {
        let settings = self.settings.get();
        if !settings.auto_share {
            tracing::trace!("automatic sharing is paused");
            return;
        }
        let payload = match payload {
            ClipboardPayload::Text(text) if settings.detect_links => detected_link(text),
            other => other,
        };
        if !self.validate_clipboard_payload(&payload) {
            return;
        }
        let (kind, bytes, items) = payload_metrics(&payload);
        let hash = payload_hash(&payload);
        if self.recent_hashes.contains(&hash) {
            tracing::trace!(
                kind,
                bytes,
                items,
                "duplicate local clipboard change ignored"
            );
            return;
        }
        tracing::debug!(kind, bytes, items, "local clipboard change accepted");
        self.remember_hash(hash);
        self.emit_local_payload(payload, SendOrigin::Auto);
    }

    fn validate_clipboard_payload(&self, payload: &ClipboardPayload) -> bool {
        match payload {
            ClipboardPayload::Text(text) if text.len() > MAX_CLIPBOARD_TEXT_BYTES => {
                self.notify_info(
                    "Clipboard too large",
                    "This text is larger than 4 MiB. Send it as a file instead.",
                );
                false
            }
            ClipboardPayload::Link(url) => match super::link::normalize_link(url) {
                Ok(_) => true,
                Err(message) => {
                    self.notify_info("Not a valid link", message);
                    false
                }
            },
            ClipboardPayload::RichText { text, html }
                if text.len() > MAX_CLIPBOARD_TEXT_BYTES
                    || text.len().saturating_add(html.len()) > MAX_RICH_TEXT_BYTES =>
            {
                self.notify_info(
                    "Clipboard too large",
                    "This rich text exceeds the clipboard limit. Send it as a file instead.",
                );
                false
            }
            _ => true,
        }
    }

    fn remember_hash(&mut self, hash: u64) {
        if let Some(pos) = self.recent_hashes.iter().position(|v| *v == hash) {
            self.recent_hashes.remove(pos);
        }
        self.recent_hashes.push_front(hash);
        while self.recent_hashes.len() > 8 {
            self.recent_hashes.pop_back();
        }
    }

    fn emit_local_payload(&mut self, payload: ClipboardPayload, origin: SendOrigin) {
        match payload {
            ClipboardPayload::Files(paths) => {
                for path in paths {
                    if let Ok(meta) = fs::metadata(&path) {
                        if !meta.is_file() {
                            continue;
                        }
                        let path_buf = PathBuf::from(&path);
                        let name = path_buf
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("clipboard-file")
                            .to_string();
                        let mime_type = mime_from_name(&name);
                        self.begin_file_offer(
                            path_buf,
                            name,
                            mime_type,
                            false,
                            None,
                            origin.clone(),
                        );
                    }
                }
            }
            ClipboardPayload::FilePath {
                path,
                name,
                mime_type,
            } => {
                self.begin_file_offer(path, name, mime_type, false, None, origin);
            }
            ClipboardPayload::FileBytes {
                name,
                mime_type,
                data,
            } => {
                if let Err(error) = self.store_file_offer_from_bytes(name, mime_type, data, origin)
                {
                    tracing::warn!(%error, "failed to stage clipboard file bytes");
                }
            }

            ClipboardPayload::Image {
                width,
                height,
                rgba,
            } => {
                let valid = width > 0
                    && height > 0
                    && (width as usize)
                        .checked_mul(height as usize)
                        .and_then(|v| v.checked_mul(4))
                        == Some(rgba.len());

                if !valid {
                    tracing::warn!("invalid clipboard image dropped");
                    return;
                }

                let settings = self.settings.get();
                if settings.images_as_files || rgba.len() > settings.inline_image_limit_bytes() {
                    self.send_oversized_image_as_file(width, height, rgba, origin);
                    return;
                }

                let _ = self.outbound_tx.send(ClipboardOutbound::Payload(
                    ClipboardPayload::Image {
                        width,
                        height,
                        rgba,
                    },
                    origin,
                ));
            }
            other => {
                let _ = self
                    .outbound_tx
                    .send(ClipboardOutbound::Payload(other, origin));
            }
        }
    }

    fn send_oversized_image_as_file(
        &mut self,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        origin: SendOrigin,
    ) {
        let settings = self.settings.get();
        let limit = settings.inline_image_limit_bytes();
        tracing::debug!(
            width,
            height,
            bytes = rgba.len(),
            limit,
            "sending image as file offer"
        );

        // Asked for by the user, so only an image over the limit is news.
        if !settings.images_as_files {
            self.notify_info(
                "Sending image as file",
                format!(
                    "{width}×{height} exceeds the {} MiB inline image limit. Sending it as a file instead.",
                    limit >> 20
                ),
            );
        }

        let file_id = uuid::Uuid::new_v4().to_string();
        self.staging_in_flight.insert(file_id.clone());

        let part = self.files_dir.join(format!("{file_id}.part"));
        let staged_tx = self.staged_tx.clone();

        tokio::task::spawn_blocking(move || {
            let result = encode_png_rgba(width, height, &rgba).and_then(|png| {
                fs::write(&part, &png)
                    .map(|_| png.len() as u64)
                    .map_err(|e| {
                        let _ = fs::remove_file(&part);
                        e.to_string()
                    })
            });

            let _ = staged_tx.send(StagedFile {
                file_id,
                name: "clipx-image.png".into(),
                mime_type: "image/png".into(),
                part,
                result,
                reply_to: None,
                origin,
            });
        });
    }

    /// Stage a local file for peers without blocking the manager.
    ///
    /// The slow disk work (looking for an identical staged offer, then link,
    /// move or copy) runs on a blocking thread and writes `<id>.part`. The
    /// result comes back through `staged_rx`, and `on_file_staged` does the quick
    /// bookkeeping (final name, manifest, announcing the offer) on the manager.
    fn begin_file_offer(
        &mut self,
        source: PathBuf,
        name: String,
        mime_type: String,
        take_ownership: bool,
        reply_to: Option<oneshot::Sender<Result<(), String>>>,
        origin: SendOrigin,
    ) {
        let file_id = uuid::Uuid::new_v4().to_string();
        tracing::trace!(%file_id, take_ownership, "starting clipboard file staging");
        self.staging_in_flight.insert(file_id.clone());
        let files_dir = self.files_dir.clone();
        let staged_tx = self.staged_tx.clone();
        tokio::task::spawn_blocking(move || {
            let part = files_dir.join(format!("{file_id}.part"));
            let result = prepare_staged_blob(&files_dir, &source, &part, take_ownership);
            let _ = staged_tx.send(StagedFile {
                file_id,
                name,
                mime_type,
                part,
                result,
                reply_to,
                origin,
            });
        });
    }

    fn on_file_staged(&mut self, staged: StagedFile) {
        let StagedFile {
            file_id,
            name,
            mime_type,
            part,
            result,
            reply_to,
            origin,
        } = staged;
        self.staging_in_flight.remove(&file_id);
        let staged_file_id = file_id.clone();
        let outcome = result
            .and_then(|size| self.finish_file_offer(file_id, name, mime_type, part, size, origin));
        match &outcome {
            Ok(offered_file_id) => {
                tracing::debug!(file_id = %offered_file_id, "clipboard file staged and offered")
            }
            Err(error) => {
                tracing::warn!(file_id = %staged_file_id, %error, "clipboard file staging failed")
            }
        }
        if let Some(reply_to) = reply_to {
            let _ = reply_to.send(outcome.map(|_| ()));
        }
    }

    fn finish_file_offer(
        &mut self,
        file_id: String,
        name: String,
        mime_type: String,
        part: PathBuf,
        size: u64,
        origin: SendOrigin,
    ) -> Result<String, String> {
        let destination = self.files_dir.join(&file_id);
        if let Err(error) = fs::rename(&part, &destination) {
            let _ = fs::remove_file(&part);
            return Err(error.to_string());
        }
        let expires_at_ms = now_ms() + self.settings.get().file_offer_ttl_ms();
        let manifest = FileOfferManifest {
            name: name.clone(),
            mime_type: mime_type.clone(),
            size,
            expires_at_ms,
        };
        let manifest_path = self.files_dir.join(format!("{file_id}.meta"));
        let manifest_bytes = match serde_json::to_vec(&manifest) {
            Ok(bytes) => bytes,
            Err(error) => {
                let _ = fs::remove_file(&destination);
                return Err(error.to_string());
            }
        };
        if let Err(error) = fs::write(&manifest_path, manifest_bytes) {
            let _ = fs::remove_file(&destination);
            return Err(error.to_string());
        }
        if self
            .outbound_tx
            .send(ClipboardOutbound::FileOffer {
                origin,
                file_id: file_id.clone(),
                name,
                mime_type,
                size,
                expires_at_ms,
            })
            .is_err()
        {
            let _ = fs::remove_file(&destination);
            let _ = fs::remove_file(&manifest_path);
            return Err("device manager is stopped".to_string());
        }
        Ok(file_id)
    }

    fn store_file_offer_from_bytes(
        &mut self,
        name: String,
        mime_type: String,
        data: Vec<u8>,
        origin: SendOrigin,
    ) -> Result<String, String> {
        let file_id = uuid::Uuid::new_v4().to_string();
        let path = self.files_dir.join(&file_id);
        fs::write(&path, &data).map_err(|e| e.to_string())?;
        let expires_at_ms = now_ms() + self.settings.get().file_offer_ttl_ms();
        let manifest = FileOfferManifest {
            name: name.clone(),
            mime_type: mime_type.clone(),
            size: data.len() as u64,
            expires_at_ms,
        };
        let manifest_path = self.files_dir.join(format!("{file_id}.meta"));
        let manifest_bytes = serde_json::to_vec(&manifest).map_err(|e| e.to_string())?;
        if let Err(error) = fs::write(&manifest_path, manifest_bytes) {
            let _ = fs::remove_file(&path);
            return Err(error.to_string());
        }
        if self
            .outbound_tx
            .send(ClipboardOutbound::FileOffer {
                origin,
                file_id: file_id.clone(),
                name,
                mime_type,
                size: data.len() as u64,
                expires_at_ms,
            })
            .is_err()
        {
            let _ = fs::remove_file(&path);
            let _ = fs::remove_file(&manifest_path);
            return Err("device manager is stopped".to_string());
        }
        Ok(file_id)
    }

    fn spawn_incoming_prompt(
        &mut self,
        payload: IncomingPayload,
        source_device_name: String,
        source_device_id: String,
    ) {
        let (kind, bytes) = match &payload {
            IncomingPayload::Text(text) => ("text", text.len()),
            IncomingPayload::Link(url) => ("link", url.len()),
            IncomingPayload::RichText { text, html } => ("rich_text", text.len() + html.len()),
            IncomingPayload::Image { rgba, .. } => ("image", rgba.len()),
            IncomingPayload::FileOffer { file } => ("file_offer", file.size as usize),
        };
        tracing::debug!(%source_device_id, kind, bytes, "incoming clipboard content received");
        match &payload {
            IncomingPayload::Text(text) if text.len() > MAX_CLIPBOARD_TEXT_BYTES => {
                self.notify_info(
                    "Clipboard too large",
                    "Received text is larger than 4 MiB. Send it as a file instead.",
                );
                return;
            }
            IncomingPayload::RichText { text, html }
                if text.len() > MAX_CLIPBOARD_TEXT_BYTES
                    || text.len().saturating_add(html.len()) > MAX_RICH_TEXT_BYTES =>
            {
                self.notify_info(
                    "Clipboard too large",
                    "Received rich text exceeds the clipboard limit. Send it as a file instead.",
                );
                return;
            }
            _ => {}
        }
        // Persist the received item before waiting for the prompt. The prompt is an
        // action on an already-received item, not the gate that determines whether
        // history knows about it. This also makes a dismissed prompt recoverable
        // from history later.
        let item = match &payload {
            IncomingPayload::Text(content) => ClipItem {
                id: uuid::Uuid::new_v4().to_string(),
                content: content.clone(),
                source_device: source_device_name.clone(),
                source_device_id: source_device_id.clone(),
                received_at_ms: now_ms(),
                kind: ClipKind::Text,
                html: None,
                file_id: None,
                file_name: None,
                mime_type: None,
                file_size: 0,
                file_expires_at_ms: 0,
                file_downloaded: false,
                local_file_path: None,
                image_path: None,
            },
            IncomingPayload::Link(url) => ClipItem {
                id: uuid::Uuid::new_v4().to_string(),
                content: url.clone(),
                source_device: source_device_name.clone(),
                source_device_id: source_device_id.clone(),
                received_at_ms: now_ms(),
                kind: ClipKind::Link,
                html: None,
                file_id: None,
                file_name: None,
                mime_type: None,
                file_size: 0,
                file_expires_at_ms: 0,
                file_downloaded: false,
                local_file_path: None,
                image_path: None,
            },
            IncomingPayload::RichText { text, html } => ClipItem {
                id: uuid::Uuid::new_v4().to_string(),
                content: text.clone(),
                source_device: source_device_name.clone(),
                source_device_id: source_device_id.clone(),
                received_at_ms: now_ms(),
                kind: ClipKind::RichText,
                html: Some(html.clone()),
                file_id: None,
                file_name: None,
                mime_type: None,
                file_size: 0,
                file_expires_at_ms: 0,
                file_downloaded: false,
                local_file_path: None,
                image_path: None,
            },
            IncomingPayload::Image {
                width,
                height,
                rgba,
            } => {
                let id = uuid::Uuid::new_v4().to_string();
                let image_path = self.persist_history_image(&id, *width, *height, rgba);
                ClipItem {
                    content: format!(
                        "Image clipboard content ({:016x})",
                        image_payload_hash(*width, *height, rgba)
                    ),
                    file_name: Some("clipx-image.png".into()),
                    mime_type: Some("image/png".into()),
                    file_size: image_path
                        .as_ref()
                        .and_then(|p| fs::metadata(p).ok())
                        .map(|m| m.len())
                        .unwrap_or(0),
                    image_path,
                    id,
                    // keep the remaining fields exactly as they are today
                    source_device: source_device_name.clone(),
                    source_device_id: source_device_id.clone(),
                    received_at_ms: now_ms(),
                    kind: ClipKind::Image,
                    html: None,
                    file_id: None,
                    file_expires_at_ms: 0,
                    file_downloaded: false,
                    local_file_path: None,
                }
            }
            IncomingPayload::FileOffer { file } => ClipItem {
                id: uuid::Uuid::new_v4().to_string(),
                content: file.name.clone(),
                source_device: source_device_name.clone(),
                source_device_id: source_device_id.clone(),
                received_at_ms: now_ms(),
                kind: ClipKind::File,
                html: None,
                file_id: Some(file.file_id.clone()),
                file_name: Some(file.name.clone()),
                mime_type: Some(file.mime_type.clone()),
                file_size: file.size,
                file_expires_at_ms: file.expires_at_ms,
                file_downloaded: false,
                local_file_path: None,
                image_path: None,
            },
        };
        let proposed_entry_id = item.id.clone();
        let added = self.store.add(item);
        cleanup_orphaned_history_images(&self.images_dir, &self.store.history);
        let entry_id = if added {
            self.notify_clipboard_changed();
            proposed_entry_id
        } else {
            // ClipboardStore only rejects a duplicate when it is already the
            // history head, so the existing head is the authoritative entry.
            self.store
                .history
                .front()
                .map(|item| item.id.clone())
                .unwrap_or(proposed_entry_id)
        };

        let engine = self.notification.clone();
        let resolved_tx = self.resolved_tx.clone();
        let content = match &payload {
            IncomingPayload::Text(v) => v.clone(),
            IncomingPayload::Link(v) => v.clone(),
            IncomingPayload::RichText { text, .. } => text.clone(),
            IncomingPayload::Image { .. } => "Image clipboard content".into(),
            IncomingPayload::FileOffer { file } => format!(
                "{} ({}, {})",
                file.name,
                file.mime_type,
                format_size(file.size)
            ),
        };
        let kind = match &payload {
            IncomingPayload::Text(_) => IncomingClipboardKind::Text,
            IncomingPayload::Link(_) => IncomingClipboardKind::Link,
            IncomingPayload::RichText { .. } => IncomingClipboardKind::RichText,
            IncomingPayload::Image { .. } => IncomingClipboardKind::Image,
            IncomingPayload::FileOffer { .. } => IncomingClipboardKind::File,
        };
        tokio::spawn(async move {
            let decision = engine
                .ask_clipboard(
                    Prompt::IncomingClipboard {
                        peer_name: source_device_name.clone(),
                        content,
                        kind,
                    },
                    Duration::from_secs(30),
                )
                .await;
            let _ = resolved_tx.send(IncomingResolved {
                payload,
                source_device_name,
                source_device_id,
                entry_id,
                decision,
            });
        });
    }

    fn on_incoming_resolved(&mut self, resolved: IncomingResolved) {
        tracing::debug!(
            entry_id = %resolved.entry_id,
            decision = ?resolved.decision,
            "incoming clipboard prompt resolved"
        );
        let entry_id = resolved.entry_id;
        if resolved.decision != IncomingClipboardDecision::Copy {
            return;
        }
        match resolved.payload {
            IncomingPayload::Text(content) => self.write_text_to_clipboard(content, None),
            IncomingPayload::Link(url) => self.write_text_to_clipboard(url, None),
            IncomingPayload::RichText { text, html } => {
                self.write_text_to_clipboard(text, Some(html))
            }

            IncomingPayload::Image {
                width,
                height,
                rgba,
            } => {
                self.remember_hash(image_payload_hash(width, height, &rgba));
                self.clipboard_sink.write_image(width, height, rgba);
                self.notify_info("Image copied", "Received image is now on your clipboard.");
            }
            IncomingPayload::FileOffer { .. } => {
                let _ = self.start_download(&entry_id);
            }
        }
    }

    fn finish_file_download(&mut self, source_device_id: String, file_id: String, path: PathBuf) {
        let Some(item) = self
            .store
            .history
            .iter()
            .find(|i| i.file_id.as_deref() == Some(file_id.as_str()))
            .cloned()
        else {
            let _ = fs::remove_file(&path);
            self.release_download(&file_id);
            return;
        };
        let entry_id = item.id.clone();
        let peer_id = item.source_device_id.clone();
        let peer_name = item.source_device.clone();
        if item.source_device_id != source_device_id {
            let _ = fs::remove_file(&path);
            self.notify_transfer(
                &peer_id,
                &peer_name,
                &entry_id,
                &file_id,
                item.file_name.as_deref().unwrap_or("file"),
                "download",
                0,
                item.file_size,
                "failed",
                "File data came from an unexpected device",
            );
            self.release_download(&file_id);
            return;
        }
        if item.file_expires_at_ms < now_ms() {
            let _ = fs::remove_file(&path);
            self.notify_transfer(
                &peer_id,
                &peer_name,
                &entry_id,
                &file_id,
                item.file_name.as_deref().unwrap_or("file"),
                "download",
                0,
                item.file_size,
                "expired",
                "File offer expired",
            );
            self.release_download(&file_id);
            return;
        }
        let name = item
            .file_name
            .clone()
            .unwrap_or_else(|| "clipx-file".into());
        let mime_type = item
            .mime_type
            .clone()
            .unwrap_or_else(|| "application/octet-stream".into());
        let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        tracing::debug!(%file_id, bytes = size, "saving completed clipboard file download");
        self.notify_transfer(
            &peer_id,
            &peer_name,
            &entry_id,
            &file_id,
            &name,
            "download",
            size,
            size,
            "saving",
            format!("Saving {name}"),
        );
        let result = self
            .clipboard_sink
            .save_file_from_path(&name, &mime_type, &path);
        let _ = fs::remove_file(&path);
        match result {
            Ok(path) => {
                let mut updated = item;
                updated.file_downloaded = true;
                updated.local_file_path = Some(path.clone());
                updated.content = name.clone();
                updated.source_device_id = source_device_id;
                let _ = self.store.update(updated);
                self.notify_clipboard_changed();
                self.notify_transfer(
                    &peer_id, &peer_name, &entry_id, &file_id, &name, "download", size, size,
                    "complete", path,
                );
                self.release_download(&file_id);
            }
            Err(e) => {
                tracing::warn!(%file_id, error = %e, "failed to save completed clipboard file download");
                self.notify_transfer(
                    &peer_id, &peer_name, &entry_id, &file_id, &name, "download", 0, size,
                    "failed", e,
                );
                self.release_download(&file_id);
            }
        }
    }

    fn start_download(&mut self, entry_id: &str) -> String {
        let Some(item) = self.history_item(entry_id) else {
            return "Clipboard history item not found".into();
        };
        if item.kind != ClipKind::File {
            return "Only file items can be downloaded".into();
        }
        if item.file_downloaded
            && item
                .local_file_path
                .as_deref()
                .is_some_and(|p| PathBuf::from(p).is_file())
        {
            return "File is already downloaded".into();
        }
        if item.file_expires_at_ms < now_ms() {
            return "File offer expired".into();
        }
        let Some(file_id) = item.file_id.clone() else {
            return "File metadata is missing".into();
        };
        if !self.active_downloads.insert(file_id.clone()) {
            return "File download is already in progress".into();
        }
        let file_name = item.file_name.clone().unwrap_or_else(|| "file".to_string());
        if self
            .outbound_tx
            .send(ClipboardOutbound::FileRequest {
                device_id: item.source_device_id,
                file_id: file_id.clone(),
                // The canonical entry id, even when the caller only knew the
                // file id (a notification action): resume state is keyed on it.
                entry_id: item.id.clone(),
                file_name: file_name.clone(),
                total_size: item.file_size,
                offer_expires_at_ms: item.file_expires_at_ms,
            })
            .is_err()
        {
            self.active_downloads.remove(&file_id);
            return "Device manager is stopped".into();
        }
        // DeviceManager owns the actual transfer lifecycle notification.
        // Emitting the same initial state here creates two independent
        // producers, which can race on very small files and briefly reset
        // the UI back to 0%.
        "download requested".into()
    }

    fn resume_download(&mut self, entry_id: &str, file_id: &str) {
        let Some(item) = self.history_item(entry_id) else {
            return;
        };
        if item.kind != ClipKind::File
            || item.file_id.as_deref() != Some(file_id)
            || item.file_downloaded
            || item.file_expires_at_ms < now_ms()
        {
            return;
        }
        self.active_downloads.insert(file_id.to_string());
    }

    fn cancel_file_transfer(&mut self, device_id: String, file_id: String) {
        // History removal is an explicit user cancellation. Tell the device
        // manager first so the active task is cancelled, then immediately
        // remove any sender-side snapshot. Receiver-side cleanup is harmless
        // when no local sender snapshot exists for this file id.
        self.active_downloads.remove(&file_id);
        let _ = self
            .outbound_tx
            .send(ClipboardOutbound::FileTransferCancel {
                device_id: device_id.clone(),
                file_id: file_id.clone(),
            });
        let _ = fs::remove_file(self.files_dir.join(&file_id));
        let _ = fs::remove_file(self.files_dir.join(format!("{file_id}.meta")));

        // Durable cancellation marker: if the process dies after history
        // removal but before DeviceManager handles the cancellation command,
        // startup resume scanning must still treat this transfer as cancelled.
        let incoming_dir = self
            .files_dir
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .join("incoming-files");
        let _ = fs::create_dir_all(&incoming_dir);
        let marker = incoming_dir.join(format!("clipx-{file_id}.cancelled"));
        let _ = fs::write(&marker, now_ms().to_string());
        let _ = fs::remove_file(incoming_dir.join(format!("clipx-{file_id}.resume")));
        let _ = fs::remove_file(incoming_dir.join(format!("clipx-{file_id}.paused")));
        let _ = fs::remove_file(incoming_dir.join(format!("clipx-{device_id}-{file_id}")));
    }

    fn release_download(&mut self, file_id: &str) {
        if self.active_downloads.remove(file_id) {
            let _ = self
                .outbound_tx
                .send(ClipboardOutbound::FileDownloadFinished {
                    file_id: file_id.to_string(),
                });
        }
    }

    /// Puts text (and its HTML, when present) on the system clipboard exactly
    /// as received, and remembers the hash so the watcher does not send our
    /// own write back out.
    fn write_text_to_clipboard(&mut self, text: String, html: Option<String>) {
        match html.filter(|h| !h.trim().is_empty()) {
            Some(html) => {
                self.remember_hash(payload_hash(&ClipboardPayload::RichText {
                    text: text.clone(),
                    html: html.clone(),
                }));
                self.clipboard_sink.write_rich_text(text, html);
            }
            None => {
                self.remember_hash(payload_hash(&ClipboardPayload::Text(text.clone())));
                self.clipboard_sink.write_text(text);
            }
        }
    }

    /// Opens a received link in the system browser. The stored URL is checked
    /// again here, so a hand-edited history file cannot open anything else.
    fn open_history_link(&self, id: &str) -> Result<(), String> {
        let Some(item) = self.history_item(id) else {
            return Err("Clipboard history item not found".into());
        };
        if item.kind != ClipKind::Link {
            return Err("History entry is not a link".into());
        }
        super::link::open_link(&item.content)
    }

    fn copy_history_entry(&mut self, id: &str) -> Result<(), String> {
        let Some(item) = self.history_item(id) else {
            return Err("Clipboard history item not found".into());
        };

        match item.kind {
            ClipKind::Text | ClipKind::Link => {
                self.write_text_to_clipboard(item.content, None);
            }
            ClipKind::RichText => {
                self.write_text_to_clipboard(item.content, item.html);
            }
            ClipKind::Image => {
                let image_path = item
                    .image_path
                    .as_deref()
                    .ok_or("Image data is unavailable for this history entry")?;

                let (width, height, rgba) = decode_png_rgba(Path::new(image_path))?;

                self.remember_hash(image_payload_hash(width, height, &rgba));

                self.clipboard_sink.write_image(width, height, rgba);
            }
            ClipKind::File => {
                return Err("Files must be downloaded instead".into());
            }
        }

        Ok(())
    }

    fn save_history_image(&self, id: &str) -> Result<String, String> {
        let Some(item) = self.history_item(id) else {
            return Err("Clipboard history item not found".into());
        };

        if item.kind != ClipKind::Image {
            return Err("History entry is not an image".into());
        }

        let image_path = item
            .image_path
            .as_deref()
            .ok_or("Image data is unavailable for this history entry")?;

        let source = Path::new(image_path);

        if !source.is_file() {
            return Err("Stored image file is no longer available".into());
        }

        let name = item.file_name.as_deref().unwrap_or("clipx-image.png");

        let mime_type = item.mime_type.as_deref().unwrap_or("image/png");

        self.clipboard_sink
            .save_file_from_path(name, mime_type, source)
    }

    /// Look a history item up by its entry id or by its file id. Transfer
    /// notifications only carry the file id, so both must work.
    fn history_item(&self, id: &str) -> Option<ClipItem> {
        self.store
            .history
            .iter()
            .find(|item| item.id == id)
            .or_else(|| {
                self.store
                    .history
                    .iter()
                    .find(|item| item.file_id.as_deref() == Some(id))
            })
            .cloned()
    }

    fn history_snapshot(&mut self) -> Vec<ClipItem> {
        let mut changed = false;
        for item in self.store.history.iter_mut() {
            if item.kind == ClipKind::File && item.file_downloaded {
                let exists = item.local_file_path.as_deref().is_some_and(|path| {
                    // Android content URIs aren't filesystem paths; the app checks those itself.
                    path.starts_with("content://") || PathBuf::from(path).is_file()
                });
                if !exists {
                    item.file_downloaded = false;
                    item.local_file_path = None;
                    changed = true;
                }
            }
        }
        if changed {
            self.store.persist();
            self.notify_clipboard_changed();
        }
        self.store.history.iter().cloned().collect()
    }

    fn cleanup_expired_files(&self) {
        cleanup_staging_dir(&self.files_dir, &self.staging_in_flight);
    }

    fn persist_history_image(&self, id: &str, w: u32, h: u32, rgba: &[u8]) -> Option<String> {
        let path = self.images_dir.join(format!("{id}.png"));
        match encode_png_rgba(w, h, rgba)
            .and_then(|png| fs::write(&path, png).map_err(|e| e.to_string()))
        {
            Ok(()) => Some(path.to_string_lossy().into_owned()),
            Err(error) => {
                tracing::warn!(%error, "could not persist received image for history");
                let _ = fs::remove_file(&path);
                None
            }
        }
    }

    fn send_file_for_peer(
        &mut self,
        device_id: String,
        file_id: String,
        requested_offset: Option<u64>,
    ) {
        let manifest_path = self.files_dir.join(format!("{file_id}.meta"));
        let manifest = match fs::read(&manifest_path)
            .ok()
            .and_then(|b| serde_json::from_slice::<FileOfferManifest>(&b).ok())
        {
            Some(v) => v,
            None => {
                self.notify_info("File unavailable", "The file offer is no longer available");
                return;
            }
        };
        if manifest.expires_at_ms < now_ms() {
            let _ = fs::remove_file(self.files_dir.join(&file_id));
            let _ = fs::remove_file(&manifest_path);
            self.notify_info("File expired", "The file offer has expired");
            return;
        }
        let path = self.files_dir.join(&file_id);
        let Ok(meta) = fs::metadata(&path) else {
            self.notify_info("File unavailable", "The offered file is missing");
            return;
        };
        if meta.len() != manifest.size {
            self.notify_info(
                "File changed",
                "The offered file is no longer the same size",
            );
            return;
        }
        let offset = requested_offset.unwrap_or(0);
        if offset > manifest.size {
            self.notify_info(
                "Resume unavailable",
                "The requested transfer offset is invalid",
            );
            return;
        }
        let _ = self.outbound_tx.send(ClipboardOutbound::FileStream {
            device_id,
            file_id,
            file_name: manifest.name,
            path,
            total_size: manifest.size,
            start_offset: offset,
        });
    }
}

/// A live staged offer with the same bytes as `source`. Size is the cheap
/// filter; bytes are compared only when a same-size candidate exists.
/// Names are ignored.
fn find_identical_offer(files_dir: &Path, source: &Path, size: u64) -> Option<String> {
    let now = now_ms();
    for entry in fs::read_dir(files_dir).ok()?.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) != Some("meta") {
            continue;
        }
        let Some(file_id) = p.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(m) = fs::read(&p)
            .ok()
            .and_then(|b| serde_json::from_slice::<FileOfferManifest>(&b).ok())
        else {
            continue;
        };
        if m.size != size || m.expires_at_ms < now {
            continue;
        }
        if files_equal(source, &files_dir.join(file_id)).unwrap_or(false) {
            return Some(file_id.to_owned());
        }
    }
    None
}

/// How a staged blob was produced.
#[derive(Debug, PartialEq, Eq)]
enum StageHow {
    Linked,
    Moved,
    Copied,
}

/// Put the bytes of `source` at `destination`, as cheaply as is safe:
///
/// 1. an identical live staged blob exists -> hard link to it (source untouched)
/// 2. the caller owns the source           -> move it (instant on the same volume)
/// 3. otherwise                            -> full copy
///
/// Each step falls back to the next, so the worst case is a plain copy.
fn stage_blob(
    files_dir: &Path,
    source: &Path,
    destination: &Path,
    size: u64,
    take_ownership: bool,
) -> Result<StageHow, String> {
    let span = tracing::debug_span!("elapsed-time");
    let _guard = span.enter();
    let t = std::time::Instant::now();
    let linked = hard_links_supported(files_dir)
        && find_identical_offer(files_dir, source, size).is_some_and(|existing| {
            match fs::hard_link(files_dir.join(&existing), destination) {
                Ok(()) => true,
                Err(e) => {
                    tracing::debug!(error = %e, "hard_link to identical offer failed, staging normally");
                    false
                }
            }
        });
    tracing::debug!(
        elapsed_after_identical_offer_us = t.elapsed().as_micros(),
        "after find_identical_offer(..)"
    );
    if linked {
        tracing::trace!(
            bytes = size,
            strategy = "hard_link",
            "clipboard file staged"
        );
        return Ok(StageHow::Linked);
    }
    if take_ownership && fs::rename(source, destination).is_ok() {
        tracing::trace!(bytes = size, strategy = "move", "clipboard file staged");
        return Ok(StageHow::Moved);
    }
    let copied = fs::copy(source, destination).map_err(|e| e.to_string())?;
    tracing::trace!(bytes = copied, strategy = "copy", "clipboard file staged");
    Ok(StageHow::Copied)
}

/// Slow half of staging a local file; safe to run off the manager thread.
/// Leaves the staged bytes at `part` and returns their size. On failure nothing
/// is left behind.
fn prepare_staged_blob(
    files_dir: &Path,
    source: &Path,
    part: &Path,
    take_ownership: bool,
) -> Result<u64, String> {
    let meta = fs::metadata(source).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("selected path is not a file".into());
    }
    stage_blob(files_dir, source, part, meta.len(), take_ownership).inspect_err(|_| {
        let _ = fs::remove_file(part);
    })?;
    // Report what was actually staged, in case the source changed while copying.
    fs::metadata(part).map(|m| m.len()).map_err(|error| {
        let _ = fs::remove_file(part);
        error.to_string()
    })
}

/// Remove expired offers and orphans from the staging directory.
///
/// `<id>.part` files belong to a staging task that is still running when `id` is
/// in `in_flight`; those are left alone. Any other `.part` file is a leftover
/// from a crash or a stopped app and is removed.
fn cleanup_staging_dir(files_dir: &Path, in_flight: &std::collections::HashSet<String>) {
    let Ok(entries) = fs::read_dir(files_dir) else {
        return;
    };
    let mut manifests = std::collections::HashSet::new();
    let now = now_ms();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("meta") {
            continue;
        }
        let file_id = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string();
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_slice::<FileOfferManifest>(&bytes) else {
            continue;
        };
        manifests.insert(file_id.clone());
        if manifest.expires_at_ms < now {
            let _ = fs::remove_file(files_dir.join(&file_id));
            let _ = fs::remove_file(path);
        }
    }
    // A crash can leave a staged data file without its manifest. The offer
    // TTL is at most a week, so an orphan older than that cannot represent a
    // live offer and is safe to remove.
    let cutoff = std::time::SystemTime::now()
        .checked_sub(Duration::from_millis(MAX_FILE_TTL_MS))
        .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
    if let Ok(entries) = fs::read_dir(files_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let ext = path.extension().and_then(|e| e.to_str());
            if ext == Some("meta") {
                continue;
            }
            if ext == Some("part") {
                let id = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default();
                if !in_flight.contains(id) {
                    let _ = fs::remove_file(&path);
                }
                continue;
            }
            let id = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default();
            if manifests.contains(id) {
                continue;
            }
            if fs::metadata(&path)
                .and_then(|m| m.modified())
                .is_ok_and(|modified| modified < cutoff)
            {
                let _ = fs::remove_file(path);
            }
        }
    }
}

fn cleanup_orphaned_history_images(images_dir: &Path, history: &VecDeque<ClipItem>) {
    // Image history files are named <history-entry-id>.png.
    let retained: HashSet<String> = history
        .iter()
        .filter(|item| item.kind == ClipKind::Image)
        .map(|item| format!("{}.png", item.id))
        .collect();

    let entries = match fs::read_dir(images_dir) {
        Ok(entries) => entries,
        Err(error) => {
            tracing::warn!(
                path = ?images_dir,
                %error,
                "failed to scan clipboard image history directory"
            );
            return;
        }
    };

    for entry in entries.flatten() {
        let path = entry.path();

        // Only manage PNG files in this directory.
        if !path.is_file() || path.extension().and_then(|ext| ext.to_str()) != Some("png") {
            continue;
        }

        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };

        if retained.contains(name) {
            continue;
        }

        if let Err(error) = fs::remove_file(&path) {
            tracing::warn!(
                path = ?path,
                %error,
                "failed to remove orphaned clipboard history image"
            );
        }
    }
}

/// Metadata safe for logs: never includes clipboard text, image bytes, or file contents.
/// A copied web address, written with its scheme, is sent as a link.
fn detected_link(text: String) -> ClipboardPayload {
    let trimmed = text.trim();
    if (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
        && let Ok(link) = super::link::normalize_link(trimmed)
    {
        return ClipboardPayload::Link(link);
    }
    ClipboardPayload::Text(text)
}

fn payload_metrics(payload: &ClipboardPayload) -> (&'static str, usize, usize) {
    match payload {
        ClipboardPayload::Text(text) => ("text", text.len(), 1),
        ClipboardPayload::Link(url) => ("link", url.len(), 1),
        ClipboardPayload::RichText { text, html } => ("rich_text", text.len() + html.len(), 1),
        ClipboardPayload::Image { rgba, .. } => ("image", rgba.len(), 1),
        ClipboardPayload::Files(paths) => ("files", 0, paths.len()),
        ClipboardPayload::FileBytes { data, .. } => ("file_bytes", data.len(), 1),
        ClipboardPayload::FilePath { .. } => ("file_path", 0, 1),
    }
}

fn clipboard_command_name(command: &ClipboardCommand) -> &'static str {
    match command {
        ClipboardCommand::ClearTransferData { .. } => "clear_transfer_data",
        ClipboardCommand::GetHistory { .. } => "get_history",
        ClipboardCommand::RemoveEntry { .. } => "remove_entry",
        ClipboardCommand::ClearHistory { .. } => "clear_history",
        ClipboardCommand::IncomingRemote { .. } => "incoming_remote",
        ClipboardCommand::IncomingFilePath { .. } => "incoming_file_path",
        ClipboardCommand::LocalChangeDetected { .. } => "local_change_detected",
        ClipboardCommand::SendLocal { .. } => "send_local",
        ClipboardCommand::SendFilePath { .. } => "send_file_path",
        ClipboardCommand::PeerFileDownloadRequest { .. } => "peer_file_download_request",
        ClipboardCommand::DownloadHistoryFile { .. } => "download_history_file",
        ClipboardCommand::CopyHistoryEntry { .. } => "copy_history_entry",
        ClipboardCommand::SaveHistoryImage { .. } => "save_history_image",
        ClipboardCommand::FileDownloadReleased { .. } => "file_download_released",
        ClipboardCommand::OpenHistoryLink { .. } => "open_history_link",
        ClipboardCommand::ResumeDownload { .. } => "resume_download",
    }
}
fn payload_hash(p: &ClipboardPayload) -> u64 {
    let mut h = DefaultHasher::new();
    match p {
        ClipboardPayload::Text(s) => {
            0u8.hash(&mut h);
            s.hash(&mut h);
        }
        ClipboardPayload::Link(s) => {
            6u8.hash(&mut h);
            s.hash(&mut h);
        }
        ClipboardPayload::RichText { text, html } => {
            1u8.hash(&mut h);
            text.hash(&mut h);
            html.hash(&mut h);
        }
        ClipboardPayload::Image {
            width,
            height,
            rgba,
        } => {
            return image_payload_hash(*width, *height, rgba);
        }
        ClipboardPayload::Files(paths) => {
            3u8.hash(&mut h);
            paths.hash(&mut h);
        }
        ClipboardPayload::FileBytes {
            name,
            mime_type,
            data,
        } => {
            4u8.hash(&mut h);
            name.hash(&mut h);
            mime_type.hash(&mut h);
            data.hash(&mut h);
        }
        ClipboardPayload::FilePath {
            path,
            name,
            mime_type,
        } => {
            5u8.hash(&mut h);
            path.hash(&mut h);
            name.hash(&mut h);
            mime_type.hash(&mut h);
        }
    }
    h.finish()
}

fn encode_png_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|v| v.checked_mul(4))
        .ok_or("image dimensions overflow")?;
    if width == 0 || height == 0 || rgba.len() != expected {
        return Err("invalid RGBA image data".into());
    }

    let mut encoded = Vec::new();
    let mut encoder = png::Encoder::new(&mut encoded, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    // This runs on the manager loop before the prompt is shown, so favour
    // speed over size.
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder
        .write_header()
        .map_err(|e| format!("PNG header encode failed: {e}"))?;
    writer
        .write_image_data(rgba)
        .map_err(|e| format!("PNG image encode failed: {e}"))?;
    drop(writer);
    Ok(encoded)
}

fn decode_png_rgba(path: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    let encoded = fs::read(path).map_err(|e| format!("Could not read stored image: {e}"))?;

    let decoder = png::Decoder::new(std::io::Cursor::new(encoded));

    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("PNG header decode failed: {e}"))?;

    let width = reader.info().width;
    let height = reader.info().height;

    if width == 0 || height == 0 {
        return Err("Invalid image dimensions".into());
    }

    if reader.output_color_type() != (png::ColorType::Rgba, png::BitDepth::Eight) {
        return Err("Stored image is not RGBA8".into());
    }

    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|v| v.checked_mul(4))
        .ok_or("Image dimensions overflow")?;

    if expected > MAX_IMAGE_BYTES {
        return Err("Stored image exceeds the inline image limit".into());
    }

    let output_size = reader
        .output_buffer_size()
        .ok_or("Decoded image size overflow")?;

    if output_size != expected {
        return Err("Unexpected decoded image size".into());
    }

    let mut rgba = vec![0; output_size];

    let frame = reader
        .next_frame(&mut rgba)
        .map_err(|e| format!("PNG image decode failed: {e}"))?;

    if frame.buffer_size() != expected {
        return Err("Decoded image data is incomplete".into());
    }

    rgba.truncate(frame.buffer_size());

    Ok((width, height, rgba))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
fn mime_from_name(name: &str) -> String {
    match std::path::Path::new(name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "pdf" => "application/pdf",
        "txt" => "text/plain",
        "html" | "htm" => "text/html",
        _ => "application/octet-stream",
    }
    .to_string()
}

/// Best-effort extension for a small set of MIME types clipx commonly
/// transfers. Returns `None` for anything unrecognized rather than
/// guessing — an unrecognized mime type leaves the name untouched.
fn ext_from_mime(mime_type: &str) -> Option<&'static str> {
    match mime_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "image/png" => Some("png"),
        "image/jpeg" => Some("jpg"),
        "image/gif" => Some("gif"),
        "image/webp" => Some("webp"),
        "image/bmp" => Some("bmp"),
        "image/heic" => Some("heic"),
        "application/pdf" => Some("pdf"),
        "text/plain" => Some("txt"),
        "text/html" => Some("html"),
        "application/zip" => Some("zip"),
        "application/json" => Some("json"),
        _ => None,
    }
}

/// Appends the extension implied by `mime_type` when `name` has no
/// extension at all. Never touches a name that already carries *any*
/// extension — even one that doesn't match `mime_type` — so this can never
/// produce a doubled extension like "image.png.png": a name is either
/// missing one or it isn't, and we only act on the former.
pub(crate) fn ensure_file_extension(name: &str, mime_type: &str) -> String {
    let has_extension = std::path::Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| !e.is_empty());
    if has_extension {
        return name.to_string();
    }
    match ext_from_mime(mime_type) {
        Some(ext) => format!("{name}.{ext}"),
        None => name.to_string(),
    }
}

fn format_size(size: u64) -> String {
    if size >= 1 << 30 {
        format!("{:.1} GB", size as f64 / (1 << 30) as f64)
    } else if size >= 1 << 20 {
        format!("{:.1} MB", size as f64 / (1 << 20) as f64)
    } else if size >= 1 << 10 {
        format!("{:.0} KB", size as f64 / (1 << 10) as f64)
    } else {
        format!("{size} B")
    }
}

fn read_full(r: &mut fs::File, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        let k = r.read(&mut buf[n..])?;
        if k == 0 {
            break;
        }
        n += k;
    }
    Ok(n)
}

/// Streamed byte comparison; stops at the first difference.
fn files_equal(a: &Path, b: &Path) -> std::io::Result<bool> {
    let mut fa = fs::File::open(a)?;
    let mut fb = fs::File::open(b)?;
    if fa.metadata()?.len() != fb.metadata()?.len() {
        return Ok(false);
    }
    let mut ba = vec![0u8; 256 * 1024];
    let mut bb = vec![0u8; 256 * 1024];
    loop {
        let na = read_full(&mut fa, &mut ba)?;
        let nb = read_full(&mut fb, &mut bb)?;
        if na != nb || ba[..na] != bb[..nb] {
            return Ok(false);
        }
        if na == 0 {
            return Ok(true);
        }
    }
}

fn image_payload_hash(width: u32, height: u32, rgba: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();

    2u8.hash(&mut h);
    width.hash(&mut h);
    height.hash(&mut h);
    rgba.hash(&mut h);

    h.finish()
}

/// Whether hard links work inside `dir`. Android's SELinux policy denies them for app
/// processes (EACCES), so on those devices dedup can never succeed and the byte-compare
/// in find_identical_offer would be wasted work. Probed once per process.
fn hard_links_supported(dir: &Path) -> bool {
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    *SUPPORTED.get_or_init(|| {
        let a = dir.join(".linkprobe-a");
        let b = dir.join(".linkprobe-b");
        let _ = fs::remove_file(&a);
        let _ = fs::remove_file(&b);
        let ok = fs::write(&a, b"x").is_ok() && fs::hard_link(&a, &b).is_ok();
        let _ = fs::remove_file(&a);
        let _ = fs::remove_file(&b);
        tracing::debug!(supported = ok, "hard link probe");
        ok
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("clipx-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_manifest(files_dir: &Path, id: &str, size: u64, expires_at_ms: u64) {
        let manifest = FileOfferManifest {
            name: "x".into(),
            mime_type: "application/octet-stream".into(),
            size,
            expires_at_ms,
        };
        fs::write(
            files_dir.join(format!("{id}.meta")),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn copies_and_keeps_the_source_when_not_owned() {
        let dir = temp_dir();
        let src = dir.join("src.bin");
        fs::write(&src, b"hello").unwrap();
        let dst = dir.join("dst");
        let how = stage_blob(&dir, &src, &dst, 5, false).unwrap();
        assert_eq!(how, StageHow::Copied);
        assert_eq!(fs::read(&dst).unwrap(), b"hello");
        assert!(src.exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn moves_the_source_when_owned() {
        let dir = temp_dir();
        let src = dir.join("src.bin");
        fs::write(&src, b"hello").unwrap();
        let dst = dir.join("dst");
        let how = stage_blob(&dir, &src, &dst, 5, true).unwrap();
        assert_eq!(how, StageHow::Moved);
        assert_eq!(fs::read(&dst).unwrap(), b"hello");
        assert!(!src.exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn identical_live_blob_is_linked_and_owned_source_is_left_alone() {
        let dir = temp_dir();
        fs::write(dir.join("first"), b"same bytes").unwrap();
        write_manifest(&dir, "first", 10, now_ms() + 60_000);
        let src = dir.join("src.bin");
        fs::write(&src, b"same bytes").unwrap();
        let dst = dir.join("second");
        let how = stage_blob(&dir, &src, &dst, 10, true).unwrap();
        assert_eq!(how, StageHow::Linked);
        assert_eq!(fs::read(&dst).unwrap(), b"same bytes");
        assert!(src.exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn expired_or_different_blobs_are_not_reused() {
        let dir = temp_dir();
        fs::write(dir.join("old"), b"same bytes").unwrap();
        write_manifest(&dir, "old", 10, now_ms().saturating_sub(1));
        fs::write(dir.join("other"), b"other byte").unwrap();
        write_manifest(&dir, "other", 10, now_ms() + 60_000);
        let src = dir.join("src.bin");
        fs::write(&src, b"same bytes").unwrap();
        assert_eq!(find_identical_offer(&dir, &src, 10), None);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn prepare_leaves_a_part_file_and_reports_the_staged_size() {
        let dir = temp_dir();
        let src = dir.join("src.bin");
        fs::write(&src, b"hello world").unwrap();
        let part = dir.join("abc.part");
        let size = prepare_staged_blob(&dir, &src, &part, false).unwrap();
        assert_eq!(size, 11);
        assert_eq!(fs::read(&part).unwrap(), b"hello world");
        assert!(src.exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn prepare_rejects_directories_and_missing_files_without_leftovers() {
        let dir = temp_dir();
        let part = dir.join("abc.part");
        assert!(prepare_staged_blob(&dir, &dir, &part, false).is_err());
        assert!(prepare_staged_blob(&dir, &dir.join("nope"), &part, false).is_err());
        assert!(!part.exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn sweep_keeps_in_flight_part_files_and_removes_orphans() {
        let dir = temp_dir();
        fs::write(dir.join("busy.part"), b"half").unwrap();
        fs::write(dir.join("orphan.part"), b"half").unwrap();
        let mut in_flight = std::collections::HashSet::new();
        in_flight.insert("busy".to_string());
        cleanup_staging_dir(&dir, &in_flight);
        assert!(dir.join("busy.part").exists());
        assert!(!dir.join("orphan.part").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn sweep_removes_expired_offers_and_keeps_live_ones() {
        let dir = temp_dir();
        fs::write(dir.join("old"), b"x").unwrap();
        write_manifest(&dir, "old", 1, now_ms().saturating_sub(1));
        fs::write(dir.join("live"), b"x").unwrap();
        write_manifest(&dir, "live", 1, now_ms() + 60_000);
        cleanup_staging_dir(&dir, &std::collections::HashSet::new());
        assert!(!dir.join("old").exists());
        assert!(!dir.join("old.meta").exists());
        assert!(dir.join("live").exists());
        assert!(dir.join("live.meta").exists());
        let _ = fs::remove_dir_all(dir);
    }

    // --- user-requested pause / cancel -------------------------------------

    #[derive(Clone)]
    struct QuietEngine;

    impl Engine for QuietEngine {
        fn ask_pair<'a>(
            &'a self,
            _: crate::notification::Prompt,
            _: std::time::Duration,
        ) -> crate::notification::platform::NotificationFuture<'a, crate::notification::PairDecision>
        {
            Box::pin(async { crate::notification::PairDecision::NoResponse })
        }
        fn ask_clipboard<'a>(
            &'a self,
            _: crate::notification::Prompt,
            _: std::time::Duration,
        ) -> crate::notification::platform::NotificationFuture<
            'a,
            crate::notification::IncomingClipboardDecision,
        > {
            Box::pin(async { crate::notification::IncomingClipboardDecision::Ignore })
        }
        fn notify_info<'a>(
            &'a self,
            _: &'a str,
            _: String,
        ) -> crate::notification::platform::NotificationFuture<'a, ()> {
            Box::pin(async {})
        }
    }

    struct NullSink;

    impl ClipboardSink for NullSink {
        fn write_text(&self, _: String) {}
        fn write_image(&self, _: u32, _: u32, _: Vec<u8>) {}
        fn save_file(&self, _: &str, _: &str, _: &[u8]) -> Result<String, String> {
            Err("unused".into())
        }
    }

    #[derive(Clone, Default)]
    struct RecordingSink(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

    impl ClipboardSink for RecordingSink {
        fn write_text(&self, content: String) {
            self.0.lock().unwrap().push(content);
        }
        fn write_image(&self, _: u32, _: u32, _: Vec<u8>) {}
        fn save_file(&self, _: &str, _: &str, _: &[u8]) -> Result<String, String> {
            Err("unused".into())
        }
    }

    #[test]
    fn opening_an_incoming_link_does_not_write_it_to_the_clipboard() {
        let dir = temp_dir();
        let sink = RecordingSink::default();
        let (out_tx, _out_rx) = mpsc::unbounded_channel();
        let (events_tx, _) = broadcast::channel(8);
        let mut manager = ClipboardManager::new(
            dir.join("history.json"),
            50,
            QuietEngine,
            sink.clone(),
            out_tx,
            events_tx,
        );

        manager.on_incoming_resolved(IncomingResolved {
            payload: IncomingPayload::Link("https://example.com".into()),
            source_device_name: "Android".into(),
            source_device_id: "android-id".into(),
            entry_id: "link-entry".into(),
            decision: IncomingClipboardDecision::Open,
        });

        assert!(sink.0.lock().unwrap().is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    fn manager_with_file_entry() -> (
        ClipboardManager<QuietEngine, NullSink>,
        mpsc::UnboundedReceiver<ClipboardOutbound>,
        PathBuf,
    ) {
        let dir = temp_dir();
        let (out_tx, out_rx) = mpsc::unbounded_channel();
        let (events_tx, _) = broadcast::channel(8);
        let mut mgr = ClipboardManager::new(
            dir.join("history.json"),
            50,
            QuietEngine,
            NullSink,
            out_tx,
            events_tx,
        );
        mgr.store.add(ClipItem {
            id: "entry-1".into(),
            content: "movie.mp4".into(),
            source_device: "Phone".into(),
            source_device_id: "dev-a".into(),
            received_at_ms: now_ms(),
            kind: ClipKind::File,
            html: None,
            file_id: Some("file-1".into()),
            file_name: Some("movie.mp4".into()),
            mime_type: Some("video/mp4".into()),
            file_size: 4096,
            file_expires_at_ms: now_ms() + 3_600_000,
            file_downloaded: false,
            local_file_path: None,
            image_path: None,
        });
        (mgr, out_rx, dir)
    }

    #[test]
    fn resuming_by_file_id_requests_with_the_canonical_entry_id() {
        let (mut mgr, mut out_rx, dir) = manager_with_file_entry();
        assert_eq!(mgr.start_download("file-1"), "download requested");
        match out_rx.try_recv() {
            Ok(ClipboardOutbound::FileRequest {
                entry_id, file_id, ..
            }) => {
                assert_eq!(entry_id, "entry-1");
                assert_eq!(file_id, "file-1");
            }
            other => panic!("expected FileRequest, got {other:?}"),
        }
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn png_rgba_round_trip() {
        let dir = std::env::temp_dir().join(format!("clipx-image-test-{}", uuid::Uuid::new_v4()));

        fs::create_dir_all(&dir).unwrap();

        let path = dir.join("image.png");

        let original = vec![255, 0, 0, 255, 0, 255, 0, 255];

        let encoded = encode_png_rgba(2, 1, &original).unwrap();
        fs::write(&path, encoded).unwrap();

        let (width, height, decoded) = decode_png_rgba(&path).unwrap();

        assert_eq!(width, 2);
        assert_eq!(height, 1);
        assert_eq!(decoded, original);

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn history_image_cleanup_keeps_referenced_images_and_removes_orphans() {
        let dir = temp_dir();

        let kept_image = dir.join("kept-entry.png");
        let orphan_image = dir.join("orphan-entry.png");
        let unrelated_file = dir.join("notes.txt");

        fs::write(&kept_image, b"keep").unwrap();
        fs::write(&orphan_image, b"remove").unwrap();
        fs::write(&unrelated_file, b"untouched").unwrap();

        let mut history = VecDeque::new();

        history.push_back(ClipItem {
            id: "kept-entry".into(),
            content: "Image clipboard content".into(),
            source_device: "Phone".into(),
            source_device_id: "phone-id".into(),
            received_at_ms: now_ms(),
            kind: ClipKind::Image,
            html: None,
            file_id: None,
            file_name: Some("clipx-image.png".into()),
            mime_type: Some("image/png".into()),
            file_size: 4,
            file_expires_at_ms: 0,
            file_downloaded: false,
            local_file_path: None,
            image_path: Some(kept_image.to_string_lossy().into_owned()),
        });

        cleanup_orphaned_history_images(&dir, &history);

        assert!(kept_image.exists());
        assert!(!orphan_image.exists());
        assert!(unrelated_file.exists());

        let _ = fs::remove_dir_all(dir);
    }
}
