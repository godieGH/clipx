use super::*;

/// The wire content for a link. A peer that advertised `CapabilityLinkContent`
/// gets the `Link` variant; an older peer would silently drop the unknown
/// variant, so it gets the same URL as plain text.
fn link_content(url: &str, peer_supports_link: bool) -> clipboard_message::Content {
    if peer_supports_link {
        clipboard_message::Content::Link(url.to_string())
    } else {
        clipboard_message::Content::Text(url.to_string())
    }
}

/// What to do with a `Link` received from a peer. The sender is not trusted to
/// have validated it: anything that is not a plain http(s) link is kept as
/// ordinary text, which is only ever copied, never opened. `None` means it is
/// too large to keep at all.
fn incoming_link_payload(url: String) -> Option<crate::clipboard::manager::IncomingPayload> {
    use crate::clipboard::manager::IncomingPayload;
    match crate::clipboard::link::normalize_link(&url) {
        Ok(link) => Some(IncomingPayload::Link(link)),
        Err(_) if url.len() <= MAX_CLIPBOARD_TEXT_BYTES => Some(IncomingPayload::Text(url)),
        Err(_) => None,
    }
}

impl<E: Engine + Clone + 'static> DeviceManager<E> {
    /// Whether auto-send may send this kind of content to `device_id`.
    fn auto_send_allows(&self, device_id: &str, kind_bit: u32) -> bool {
        self.trusted
            .get(device_id)
            .is_some_and(|d| d.auto_send && d.send_kinds & kind_bit != 0)
    }

    /// Dispatches clipboard payloads to every currently connected, trusted peer.
    /// Items with `SendOrigin::Auto` only go to peers whose auto-send setting
    /// is on and allows this kind of content. A manual send goes to its
    /// targets, or to every connected peer when it names none.
    pub(super) fn broadcast_clipboard(
        &self,
        payload: ClipboardPayload,
        file_offer: Option<proto::FileOffer>,
        origin: SendOrigin,
    ) {
        use crate::device::types::{SEND_FILE, SEND_IMAGE, SEND_LINK, SEND_TEXT};
        if self.connected.is_empty() {
            return;
        }
        let kind_bit = match &payload {
            ClipboardPayload::Text(_) | ClipboardPayload::RichText { .. } => SEND_TEXT,
            ClipboardPayload::Link(_) => SEND_LINK,
            ClipboardPayload::Image { .. } => SEND_IMAGE,
            ClipboardPayload::Files(_)
            | ClipboardPayload::FileBytes { .. }
            | ClipboardPayload::FilePath { .. } => SEND_FILE,
        };
        let ids: Vec<String> = self.connected.keys().cloned().collect();
        for device_id in ids {
            match &origin {
                SendOrigin::Auto => {
                    if !self.auto_send_allows(&device_id, kind_bit) {
                        tracing::trace!(%device_id, kind_bit, "auto-send skipped for this device");
                        continue;
                    }
                }
                SendOrigin::Manual { targets } => {
                    if !targets.is_empty() && !targets.contains(&device_id) {
                        continue;
                    }
                }
            }
            let content = match (&payload, file_offer.as_ref()) {
                (ClipboardPayload::Text(text), _) => {
                    Some(clipboard_message::Content::Text(text.clone()))
                }
                (ClipboardPayload::Link(url), _) => {
                    Some(link_content(url, self.peer_supports_link(&device_id)))
                }
                (ClipboardPayload::RichText { text, html }, _) => {
                    Some(clipboard_message::Content::RichText(proto::RichText {
                        text: text.clone(),
                        html: html.clone(),
                    }))
                }
                (
                    ClipboardPayload::Image {
                        width,
                        height,
                        rgba,
                    },
                    _,
                ) => Some(clipboard_message::Content::Image(proto::ImageContent {
                    width: *width,
                    height: *height,
                    rgba: rgba.clone(),
                })),
                (ClipboardPayload::Files(_), Some(file))
                | (ClipboardPayload::FileBytes { .. }, Some(file))
                | (ClipboardPayload::FilePath { .. }, Some(file)) => {
                    Some(clipboard_message::Content::FileOffer(file.clone()))
                }
                (ClipboardPayload::Files(_), None)
                | (ClipboardPayload::FileBytes { .. }, None)
                | (ClipboardPayload::FilePath { .. }, None) => None,
            };
            if let Some(content) = content {
                self.send_peer(
                    &device_id,
                    Body::Clipboard(proto::ClipboardMessage {
                        content: Some(content),
                    }),
                );
            }
        }
    }

    /// Whether this peer advertised link content in its hello. Older builds do
    /// not, and are sent links as plain text.
    pub(super) fn peer_supports_link(&self, device_id: &str) -> bool {
        self.effective_versions
            .get(device_id)
            .is_some_and(|(_, caps)| {
                caps.contains(&(proto::PeerCapabilities::CapabilityLinkContent as i32))
            })
    }

    pub(super) fn handle_clipboard_outbound(
        &mut self,
        outbound: ClipboardOutbound,
        _clipboard_tx: &mpsc::UnboundedSender<ClipboardCommand>,
    ) {
        match outbound {
            ClipboardOutbound::Payload(payload, origin) => {
                self.broadcast_clipboard(payload, None, origin)
            }
            ClipboardOutbound::FileOffer {
                origin,
                file_id,
                name,
                mime_type,
                size,
                expires_at_ms,
            } => {
                self.broadcast_clipboard(
                    ClipboardPayload::FileBytes {
                        name: name.clone(),
                        mime_type: mime_type.clone(),
                        data: Vec::new(),
                    },
                    Some(proto::FileOffer {
                        file_id,
                        name,
                        mime_type,
                        size,
                        expires_at_ms,
                    }),
                    origin,
                );
            }
            ClipboardOutbound::FileRequest {
                device_id,
                file_id,
                entry_id,
                file_name,
                total_size,
                offer_expires_at_ms,
            } => {
                if self.pending_downloads.contains_key(&file_id) {
                    tracing::debug!(%file_id, "ignoring duplicate file download request");
                    return;
                }
                if !self.connected.contains_key(&device_id) {
                    tracing::warn!(
                        %file_id,
                        %device_id,
                        %file_name,
                        "file download failed: device is not connected"
                    );
                    let _ = self
                        .clipboard_tx
                        .send(ClipboardCommand::FileDownloadReleased {
                            file_id: file_id.clone(),
                        });
                    self.notify_transfer(
                        &device_id,
                        &entry_id,
                        &file_id,
                        &file_name,
                        "download",
                        0,
                        total_size,
                        "failed",
                        "Device is not connected",
                    );
                    return;
                }
                // Continues from a kept partial download (paused or
                // interrupted) when one is still valid, else starts at 0.
                self.start_or_resume_download(
                    device_id,
                    file_id,
                    entry_id,
                    file_name,
                    total_size,
                    offer_expires_at_ms,
                );
            }
            ClipboardOutbound::FileDownloadFinished { file_id } => {
                self.pending_downloads.remove(&file_id);
            }
            ClipboardOutbound::FileTransferCancel { device_id, file_id } => {
                self.cancel_local_transfer(&file_id);
                self.send_peer(
                    &device_id,
                    Body::FileTransferCancel(proto::FileTransferCancel {
                        file_id,
                        pause: false,
                    }),
                );
            }
            ClipboardOutbound::FileStream {
                device_id,
                file_id,
                file_name,
                path,
                total_size,
                start_offset,
            } => self.stream_file_to_peer(
                device_id,
                file_id,
                file_name,
                path,
                total_size,
                start_offset,
            ),
        }
    }

    /// Hands a trusted peer's non-file clipboard content to ClipboardManager.
    pub(super) fn on_clipboard_message(&mut self, device_id: String, msg: proto::ClipboardMessage) {
        if !self.trusted.is_trusted(&device_id) {
            tracing::warn!("dropping clipboard content from untrusted device {device_id}");
            return;
        }
        let Some(content) = msg.content else {
            return;
        };
        let payload = match content {
            clipboard_message::Content::Text(text) => {
                if text.len() > MAX_CLIPBOARD_TEXT_BYTES {
                    self.notify_info(
                        "Clipboard too large",
                        "Received text is larger than 4 MiB. Send it as a file instead.",
                    );
                    return;
                }
                crate::clipboard::manager::IncomingPayload::Text(text)
            }
            // The sender is not trusted to have validated the link; see
            // `incoming_link_payload`.
            clipboard_message::Content::Link(url) => match incoming_link_payload(url) {
                Some(payload) => payload,
                None => {
                    self.notify_info(
                        "Clipboard too large",
                        "Received text is larger than 4 MiB. Send it as a file instead.",
                    );
                    return;
                }
            },
            clipboard_message::Content::RichText(value) => {
                if value.text.len() > MAX_CLIPBOARD_TEXT_BYTES
                    || value.text.len().saturating_add(value.html.len()) > MAX_RICH_TEXT_BYTES
                {
                    self.notify_info("Clipboard too large", "Received rich text exceeds the clipboard limit. Send it as a file instead.");
                    return;
                }
                crate::clipboard::manager::IncomingPayload::RichText {
                    text: value.text,
                    html: value.html,
                }
            }
            clipboard_message::Content::Image(value) => {
                let expected = (value.width as usize)
                    .checked_mul(value.height as usize)
                    .and_then(|v| v.checked_mul(4));
                if expected != Some(value.rgba.len())
                    || value.width == 0
                    || value.height == 0
                    || value.rgba.len() > MAX_IMAGE_BYTES
                {
                    tracing::warn!("rejecting invalid clipboard image from {device_id}");
                    return;
                }
                crate::clipboard::manager::IncomingPayload::Image {
                    width: value.width,
                    height: value.height,
                    rgba: value.rgba,
                }
            }
            clipboard_message::Content::FileOffer(mut file) => {
                // The sender's own name can arrive with no extension at all
                // (this is common for the "clipboard image sent as a file"
                // path, since neither platform's picker guarantees one).
                // Fix it up once, here, so every downstream consumer — the
                // saved filename on disk, the notification title, the
                // history entry — sees a name that actually looks like what
                // it is instead of showing up as an unrecognized file.
                file.name =
                    crate::clipboard::manager::ensure_file_extension(&file.name, &file.mime_type);
                crate::clipboard::manager::IncomingPayload::FileOffer { file }
            }
        };
        let device_name = self
            .trusted
            .get(&device_id)
            .map(|d| d.name.clone())
            .unwrap_or_else(|| device_id.clone());
        let _ = self.clipboard_tx.send(ClipboardCommand::IncomingRemote {
            payload,
            source_device_name: device_name,
            source_device_id: device_id,
        });
    }
}

#[cfg(test)]
mod link_tests {
    use super::*;
    use crate::clipboard::manager::IncomingPayload;

    #[test]
    fn a_peer_with_link_support_gets_the_link_variant() {
        assert_eq!(
            link_content("https://example.com/a", true),
            clipboard_message::Content::Link("https://example.com/a".into())
        );
    }

    #[test]
    fn a_peer_without_link_support_gets_the_same_url_as_text() {
        assert_eq!(
            link_content("https://example.com/a", false),
            clipboard_message::Content::Text("https://example.com/a".into())
        );
    }

    #[test]
    fn a_valid_incoming_link_is_normalized() {
        match incoming_link_payload("example.com/x".into()) {
            Some(IncomingPayload::Link(link)) => assert_eq!(link, "https://example.com/x"),
            _ => panic!("expected a link"),
        }
    }

    #[test]
    fn an_unsafe_incoming_link_is_kept_as_text_and_never_becomes_a_link() {
        for bad in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "intent://scan/#Intent;end",
            "https://google.com@evil.com",
            "https://user:pw@example.com",
        ] {
            match incoming_link_payload(bad.into()) {
                Some(IncomingPayload::Text(text)) => assert_eq!(text, bad),
                _ => panic!("{bad:?} must be kept as text"),
            }
        }
    }

    #[test]
    fn an_oversized_invalid_link_is_dropped() {
        assert!(incoming_link_payload("x".repeat(MAX_CLIPBOARD_TEXT_BYTES + 1)).is_none());
    }
}
