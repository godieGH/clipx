use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use std::time::{Instant, SystemTime};

// just reuse from the protobuf def.
pub use crate::message::proto::DeviceType;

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
#[derive(Debug, Clone)]
pub struct SeenDevice {
    pub id: String,
    pub name: String,
    pub device_type: DeviceType,
    pub addr: IpAddr,
    pub ws_port: u32,
    pub last_seen: Instant,
    /// Peer's announcement advertised CAPABILITY_TLS.
    pub supports_tls: bool,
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
