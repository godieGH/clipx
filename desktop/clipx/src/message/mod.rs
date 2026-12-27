use crate::clipx;

pub mod types {
    use serde::{Deserialize, Serialize};

    #[allow(non_snake_case)]
    #[derive(Debug, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct OwnIdentity {
        pub name: String,
        pub fingerprint: String,
        pub device_type: String,
        pub ws_port: u32,
        pub ip_address: String,
        /// Build version of the core that answered; empty from an older core.
        pub core_version: String,
        /// The core honors target devices on sends. False from an older core.
        pub supports_targeted_send: bool,
    }

    #[derive(Debug, Serialize, Deserialize, Clone)]
    #[serde(rename_all = "camelCase")]
    pub struct PairedDevice {
        pub fingerprint: String,
        pub name: String,
        pub device_type: String,
        pub connection: String,
        pub ip_address: String,
        pub ws_port: u32,
        pub auto_connect: bool,
        pub auto_send: bool,
        /// Bitmask: 1 text, 2 image, 4 file, 8 link.
        pub send_kinds: u32,
    }

    /// Auto-send settings now in effect for a device.
    #[derive(Debug, Serialize, Deserialize, Clone)]
    #[serde(rename_all = "camelCase")]
    pub struct SendPrefs {
        pub auto_send: bool,
        pub send_kinds: u32,
    }

    #[derive(Debug, Serialize, Deserialize, Clone)]
    #[serde(rename_all = "camelCase")]
    pub struct AvailableDevice {
        pub fingerprint: String,
        pub name: String,
        pub device_type: String,
    }

    #[derive(Debug, Serialize, Deserialize, Clone)]
    #[serde(rename_all = "camelCase")]
    pub struct ClipHistoryEntry {
        pub id: String,
        pub content: String,
        pub source_device: String,
        pub received_at: u64,
        pub kind: String,
        pub html: Option<String>,
        pub file_id: Option<String>,
        pub file_name: Option<String>,
        pub mime_type: Option<String>,
        pub file_size: u64,
        pub file_expires_at_ms: u64,
        pub file_downloaded: bool,
        pub local_file_path: Option<String>,
    }

    impl From<crate::clipx::ClipHistoryEntry> for ClipHistoryEntry {
        fn from(e: crate::clipx::ClipHistoryEntry) -> Self {
            Self {
                id: e.id,
                content: e.content,
                source_device: e.source_device_name,
                received_at: e.received_at_ms,
                kind: e.kind,
                html: if e.html.is_empty() {
                    None
                } else {
                    Some(e.html)
                },
                file_id: if e.file_id.is_empty() {
                    None
                } else {
                    Some(e.file_id)
                },
                file_name: if e.file_name.is_empty() {
                    None
                } else {
                    Some(e.file_name)
                },
                mime_type: if e.mime_type.is_empty() {
                    None
                } else {
                    Some(e.mime_type)
                },
                file_size: e.file_size,
                file_expires_at_ms: e.file_expires_at_ms,
                file_downloaded: e.file_downloaded,
                local_file_path: if e.local_file_path.is_empty() {
                    None
                } else {
                    Some(e.local_file_path)
                },
            }
        }
    }

    pub(super) fn device_type_str(t: i32) -> String {
        use crate::clipx::DeviceType::*;
        match crate::clipx::DeviceType::try_from(t).unwrap_or(Unspecified) {
            Unspecified => "unspecified",
            Windows => "windows",
            Android => "android",
            Linux => "linux",
            Macos => "macos",
            Ios => "ios",
        }
        .to_string()
    }

    pub(super) fn connection_str(c: i32) -> String {
        use crate::clipx::ConnectionState::*;
        match crate::clipx::ConnectionState::try_from(c).unwrap_or(Disconnected) {
            Disconnected => "disconnected",
            Connecting => "connecting",
            Connected => "connected",
            Unavailable => "unavailable",
        }
        .to_string()
    }

    impl From<crate::clipx::DeviceType> for String {
        fn from(t: crate::clipx::DeviceType) -> String {
            device_type_str(t as i32)
        }
    }

    impl From<crate::clipx::DeviceInfo> for PairedDevice {
        fn from(d: crate::clipx::DeviceInfo) -> Self {
            Self {
                fingerprint: d.id,
                name: d.name,
                device_type: device_type_str(d.device_type),
                connection: connection_str(d.connection),
                ip_address: d.address,
                ws_port: d.ws_port,
                auto_connect: d.auto_connect,
                auto_send: d.auto_send,
                send_kinds: d.send_kinds,
            }
        }
    }

    impl From<crate::clipx::DeviceInfo> for AvailableDevice {
        fn from(d: crate::clipx::DeviceInfo) -> Self {
            Self {
                fingerprint: d.id,
                name: d.name,
                device_type: device_type_str(d.device_type),
            }
        }
    }

    /// One usable local network link.
    #[derive(Debug, Serialize, Deserialize, Clone)]
    #[serde(rename_all = "camelCase")]
    pub struct GuidanceLink {
        pub name: String,
        /// `ethernet`, `wifi`, `wifi_direct` or `other`. `other` means the
        /// platform could not classify it, so no medium should be named.
        pub kind: String,
    }

    /// What the Core Controller observed about the network: independent facts
    /// the UI turns into whatever it shows. It says nothing about layout.
    #[derive(Serialize, Deserialize, Clone)]
    #[serde(rename_all = "camelCase")]
    pub struct NetworkGuidance {
        /// `unknown`, `on`, `off` or `unavailable`.
        pub wifi_radio: String,
        /// `idle`, `enabling`, `waiting`, `connected` or `notConnected`.
        pub wifi_flow: String,
        pub no_network: bool,
        pub quiet_network: bool,
        /// Joining a Wi-Fi network would replace the current connection.
        pub join_may_disconnect: bool,
        pub links: Vec<GuidanceLink>,
        pub can_enable_wifi: bool,
        pub can_start_group: bool,
        pub can_start_hotspot: bool,
        /// The hotspot can be asked for the 5 GHz band right now.
        pub can_choose_hotspot_band: bool,
        pub can_join_network: bool,
        /// The action in progress, or empty.
        pub busy: String,
        pub last_error: String,
        /// Clipx shares a network of its own.
        pub group_exists: bool,
        /// Its join details, for as long as `group_exists`.
        pub hosted_ssid: String,
        pub hosted_passphrase: String,
        /// This device can discover and connect Wi-Fi Direct peers.
        pub can_wifi_direct_p2p: bool,
        /// A Wi-Fi Direct search is running.
        pub p2p_active: bool,
    }

    // A derived Debug would put the shared network's password in the logs.
    impl std::fmt::Debug for NetworkGuidance {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("NetworkGuidance")
                .field("wifi_radio", &self.wifi_radio)
                .field("wifi_flow", &self.wifi_flow)
                .field("no_network", &self.no_network)
                .field("quiet_network", &self.quiet_network)
                .field("busy", &self.busy)
                .field("group_exists", &self.group_exists)
                .field("hosted_ssid", &self.hosted_ssid)
                .field("hosted_passphrase", &"<hidden>")
                .finish_non_exhaustive()
        }
    }

    impl From<crate::clipx::NetworkGuidanceResponse> for NetworkGuidance {
        fn from(r: crate::clipx::NetworkGuidanceResponse) -> Self {
            use crate::clipx::{WifiFlow, WifiRadio};
            let wifi_radio = match WifiRadio::try_from(r.wifi_radio) {
                Ok(WifiRadio::RadioOn) => "on",
                Ok(WifiRadio::RadioOff) => "off",
                Ok(WifiRadio::RadioUnavailable) => "unavailable",
                // Unknown, and any value a newer core adds.
                _ => "unknown",
            };
            let wifi_flow = match WifiFlow::try_from(r.wifi_flow) {
                Ok(WifiFlow::FlowEnabling) => "enabling",
                Ok(WifiFlow::FlowWaiting) => "waiting",
                Ok(WifiFlow::FlowConnected) => "connected",
                Ok(WifiFlow::FlowNotConnected) => "notConnected",
                _ => "idle",
            };
            Self {
                wifi_radio: wifi_radio.to_string(),
                wifi_flow: wifi_flow.to_string(),
                no_network: r.no_network,
                quiet_network: r.quiet_network,
                join_may_disconnect: r.join_may_disconnect,
                links: r
                    .links
                    .into_iter()
                    .map(|l| GuidanceLink {
                        name: l.name,
                        kind: l.kind,
                    })
                    .collect(),
                can_enable_wifi: r.can_enable_wifi,
                can_start_group: r.can_start_group,
                can_start_hotspot: r.can_start_hotspot,
                can_choose_hotspot_band: r.can_choose_hotspot_band,
                can_join_network: r.can_join_network,
                busy: r.busy,
                last_error: r.last_error,
                group_exists: r.group_exists,
                hosted_ssid: r.hosted_ssid,
                hosted_passphrase: r.hosted_passphrase,
                can_wifi_direct_p2p: r.can_wifi_direct_p2p,
                p2p_active: r.p2p_active,
            }
        }
    }
}

pub trait IpcCmdBridge {
    fn get_this_device_identity(
        &mut self,
    ) -> impl std::future::Future<Output = Result<types::OwnIdentity, String>> + Send;
    fn get_paired_devices(
        &mut self,
    ) -> impl std::future::Future<Output = Result<Vec<types::PairedDevice>, String>> + Send;
    fn get_available_devices(
        &mut self,
    ) -> impl std::future::Future<Output = Result<Vec<types::AvailableDevice>, String>> + Send;
    fn connect_device(
        &mut self,
        device_id: String,
    ) -> impl std::future::Future<Output = Result<String, String>> + Send;
    fn disconnect_device(
        &mut self,
        device_id: String,
    ) -> impl std::future::Future<Output = Result<String, String>> + Send;
    fn pair_device(
        &mut self,
        device_id: String,
    ) -> impl std::future::Future<Output = Result<String, String>> + Send;
    fn set_auto_connect(
        &mut self,
        device_id: String,
        auto_connect: bool,
    ) -> impl std::future::Future<Output = Result<bool, String>> + Send;
    fn set_send_prefs(
        &mut self,
        device_id: String,
        auto_send: Option<bool>,
        send_kinds: Option<u32>,
    ) -> impl std::future::Future<Output = Result<types::SendPrefs, String>> + Send;
    fn forget_device(
        &mut self,
        device_id: String,
    ) -> impl std::future::Future<Output = Result<String, String>> + Send;
    fn get_clipboard_history(
        &mut self,
        limit: Option<u32>,
    ) -> impl std::future::Future<Output = Result<Vec<types::ClipHistoryEntry>, String>> + Send;
    fn remove_clipboard_entry(
        &mut self,
        id: String,
    ) -> impl std::future::Future<Output = Result<bool, String>> + Send;
    fn clear_clipboard_history(
        &mut self,
    ) -> impl std::future::Future<Output = Result<(), String>> + Send;
    fn send_text(
        &mut self,
        content: String,
        targets: Vec<String>,
    ) -> impl std::future::Future<Output = Result<String, String>> + Send;
    /// Sends `content` as a link (the core validates it and falls back to
    /// plain text for peers that do not know links).
    fn send_link(
        &mut self,
        content: String,
        targets: Vec<String>,
    ) -> impl std::future::Future<Output = Result<String, String>> + Send;
    /// Opens a received link history entry in the system browser.
    fn open_clipboard_link(
        &mut self,
        id: String,
    ) -> impl std::future::Future<Output = Result<String, String>> + Send;
    fn send_rich_text(
        &mut self,
        text: String,
        html: String,
        targets: Vec<String>,
    ) -> impl std::future::Future<Output = Result<String, String>> + Send;
    fn send_image(
        &mut self,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        targets: Vec<String>,
    ) -> impl std::future::Future<Output = Result<String, String>> + Send;
    fn send_file(
        &mut self,
        name: String,
        mime_type: String,
        data: Vec<u8>,
        targets: Vec<String>,
    ) -> impl std::future::Future<Output = Result<String, String>> + Send;
    fn send_file_path(
        &mut self,
        name: String,
        mime_type: String,
        path: String,
        targets: Vec<String>,
    ) -> impl std::future::Future<Output = Result<String, String>> + Send;
    fn download_clipboard_file(
        &mut self,
        id: String,
    ) -> impl std::future::Future<Output = Result<String, String>> + Send;
    fn copy_clipboard_entry(
        &mut self,
        id: String,
    ) -> impl std::future::Future<Output = Result<String, String>> + Send;
    fn save_clipboard_image(
        &mut self,
        id: String,
    ) -> impl std::future::Future<Output = Result<String, String>> + Send;
    /// Asks the core to show its prompts (pairing, code confirmation, incoming
    /// files) in this UI instead of in the OS notification system. Returns how
    /// many prompts were already waiting; they follow as events. Attachment ends
    /// when the connection closes, and the core then uses its native engine again.
    fn attach_notification_center(
        &mut self,
    ) -> impl std::future::Future<Output = Result<u32, String>> + Send;
    /// Answers a prompt received as a `NotificationPrompt` event. `Err` carries
    /// why it could not be answered (already answered, expired, wrong kind of answer).
    fn resolve_prompt(
        &mut self,
        prompt_id: String,
        decision: clipx::resolve_prompt_request::Decision,
    ) -> impl std::future::Future<Output = Result<(), String>> + Send;
    /// Pause, resume or cancel one transfer. `device_id` narrows it to one device
    /// when the same offer goes to several. `Err` carries the reason when it is
    /// refused, such as a peer on an older build that cannot pause.
    fn control_transfer(
        &mut self,
        file_id: String,
        device_id: Option<String>,
        action: clipx::control_transfer_request::Action,
    ) -> impl std::future::Future<Output = Result<String, String>> + Send;
    fn list_transfers(
        &mut self,
    ) -> impl std::future::Future<Output = Result<Vec<clipx::TransferInfo>, String>> + Send;
    /// The network guidance the core currently has for the user.
    fn get_network_guidance(
        &mut self,
    ) -> impl std::future::Future<Output = Result<types::NetworkGuidance, String>> + Send;
    /// Asks the core to do something about the network on the user's behalf.
    /// `action` is `enable_wifi`, `start_group`, `start_hotspot`, `stop_group`
    /// or `join`. Returns
    /// once the core accepted or refused it; the outcome arrives as guidance.
    /// `five_ghz` only matters for `start_hotspot`: it asks for the 5 GHz band
    /// and is ignored unless the guidance says the band can be chosen.
    fn network_action(
        &mut self,
        action: String,
        ssid: Option<String>,
        passphrase: Option<String>,
        five_ghz: bool,
    ) -> impl std::future::Future<Output = Result<(), String>> + Send;
    /// Tells the core whether the user can currently see the UI.
    fn set_ui_visible(
        &mut self,
        visible: bool,
    ) -> impl std::future::Future<Output = Result<(), String>> + Send;
}

impl IpcCmdBridge for crate::ipc::non_blocking::Client {
    async fn get_this_device_identity(&mut self) -> Result<types::OwnIdentity, String> {
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::Identity(
                clipx::IdentityRequest {},
            )),
        };
        let res = self
            .send(req)
            .await
            .map_err(|e| format!("Failed to fetch device Identity: {}", e))?;
        match res.response {
            Some(clipx::ipc_response::Response::Identity(response)) => {
                let device_type = clipx::DeviceType::try_from(response.device_type)
                    .map_err(|e| format!("Failed to fetch device Identity: {}", e))?;
                Ok(types::OwnIdentity {
                    name: response.device_name,
                    fingerprint: response.device_id,
                    device_type: String::from(device_type),
                    ws_port: response.ws_port,
                    ip_address: response.ip_address,
                    core_version: response.core_version,
                    supports_targeted_send: response.supports_targeted_send,
                })
            }
            _ => Err("Failed to fetch device Identity: unexpected response variant".into()),
        }
    }

    async fn get_paired_devices(&mut self) -> Result<Vec<types::PairedDevice>, String> {
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::GetPaired(
                clipx::GetPairedRequest {},
            )),
        };
        let res = self
            .send(req)
            .await
            .map_err(|e| format!("Failed to fetch paired devices: {}", e))?;
        match res.response {
            Some(clipx::ipc_response::Response::GetPaired(r)) => Ok(r
                .devices
                .into_iter()
                .map(types::PairedDevice::from)
                .collect()),
            _ => Err("Failed to fetch paired devices: unexpected response variant".into()),
        }
    }

    async fn get_available_devices(&mut self) -> Result<Vec<types::AvailableDevice>, String> {
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::Seen(clipx::SeenRequest {
                mode: clipx::seen_request::Mode::Untrusted as i32,
            })),
        };
        let res = self
            .send(req)
            .await
            .map_err(|e| format!("Failed to fetch available devices: {}", e))?;
        match res.response {
            Some(clipx::ipc_response::Response::Seen(r)) => Ok(r
                .devices
                .into_iter()
                .map(types::AvailableDevice::from)
                .collect()),
            _ => Err("Failed to fetch available devices: unexpected response variant".into()),
        }
    }

    async fn connect_device(&mut self, device_id: String) -> Result<String, String> {
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::Connect(
                clipx::ConnectRequest { device_id },
            )),
        };
        let res = self
            .send(req)
            .await
            .map_err(|e| format!("Failed to connect device: {}", e))?;
        match res.response {
            Some(clipx::ipc_response::Response::Connect(r)) => Ok(r.message),
            _ => Err("Failed to connect device: unexpected response variant".into()),
        }
    }

    async fn disconnect_device(&mut self, device_id: String) -> Result<String, String> {
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::Disconnect(
                clipx::DisconnectRequest { device_id },
            )),
        };
        let res = self
            .send(req)
            .await
            .map_err(|e| format!("Failed to disconnect device: {}", e))?;
        match res.response {
            Some(clipx::ipc_response::Response::Disconnect(r)) => Ok(r.message),
            _ => Err("Failed to disconnect device: unexpected response variant".into()),
        }
    }

    async fn pair_device(&mut self, device_id: String) -> Result<String, String> {
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::Pair(clipx::PairRequest {
                device_id,
            })),
        };
        let res = self
            .send(req)
            .await
            .map_err(|e| format!("Failed to pair device: {}", e))?;
        match res.response {
            Some(clipx::ipc_response::Response::Pair(r)) => Ok(r.message),
            _ => Err("Failed to pair device: unexpected response variant".into()),
        }
    }

    async fn set_auto_connect(
        &mut self,
        device_id: String,
        auto_connect: bool,
    ) -> Result<bool, String> {
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::SetAutoConnect(
                clipx::SetAutoConnectRequest {
                    device_id,
                    auto_connect,
                },
            )),
        };
        let res = self
            .send(req)
            .await
            .map_err(|e| format!("Failed to update auto-connect: {}", e))?;
        match res.response {
            Some(clipx::ipc_response::Response::SetAutoConnect(r)) => Ok(r.auto_connect),
            _ => Err("Failed to update auto-connect: unexpected response variant".into()),
        }
    }

    async fn set_send_prefs(
        &mut self,
        device_id: String,
        auto_send: Option<bool>,
        send_kinds: Option<u32>,
    ) -> Result<types::SendPrefs, String> {
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::SetSendPrefs(
                clipx::SetSendPrefsRequest {
                    device_id,
                    auto_send,
                    send_kinds,
                },
            )),
        };
        let res = self
            .send(req)
            .await
            .map_err(|e| format!("Failed to update send settings: {}", e))?;
        match res.response {
            Some(clipx::ipc_response::Response::SetSendPrefs(r)) if r.ok => Ok(types::SendPrefs {
                auto_send: r.auto_send,
                send_kinds: r.send_kinds,
            }),
            Some(clipx::ipc_response::Response::SetSendPrefs(_)) => {
                Err("Device is not paired".into())
            }
            _ => Err("Failed to update send settings: unexpected response variant".into()),
        }
    }

    async fn forget_device(&mut self, device_id: String) -> Result<String, String> {
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::ForgetDevice(
                clipx::ForgetDeviceRequest { device_id },
            )),
        };
        let res = self
            .send(req)
            .await
            .map_err(|e| format!("Failed to forget device: {}", e))?;
        match res.response {
            Some(clipx::ipc_response::Response::ForgetDevice(r)) => Ok(r.status),
            _ => Err("Failed to forget device: unexpected response variant".into()),
        }
    }
    async fn get_clipboard_history(
        &mut self,
        limit: Option<u32>,
    ) -> Result<Vec<types::ClipHistoryEntry>, String> {
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::ClipboardHistory(
                clipx::ClipboardHistoryRequest {
                    limit: limit.unwrap_or(0),
                },
            )),
        };
        let res = self
            .send(req)
            .await
            .map_err(|e| format!("Failed to fetch clipboard history: {}", e))?;
        match res.response {
            Some(clipx::ipc_response::Response::ClipboardHistory(r)) => Ok(r
                .entries
                .into_iter()
                .map(types::ClipHistoryEntry::from)
                .collect()),
            _ => Err("Failed to fetch clipboard history: unexpected response variant".into()),
        }
    }

    async fn remove_clipboard_entry(&mut self, id: String) -> Result<bool, String> {
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::ClipboardRemove(
                clipx::ClipboardRemoveRequest { id },
            )),
        };
        let res = self
            .send(req)
            .await
            .map_err(|e| format!("Failed to remove clipboard entry: {}", e))?;
        match res.response {
            Some(clipx::ipc_response::Response::ClipboardRemove(r)) => Ok(r.removed),
            _ => Err("Failed to remove clipboard entry: unexpected response variant".into()),
        }
    }

    async fn clear_clipboard_history(&mut self) -> Result<(), String> {
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::ClipboardClear(
                clipx::ClipboardClearRequest {},
            )),
        };
        let res = self
            .send(req)
            .await
            .map_err(|e| format!("Failed to clear clipboard history: {}", e))?;
        match res.response {
            Some(clipx::ipc_response::Response::ClipboardClear(_)) => Ok(()),
            _ => Err("Failed to clear clipboard history: unexpected response variant".into()),
        }
    }
    async fn send_text(&mut self, content: String, targets: Vec<String>) -> Result<String, String> {
        self.ensure_targets_supported(&targets).await?;
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::SendText(
                clipx::SendTextRequest {
                    content,
                    as_link: false,
                    target_device_ids: targets,
                },
            )),
        };
        let res = self.send(req).await.map_err(|e| e.to_string())?;
        match res.response {
            Some(clipx::ipc_response::Response::Send(r)) if r.sent => Ok(r.message),
            Some(clipx::ipc_response::Response::Send(r)) => Err(r.message),
            _ => Err("Unexpected send response".into()),
        }
    }
    async fn send_link(&mut self, content: String, targets: Vec<String>) -> Result<String, String> {
        self.ensure_targets_supported(&targets).await?;
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::SendText(
                clipx::SendTextRequest {
                    content,
                    as_link: true,
                    target_device_ids: targets,
                },
            )),
        };
        let res = self.send(req).await.map_err(|e| e.to_string())?;
        match res.response {
            Some(clipx::ipc_response::Response::Send(r)) if r.sent => Ok(r.message),
            Some(clipx::ipc_response::Response::Send(r)) => Err(r.message),
            _ => Err("Unexpected send response".into()),
        }
    }
    async fn open_clipboard_link(&mut self, id: String) -> Result<String, String> {
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::OpenClipboardLink(
                clipx::OpenClipboardLinkRequest { id },
            )),
        };
        let res = self.send(req).await.map_err(|e| e.to_string())?;
        match res.response {
            Some(clipx::ipc_response::Response::OpenClipboardLink(r)) if r.opened => Ok(r.message),
            Some(clipx::ipc_response::Response::OpenClipboardLink(r)) => Err(r.message),
            _ => Err("Unexpected open-link response".into()),
        }
    }
    async fn send_rich_text(
        &mut self,
        text: String,
        html: String,
        targets: Vec<String>,
    ) -> Result<String, String> {
        self.ensure_targets_supported(&targets).await?;
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::SendRichText(
                clipx::SendRichTextRequest {
                    text,
                    html,
                    target_device_ids: targets,
                },
            )),
        };
        let res = self.send(req).await.map_err(|e| e.to_string())?;
        match res.response {
            Some(clipx::ipc_response::Response::Send(r)) if r.sent => Ok(r.message),
            Some(clipx::ipc_response::Response::Send(r)) => Err(r.message),
            _ => Err("Unexpected send response".into()),
        }
    }
    async fn send_image(
        &mut self,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        targets: Vec<String>,
    ) -> Result<String, String> {
        self.ensure_targets_supported(&targets).await?;
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::SendImage(
                clipx::SendImageRequest {
                    width,
                    height,
                    rgba,
                    target_device_ids: targets,
                },
            )),
        };
        let res = self.send(req).await.map_err(|e| e.to_string())?;
        match res.response {
            Some(clipx::ipc_response::Response::Send(r)) if r.sent => Ok(r.message),
            Some(clipx::ipc_response::Response::Send(r)) => Err(r.message),
            _ => Err("Unexpected send response".into()),
        }
    }
    async fn send_file(
        &mut self,
        name: String,
        mime_type: String,
        data: Vec<u8>,
        targets: Vec<String>,
    ) -> Result<String, String> {
        self.ensure_targets_supported(&targets).await?;
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::SendFile(
                clipx::SendFileRequest {
                    name,
                    mime_type,
                    data,
                    target_device_ids: targets,
                },
            )),
        };
        let res = self.send(req).await.map_err(|e| e.to_string())?;
        match res.response {
            Some(clipx::ipc_response::Response::Send(r)) if r.sent => Ok(r.message),
            Some(clipx::ipc_response::Response::Send(r)) => Err(r.message),
            _ => Err("Unexpected send response".into()),
        }
    }
    async fn send_file_path(
        &mut self,
        name: String,
        mime_type: String,
        path: String,
        targets: Vec<String>,
    ) -> Result<String, String> {
        self.ensure_targets_supported(&targets).await?;
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::SendFilePath(
                clipx::SendFilePathRequest {
                    name,
                    mime_type,
                    path,
                    target_device_ids: targets,
                },
            )),
        };
        let res = self.send(req).await.map_err(|e| e.to_string())?;
        match res.response {
            Some(clipx::ipc_response::Response::Send(r)) if r.sent => Ok(r.message),
            Some(clipx::ipc_response::Response::Send(r)) => Err(r.message),
            _ => Err("Unexpected send response".into()),
        }
    }
    async fn copy_clipboard_entry(&mut self, id: String) -> Result<String, String> {
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::CopyClipboardEntry(
                clipx::ClipboardCopyRequest { id },
            )),
        };
        let res = self.send(req).await.map_err(|e| e.to_string())?;
        match res.response {
            Some(clipx::ipc_response::Response::CopyClipboardEntry(r)) if r.copied => Ok(r.message),
            Some(clipx::ipc_response::Response::CopyClipboardEntry(r)) => Err(r.message),
            _ => Err("Unexpected copy response".into()),
        }
    }
    async fn save_clipboard_image(&mut self, id: String) -> Result<String, String> {
        if !self.is_running() {
            self.start().await?;
        }

        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::SaveClipboardImage(
                clipx::SaveClipboardImageRequest { id },
            )),
        };

        let res = self.send(req).await.map_err(|e| e.to_string())?;

        match res.response {
            Some(clipx::ipc_response::Response::SaveClipboardImage(r)) if r.saved => Ok(r.message),
            Some(clipx::ipc_response::Response::SaveClipboardImage(r)) => Err(r.message),
            _ => Err("Unexpected save image response".into()),
        }
    }
    async fn download_clipboard_file(&mut self, id: String) -> Result<String, String> {
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::DownloadClipboardFile(
                clipx::DownloadClipboardFileRequest { entry_id: id },
            )),
        };
        let res = self.send(req).await.map_err(|e| e.to_string())?;
        match res.response {
            Some(clipx::ipc_response::Response::DownloadClipboardFile(r)) if r.started => {
                Ok(r.message)
            }
            Some(clipx::ipc_response::Response::DownloadClipboardFile(r)) => Err(r.message),
            _ => Err("Unexpected download response".into()),
        }
    }
    async fn attach_notification_center(&mut self) -> Result<u32, String> {
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::AttachNotificationCenter(
                clipx::AttachNotificationCenterRequest {},
            )),
        };
        let res = self.send(req).await.map_err(|e| e.to_string())?;
        match res.response {
            Some(clipx::ipc_response::Response::AttachNotificationCenter(r)) => Ok(r.pending),
            Some(clipx::ipc_response::Response::Error(e)) => Err(e.message),
            _ => Err("Unexpected attach response".into()),
        }
    }
    async fn resolve_prompt(
        &mut self,
        prompt_id: String,
        decision: clipx::resolve_prompt_request::Decision,
    ) -> Result<(), String> {
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::ResolvePrompt(
                clipx::ResolvePromptRequest {
                    prompt_id,
                    decision: decision as i32,
                },
            )),
        };
        let res = self.send(req).await.map_err(|e| e.to_string())?;
        match res.response {
            Some(clipx::ipc_response::Response::ResolvePrompt(r)) if r.resolved => Ok(()),
            Some(clipx::ipc_response::Response::ResolvePrompt(r)) => Err(r.message),
            _ => Err("Unexpected prompt response".into()),
        }
    }
    async fn control_transfer(
        &mut self,
        file_id: String,
        device_id: Option<String>,
        action: clipx::control_transfer_request::Action,
    ) -> Result<String, String> {
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::ControlTransfer(
                clipx::ControlTransferRequest {
                    file_id,
                    device_id: device_id.unwrap_or_default(),
                    action: action as i32,
                },
            )),
        };
        let res = self.send(req).await.map_err(|e| e.to_string())?;
        match res.response {
            Some(clipx::ipc_response::Response::ControlTransfer(r)) if r.ok => Ok(r.message),
            Some(clipx::ipc_response::Response::ControlTransfer(r)) => Err(r.message),
            _ => Err("Unexpected transfer response".into()),
        }
    }
    async fn list_transfers(&mut self) -> Result<Vec<clipx::TransferInfo>, String> {
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::ListTransfers(
                clipx::ListTransfersRequest {},
            )),
        };
        let res = self.send(req).await.map_err(|e| e.to_string())?;
        match res.response {
            Some(clipx::ipc_response::Response::ListTransfers(r)) => Ok(r.transfers),
            _ => Err("Unexpected transfers response".into()),
        }
    }

    async fn get_network_guidance(&mut self) -> Result<types::NetworkGuidance, String> {
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::NetworkGuidance(
                clipx::NetworkGuidanceRequest {},
            )),
        };
        let res = self.send(req).await.map_err(|e| e.to_string())?;
        match res.response {
            Some(clipx::ipc_response::Response::NetworkGuidance(r)) => Ok(r.into()),
            _ => Err("Unexpected network guidance response".into()),
        }
    }

    async fn network_action(
        &mut self,
        action: String,
        ssid: Option<String>,
        passphrase: Option<String>,
        five_ghz: bool,
    ) -> Result<(), String> {
        use clipx::network_action_request::Action;
        let action = match action.as_str() {
            "enable_wifi" => Action::EnableWifi,
            "start_group" => Action::StartGroup,
            "stop_group" => Action::StopGroup,
            "join" => Action::Join,
            "start_hotspot" => Action::StartHotspot,
            "start_p2p" => Action::StartP2p,
            "stop_p2p" => Action::StopP2p,
            "disconnect_p2p" => Action::DisconnectP2p,
            other => return Err(format!("Unknown network action: {other}")),
        };
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::NetworkAction(
                clipx::NetworkActionRequest {
                    action: action as i32,
                    ssid: ssid.unwrap_or_default(),
                    passphrase: passphrase.unwrap_or_default(),
                    prefer_5ghz: five_ghz,
                },
            )),
        };
        let res = self.send(req).await.map_err(|e| e.to_string())?;
        match res.response {
            Some(clipx::ipc_response::Response::NetworkAction(r)) if r.accepted => Ok(()),
            Some(clipx::ipc_response::Response::NetworkAction(r)) => Err(r.message),
            _ => Err("Unexpected network action response".into()),
        }
    }

    async fn set_ui_visible(&mut self, visible: bool) -> Result<(), String> {
        if !self.is_running() {
            self.start().await?;
        }
        let req = clipx::IpcRequest {
            request: Some(clipx::ipc_request::Request::UiVisibility(
                clipx::UiVisibilityRequest { visible },
            )),
        };
        let res = self.send(req).await.map_err(|e| e.to_string())?;
        match res.response {
            Some(clipx::ipc_response::Response::UiVisibility(_)) => Ok(()),
            _ => Err("Unexpected visibility response".into()),
        }
    }
}

/// Turns what a person typed for "send to this device" into device ids.
///
/// Each entry may be a full device id, a unique prefix of one (4+ characters),
/// or a device name (case-insensitive). `devices` is `(id, name)` for the
/// paired devices. Errors name the entry that matched nothing or was ambiguous.
pub fn resolve_device_refs(
    devices: &[(String, String)],
    refs: &[String],
) -> Result<Vec<String>, String> {
    let mut ids: Vec<String> = Vec::new();
    for r in refs {
        let needle = r.trim();
        if needle.is_empty() {
            continue;
        }
        let lower = needle.to_lowercase();
        let mut hits: Vec<&(String, String)> =
            devices.iter().filter(|(id, _)| id == needle).collect();
        if hits.is_empty() {
            hits = devices
                .iter()
                .filter(|(_, name)| name.to_lowercase() == lower)
                .collect();
        }
        if hits.is_empty() && needle.len() >= 4 {
            hits = devices
                .iter()
                .filter(|(id, _)| id.to_lowercase().starts_with(&lower))
                .collect();
        }
        match hits.as_slice() {
            [] => return Err(format!("No paired device matches \"{needle}\"")),
            [(id, _)] => {
                if !ids.contains(id) {
                    ids.push(id.clone());
                }
            }
            _ => {
                return Err(format!(
                    "\"{needle}\" matches more than one device; use its id"
                ))
            }
        }
    }
    Ok(ids)
}

#[cfg(test)]
mod resolve_tests {
    use super::resolve_device_refs;

    fn devs() -> Vec<(String, String)> {
        vec![
            ("aaaa1111".into(), "Pixel".into()),
            ("bbbb2222".into(), "Laptop".into()),
            ("bbbb3333".into(), "Laptop".into()),
        ]
    }

    #[test]
    fn matches_name_id_and_prefix() {
        assert_eq!(
            resolve_device_refs(&devs(), &["pixel".into()]).unwrap(),
            vec!["aaaa1111"]
        );
        assert_eq!(
            resolve_device_refs(&devs(), &["aaaa".into()]).unwrap(),
            vec!["aaaa1111"]
        );
        assert_eq!(
            resolve_device_refs(&devs(), &["bbbb3333".into()]).unwrap(),
            vec!["bbbb3333"]
        );
    }

    #[test]
    fn rejects_unknown_and_ambiguous() {
        assert!(resolve_device_refs(&devs(), &["nope".into()]).is_err());
        assert!(resolve_device_refs(&devs(), &["laptop".into()]).is_err());
        assert!(resolve_device_refs(&devs(), &["bbbb".into()]).is_err());
    }
}

/// The version this build was compiled as. The core, app and CLI all take it
/// from the one workspace version, so a healthy install has them equal.
pub const BUILD_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Shown when a send names target devices but the running core cannot honor
/// them (it would send to every device instead).
pub const TARGETING_UNSUPPORTED: &str = "The running Clipx core is out of date and would send to every connected device instead of the ones you picked. Quit Clipx completely (tray icon included) and start it again.";

/// A message for the user when the running core is not this build's version,
/// or `None` when they match. A core that predates the version field reports
/// an empty string, which counts as a mismatch.
pub fn core_version_mismatch(core_version: &str) -> Option<String> {
    if core_version == BUILD_VERSION {
        return None;
    }
    let core = if core_version.is_empty() {
        "an older version".to_string()
    } else {
        format!("version {core_version}")
    };
    Some(format!(
        "The Clipx core that is running is {core}, but this is Clipx {BUILD_VERSION}. \
         Some features may not work until they match. Quit Clipx completely \
         (tray icon included) and start it again."
    ))
}

impl crate::ipc::non_blocking::Client {
    /// Refuses a send that names targets when the core cannot honor them, so a
    /// stale core never turns "send to Pixel" into "send to everyone".
    async fn ensure_targets_supported(&mut self, targets: &[String]) -> Result<(), String> {
        if targets.is_empty() {
            return Ok(());
        }
        let identity = self.get_this_device_identity().await?;
        if identity.supports_targeted_send {
            Ok(())
        } else {
            Err(TARGETING_UNSUPPORTED.to_string())
        }
    }
}

#[cfg(test)]
mod version_tests {
    use super::*;

    #[test]
    fn the_same_version_is_fine() {
        assert_eq!(core_version_mismatch(BUILD_VERSION), None);
    }

    #[test]
    fn a_different_version_is_reported_with_both_versions() {
        let msg = core_version_mismatch("0.0.0-test").unwrap();
        assert!(msg.contains("version 0.0.0-test"), "{msg}");
        assert!(msg.contains(BUILD_VERSION), "{msg}");
    }

    #[test]
    fn a_core_without_the_field_counts_as_older() {
        let msg = core_version_mismatch("").unwrap();
        assert!(msg.contains("an older version"), "{msg}");
    }
}
