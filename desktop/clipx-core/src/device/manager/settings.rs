//! Settings requests, the one-off actions behind the settings screen, and the
//! download queue that enforces `max_concurrent_downloads`.

use super::*;
use crate::device::config;
use std::path::Path;

/// What a UI gets back from reading or changing settings.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SettingsReply {
    pub settings: crate::device::settings::Settings,
    pub restart_required: bool,
}

/// Things that are done, not stored. All UIs run them by name, so a new one
/// needs no protocol or FFI change.
#[derive(Debug, Clone, Default)]
pub struct ActionReply {
    pub ok: bool,
    pub message: String,
    /// The host app must restart the core for this to take effect.
    pub restart_required: bool,
    /// JSON result for actions that report something, otherwise empty.
    pub data_json: String,
}

impl ActionReply {
    fn done(message: &str) -> Self {
        Self {
            ok: true,
            message: message.into(),
            ..Self::default()
        }
    }

    fn failed(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            ..Self::default()
        }
    }
}

pub(super) struct QueuedDownload {
    device_id: String,
    file_id: String,
    entry_id: String,
    file_name: String,
    total_size: u64,
    offer_expires_at_ms: u64,
}

fn size_of(path: &Path) -> u64 {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => std::fs::read_dir(path)
            .map(|entries| entries.flatten().map(|e| size_of(&e.path())).sum())
            .unwrap_or(0),
        Ok(meta) => meta.len(),
        Err(_) => 0,
    }
}

impl<E: Engine + Clone + 'static> DeviceManager<E> {
    pub fn with_settings(mut self, settings: SettingsStore) -> Self {
        self.settings = settings;
        self
    }

    pub(super) fn settings_reply(&self) -> SettingsReply {
        SettingsReply {
            settings: self.settings.get(),
            restart_required: self.settings.restart_required(),
        }
    }

    pub(super) async fn run_action(&mut self, action: &str) -> ActionReply {
        tracing::info!(%action, "settings action requested");
        match action {
            "clear_history" => {
                let (reply_to, reply) = tokio::sync::oneshot::channel();
                let _ = self
                    .clipboard_tx
                    .send(ClipboardCommand::ClearHistory { reply_to });
                match reply.await {
                    Ok(()) => ActionReply::done("Clipboard history cleared"),
                    Err(_) => ActionReply::failed("The core is stopping"),
                }
            }
            "forget_all_devices" => {
                let ids: Vec<String> = self.trusted.list().map(|d| d.id.clone()).collect();
                for id in ids {
                    if self.connected.contains_key(&id) {
                        let _ = self.handle_disconnect(&id).await;
                    }
                    self.trusted.revoke(&id);
                }
                self.notify_devices_changed();
                ActionReply::done("All paired devices were forgotten")
            }
            "clear_transfer_data" => self.clear_transfer_data().await,
            // Only marked here: the running core keeps using the old identity
            // until it restarts, and the next start does the removal.
            "reset_identity" => match std::fs::write(config::identity_reset_marker_path(), b"") {
                Ok(()) => ActionReply {
                    restart_required: true,
                    ..ActionReply::done("Identity will be reset when Clipx restarts")
                },
                Err(error) => ActionReply::failed(format!("Could not reset identity: {error}")),
            },
            "storage_usage" => {
                let history = config::clipboard_history_path();
                let images = history.with_file_name("clipboard-images");
                let offers = config::transfer_dir().join("clipboard-files");
                let data = serde_json::json!({
                    "history_bytes": size_of(&history) + size_of(&images),
                    "offers_bytes": size_of(&offers),
                    "incoming_bytes": size_of(&self.incoming_files_dir),
                    "logs_bytes": size_of(&crate::logging::log_directory()),
                });
                ActionReply {
                    data_json: data.to_string(),
                    ..ActionReply::done("")
                }
            }
            "clear_logs" => match crate::logging::clear_log_files() {
                Ok(()) => ActionReply::done("Logs cleared"),
                Err(error) => ActionReply::failed(format!("Could not clear logs: {error}")),
            },
            other => ActionReply::failed(format!("Unknown action: {other}")),
        }
    }

    /// Stops every transfer, then removes pending offers and partial downloads.
    async fn clear_transfer_data(&mut self) -> ActionReply {
        let mut file_ids: Vec<String> = self.pending_downloads.keys().cloned().collect();
        file_ids.extend(self.upload_sessions.keys().map(|(_, f)| f.clone()));
        file_ids.extend(self.download_queue.iter().map(|q| q.file_id.clone()));
        file_ids.extend(self.paused_downloads().into_iter().map(|s| s.file_id));
        file_ids.sort();
        file_ids.dedup();
        for file_id in file_ids {
            let _ = self.control_transfer(&file_id, None, TransferAction::Cancel);
        }
        self.held_uploads.clear();
        self.resume_candidates.clear();
        if let Ok(entries) = std::fs::read_dir(&self.incoming_files_dir) {
            for path in entries.flatten().map(|e| e.path()) {
                // Cancel markers stop a transfer from coming back.
                if path.extension().is_none_or(|x| x != "cancelled") {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
        let (reply_to, reply) = tokio::sync::oneshot::channel();
        let _ = self
            .clipboard_tx
            .send(ClipboardCommand::ClearTransferData { reply_to });
        match reply.await {
            Ok(()) => ActionReply::done("Temporary transfer data cleared"),
            Err(_) => ActionReply::failed("The core is stopping"),
        }
    }

    /// Downloads holding a slot. One the stall watchdog gave up on holds none.
    fn active_downloads(&self) -> usize {
        self.pending_downloads
            .values()
            .filter(|p| !p.received_complete && p.stall_retries <= DOWNLOAD_MAX_STALL_RETRIES)
            .count()
    }

    /// Queues the download when every slot is taken. Returns true if it did.
    pub(super) fn queue_if_busy(
        &mut self,
        device_id: &str,
        file_id: &str,
        entry_id: &str,
        file_name: &str,
        total_size: u64,
        offer_expires_at_ms: u64,
    ) -> bool {
        if self.active_downloads() < self.settings.get().max_concurrent_downloads as usize {
            return false;
        }
        if !self.download_queue.iter().any(|q| q.file_id == file_id) {
            self.download_queue.push_back(QueuedDownload {
                device_id: device_id.into(),
                file_id: file_id.into(),
                entry_id: entry_id.into(),
                file_name: file_name.into(),
                total_size,
                offer_expires_at_ms,
            });
            self.notify_transfer(
                device_id,
                entry_id,
                file_id,
                file_name,
                "download",
                0,
                total_size,
                "requesting",
                "Waiting for other downloads to finish",
            );
        }
        true
    }

    /// Starts waiting downloads while there is room.
    pub(super) fn pump_download_queue(&mut self) {
        while !self.download_queue.is_empty()
            && self.active_downloads() < self.settings.get().max_concurrent_downloads as usize
        {
            let Some(next) = self.download_queue.pop_front() else {
                break;
            };
            if !self.connected.contains_key(&next.device_id) {
                self.release_queued(&next, "failed", "Device is not connected");
                continue;
            }
            self.start_or_resume_download(
                next.device_id,
                next.file_id,
                next.entry_id,
                next.file_name,
                next.total_size,
                next.offer_expires_at_ms,
            );
        }
    }

    fn release_queued(&mut self, queued: &QueuedDownload, state: &str, message: &str) {
        let _ = self
            .clipboard_tx
            .send(ClipboardCommand::FileDownloadReleased {
                file_id: queued.file_id.clone(),
            });
        self.notify_transfer(
            &queued.device_id,
            &queued.entry_id,
            &queued.file_id,
            &queued.file_name,
            "download",
            0,
            queued.total_size,
            state,
            message.to_string(),
        );
    }

    /// Drops a download that is still waiting. Returns true if there was one.
    pub(super) fn cancel_queued(&mut self, file_id: &str) -> bool {
        let Some(index) = self
            .download_queue
            .iter()
            .position(|q| q.file_id == file_id)
        else {
            return false;
        };
        if let Some(queued) = self.download_queue.remove(index) {
            self.release_queued(&queued, "cancelled", "Cancelled");
        }
        true
    }

    pub(super) fn queued_snapshots(&self) -> Vec<TransferSnapshot> {
        self.download_queue
            .iter()
            .map(|q| TransferSnapshot {
                device_id: q.device_id.clone(),
                device_name: self.peer_name(&q.device_id),
                entry_id: q.entry_id.clone(),
                file_id: q.file_id.clone(),
                file_name: q.file_name.clone(),
                direction: "download".into(),
                done: 0,
                total: q.total_size,
                state: "requesting".into(),
                can_pause: false,
            })
            .collect()
    }
}
