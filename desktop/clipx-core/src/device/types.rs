use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::time::{Instant, SystemTime};

// just reuse from the protobuf def.
pub use crate::message::proto::DeviceType;
use crate::netio::discovery::PeerPath;

/// A device that has been paired and is persisted to disk.
/// Identity only — no connection state, no address (that's session-specific).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrustedDevice {
    pub id: String,
    pub name: String,
    pub device_type: DeviceType,

    #[serde(with = "humantime_serde")]
    pub paired_at: SystemTime,

    #[serde(with = "hex::serde")]
    pub public_key: [u8; 32],

    #[serde(default)]
    pub auto_connect: bool,

    /// Send clipboard changes to this device automatically. On by default,
    /// including for devices saved before this setting existed.
    #[serde(default = "default_auto_send")]
    pub auto_send: bool,

    /// Which content kinds auto-send may send to this device (`SEND_*` bits).
    /// Everything by default. Only limits auto-send; a manual send ignores it.
    #[serde(default = "default_send_kinds")]
    pub send_kinds: u32,

    /// Set once this device has authenticated to us over TLS. From now on
    /// plaintext from it is refused and we always dial from it over TLS
    #[serde(default)]
    pub tls_required: bool,
}

pub const SEND_TEXT: u32 = 1; // plain and rich text
pub const SEND_IMAGE: u32 = 2;
pub const SEND_FILE: u32 = 4;
pub const SEND_LINK: u32 = 8;
pub const SEND_ALL: u32 = SEND_TEXT | SEND_IMAGE | SEND_FILE | SEND_LINK;

fn default_auto_send() -> bool {
    true
}

fn default_send_kinds() -> u32 {
    SEND_ALL
}

/// A device currently visible via discovery. Purely in-memory, ephemeral —
/// rebuilt from scratch every time core starts, gone once it stops broadcasting.
/// A device currently visible via discovery. Purely in-memory, ephemeral —
/// rebuilt from scratch every time core starts, gone once it has no paths left.
///
/// A device can be visible through several paths at once (different local
/// links). Which one to use is decided here, in `best_path`, so the choice can
/// later consider link quality without touching the callers.
#[derive(Debug, Clone)]
pub struct SeenDevice {
    pub id: String,
    pub name: String,
    pub device_type: DeviceType,
    pub paths: Vec<PeerPath>,
}

impl SeenDevice {
    /// The path to use now: the freshest one.
    pub fn best_path(&self) -> Option<&PeerPath> {
        self.paths.iter().max_by_key(|p| p.last_seen)
    }

    /// Address to dial over the best path.
    pub fn dial_addr(&self) -> Option<SocketAddr> {
        self.best_path().map(|p| p.remote_addr)
    }

    pub fn last_seen(&self) -> Option<Instant> {
        self.best_path().map(|p| p.last_seen)
    }

    /// Whether the peer advertised TLS on the path that reaches `addr`.
    pub fn supports_tls_at(&self, addr: SocketAddr) -> bool {
        self.paths
            .iter()
            .any(|p| p.remote_addr.ip() == addr.ip() && p.supports_tls)
    }

    /// `(address, last_seen_ms, ws_port)` of the best path, as the IPC
    /// `DeviceInfo` reports them. Empty and zero when there is no path.
    pub fn best_path_summary(&self) -> (String, u64, u32) {
        match self.best_path() {
            Some(path) => (
                path.remote_addr.ip().to_string(),
                path.last_seen.elapsed().as_millis() as u64,
                u32::from(path.remote_addr.port()),
            ),
            None => (String::new(), 0, 0),
        }
    }
}

#[derive(Debug, Clone)]
pub struct IdentitySnapshot {
    pub device_id: String,
    pub device_name: String,
    pub public_key_hex: String,
    pub ws_port: u32,
    pub device_type: DeviceType,
    pub ip_addr: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_snapshot_uses_provided_name_and_port() {
        let snapshot = IdentitySnapshot {
            device_id: "abc123".to_string(),
            device_name: "my-host".to_string(),
            public_key_hex: "deadbeef".to_string(),
            ws_port: 9000,
            device_type: DeviceType::Windows,
            ip_addr: "192.168.0.101".into(),
        };

        assert_eq!(snapshot.device_name, "my-host");
        assert_eq!(snapshot.ws_port, 9000);
        assert_eq!(snapshot.device_type, DeviceType::Windows);
    }
}
