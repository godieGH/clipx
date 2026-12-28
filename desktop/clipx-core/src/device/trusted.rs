use super::types::TrustedDevice;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

pub struct TrustedDeviceStore {
    devices: HashMap<String, TrustedDevice>,
    path: PathBuf,
}

impl TrustedDeviceStore {
    /// Loads from disk if the file exists, otherwise starts empty.
    pub fn load(path: PathBuf) -> Self {
        let devices = match fs::read_to_string(&path) {
            Ok(content) => match serde_json::from_str(&content) {
                Ok(devices) => devices,
                Err(error) => {
                    tracing::warn!(%error, "trusted-device store is invalid; starting empty");
                    HashMap::new()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => HashMap::new(),
            Err(error) => {
                tracing::warn!(%error, "could not read trusted-device store; starting empty");
                HashMap::new()
            }
        };
        tracing::debug!(devices = devices.len(), "trusted-device store loaded");

        Self { devices, path }
    }

    fn save(&self) -> std::io::Result<()> {
        let json = serde_json::to_string_pretty(&self.devices)
            .expect("trusted devices should always serialize");
        fs::write(&self.path, json)
    }

    pub fn is_trusted(&self, device_id: &str) -> bool {
        self.devices.contains_key(device_id)
    }

    pub fn get(&self, device_id: &str) -> Option<&TrustedDevice> {
        self.devices.get(device_id)
    }

    pub fn list(&self) -> impl Iterator<Item = &TrustedDevice> {
        self.devices.values()
    }

    /// Adds a device to the trusted list and persists immediately.
    pub fn trust(&mut self, device: TrustedDevice) {
        let device_id = device.id.clone();
        self.devices.insert(device_id.clone(), device);
        tracing::info!(%device_id, "device added to trusted store");
        if let Err(e) = self.save() {
            tracing::error!("failed to persist trusted devices: {e}");
        }
    }

    /// Persists a new display name. False if unchanged or not trusted.
    pub fn set_name(&mut self, device_id: &str, name: &str) -> bool {
        let Some(device) = self.devices.get_mut(device_id) else {
            return false;
        };
        if device.name == name {
            return false;
        }
        device.name = name.to_string();
        tracing::info!(%device_id, "trusted-device name updated");
        if let Err(e) = self.save() {
            tracing::error!("failed to persist trusted devices: {e}");
        }
        true
    }

    /// Removes a device's trust and persists immediately.
    pub fn revoke(&mut self, device_id: &str) {
        let removed = self.devices.remove(device_id).is_some();
        if removed {
            tracing::info!(%device_id, "device removed from trusted store");
        }
        if let Err(e) = self.save() {
            tracing::error!("failed to persist trusted devices: {e}");
        }
    }

    /// Updates the auto-send settings that are `Some`, persists, and returns the
    /// values now in effect, or `None` if the device is not trusted.
    pub fn set_send_prefs(
        &mut self,
        device_id: &str,
        auto_send: Option<bool>,
        send_kinds: Option<u32>,
    ) -> Option<(bool, u32)> {
        let device = self.devices.get_mut(device_id)?;
        if let Some(v) = auto_send {
            device.auto_send = v;
        }
        if let Some(k) = send_kinds {
            device.send_kinds = k & super::types::SEND_ALL;
        }
        let now = (device.auto_send, device.send_kinds);
        tracing::debug!(%device_id, auto_send = now.0, send_kinds = now.1, "trusted-device send settings changed");
        if let Err(e) = self.save() {
            tracing::error!("failed to persist trusted devices: {e}");
        }
        Some(now)
    }

    pub fn mark_tls_required(&mut self, device_id: &str) {
        let Some(device) = self.devices.get_mut(device_id) else {
            return;
        };
        if device.tls_required {
            return;
        }
        device.tls_required = true;
        tracing::info!(%device_id, "device authenticated over TLS; plaintext now refused");
        if let Err(e) = self.save() {
            tracing::error!("failed to persist trusted devices: {e}");
        }
    }

    pub fn set_auto_connect(&mut self, device_id: &str, auto_connect: bool) -> bool {
        if let Some(device) = self.devices.get_mut(device_id) {
            device.auto_connect = auto_connect;
            tracing::debug!(%device_id, auto_connect, "trusted-device auto-connect setting changed");
            if let Err(e) = self.save() {
                tracing::error!("failed to persist trusted devices: {e}");
            }
            true
        } else {
            false
        }
    }
}
