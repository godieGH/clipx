use crate::message::proto::{
    DeviceType,
    PeerCapabilities::{
        self, CapabilityFileTransferControl, CapabilityFileTransferStallingReRequests,
        CapabilityLinkContent, CapabilityTls, CapabilityWifiDirect,
    },
};
use directories::ProjectDirs;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::{
    fs,
    path::{Path, PathBuf},
};

const MACHINE_DEVICE_ID_FILE: &str = "device_id";
const TRUSTED_DEVICES_FILE: &str = "trusted_devices.json";
const IDENTITY_KEY_FILE: &str = "identity_key";
const WEBSOCKET_SERVER_PORT: u32 = 8080;
const CLIPBOARD_HISTORY_FILE: &str = "clipboard_history.json";
static PREFERRED_WS_PORT: AtomicU32 = AtomicU32::new(WEBSOCKET_SERVER_PORT);
static CONFIG_ROOT: OnceLock<PathBuf> = OnceLock::new();
static DEVICE_NAME_OVERRIDE: OnceLock<String> = OnceLock::new();
const MIGRATED_MARKER: &str = ".migrated";
const STATE_FILES: [&str; 4] = [
    MACHINE_DEVICE_ID_FILE,
    TRUSTED_DEVICES_FILE,
    IDENTITY_KEY_FILE,
    CLIPBOARD_HISTORY_FILE,
];
static STATE_DIR: OnceLock<PathBuf> = OnceLock::new();
static TRANSFER_DIR: OnceLock<PathBuf> = OnceLock::new();
/// Maximum raw RGBA image size allowed in an inline clipboard message.
///
/// Increased from 8 MiB to 10 MiB to accommodate more common mobile screen
/// resolutions. However, some high-resolution screenshots and images may still
/// exceed this limit and must be sent as regular file transfers instead.
///
/// Future consideration: support PNG encoding for clipboard images in transit.
/// The core could encode RGBA images as PNG before sending, potentially reducing
/// transfer size significantly. A user preference could allow choosing between
/// raw RGBA and PNG encoding. If PNG encoding is adopted, this raw RGBA size
/// limit may need to be replaced with a limit based on the encoded payload size.
///
/// TODO: Revisit the inline image size policy when alternative image encodings
/// are introduced.
pub const INLINE_IMAGE_CAP_BYTES: usize = 10 * 1024 * 1024;

pub type ThisDeviceCapabilities = Vec<PeerCapabilities>;

// Updated +1 when an old peer can not handle, not just with schema changes
// eg. A new step in pairing handshake, a changed meaning for an existing field or rule
// mostly application level compatibilities related to protos
// Policy: a feature an old peer can simply live without (pause/resume, for example) is a new
// capability and leaves both versions alone, so old builds keep pairing and transferring and only
// lose that feature. Bump versions only for changes an old peer would mishandle, and raise
// MINI_PROTO_VERSION only when old builds should stop being supported at all.
// v2: pairing handshake reworked to commit-then-reveal (PeerPairChallenge now
// carries a commit, not a plaintext nonce; two new messages, PeerPairChallengeAck
// and PeerPairReveal). Closes a forgery where an on-path party picked its own
// nonce after seeing both public keys and could grind a matching confirmation
// code. v1 and v2 builds cannot pair or connect with each other at all — see
// README "Breaking protocol change" note and device/pairing.rs.
pub const PROTO_VERSION: u32 = 2;
// Bump when proto message field is removed, retyped, renumbered, reused a field number
// semantic change would make peer misbehave not just ignoring. The old protocol is unsafe
// just to limit which min old builds this current build can support
pub const MINI_PROTO_VERSION: u32 = 2;

/// For mobile Oses — Android/Ios have a real human-readable device name
/// that only the platform layer can resolve, so it's supplied here the
/// same way the config root is
pub fn set_device_name_override(name: String) {
    let _ = DEVICE_NAME_OVERRIDE.set(name);
}

/// Get this device hostname.
pub fn get_hostname() -> String {
    if let Some(name) = DEVICE_NAME_OVERRIDE.get() {
        return name.clone();
    }
    hostname::get().unwrap().to_string_lossy().into_owned()
}

fn project_dirs() -> ProjectDirs {
    ProjectDirs::from("com", "godiegh", "clipx").unwrap()
}

/// Identity, trusted devices, history. Per-machine, never roaming.
fn state_dir() -> PathBuf {
    let dir = STATE_DIR.get_or_init(|| {
        if let Some(root) = CONFIG_ROOT.get() {
            return root.clone(); // mobile: unchanged
        }
        let dirs = project_dirs();
        let legacy = dirs.config_dir().to_path_buf();
        if !cfg!(windows) {
            return legacy; // already per-machine here
        }
        let target = dirs.data_local_dir().to_path_buf();
        match migrate_state(&legacy, &target) {
            Ok(()) => target,
            Err(e) => {
                tracing::error!(error = %e, "state migration failed; staying on legacy dir");
                legacy
            }
        }
    });
    fs::create_dir_all(dir).unwrap();
    dir.clone()
}

/// Parent of `clipboard-files` and `incoming-files`. Temporary data.
pub fn transfer_dir() -> PathBuf {
    TRANSFER_DIR
        .get_or_init(|| match CONFIG_ROOT.get() {
            Some(root) => root.clone(), // mobile: unchanged
            None => {
                let dirs = project_dirs();
                purge_legacy_transfer_dirs(dirs.config_dir());
                dirs.cache_dir().to_path_buf()
            }
        })
        .clone()
}

fn purge_legacy_transfer_dirs(legacy: &Path) {
    for d in ["clipboard-files", "incoming-files"] {
        let _ = fs::remove_dir_all(legacy.join(d));
    }
}

fn migrate_state(legacy: &Path, target: &Path) -> std::io::Result<()> {
    fs::create_dir_all(target)?;
    let marker = target.join(MIGRATED_MARKER);
    if marker.exists() || !legacy.is_dir() {
        return Ok(());
    }

    let mut created = Vec::new(); // new copies, for rollback
    let mut copied = Vec::new(); // legacy originals, deleted after commit
    let result = (|| -> std::io::Result<()> {
        for name in STATE_FILES {
            let (from, to) = (legacy.join(name), target.join(name));
            if !from.is_file() || to.exists() {
                continue; // target wins, never overwrite
            }
            let tmp = target.join(format!("{name}.migrating"));
            fs::copy(&from, &tmp)?;
            fs::rename(&tmp, &to)?;
            created.push(to);
            copied.push(from);
        }
        fs::write(&marker, b"") // commit point
    })();

    if let Err(e) = result {
        for p in &created {
            let _ = fs::remove_file(p); // roll back
        }
        return Err(e);
    }

    for p in copied {
        let _ = fs::remove_file(p);
    }
    purge_legacy_transfer_dirs(legacy);
    let _ = fs::remove_dir(legacy); // only succeeds if empty
    tracing::info!(from = ?legacy, to = ?target, "migrated state to local data dir");
    Ok(())
}

/// This is for mobile OSes — since they need a way to tell the core
/// where the config dir resides, this is different from desktops which already handles it
pub fn set_config_root(path: PathBuf) {
    let _ = CONFIG_ROOT.set(path);
}

#[allow(unused)]
pub fn machine_device_id_path() -> PathBuf {
    state_dir().join(MACHINE_DEVICE_ID_FILE)
}

pub fn trusted_devices_path() -> PathBuf {
    state_dir().join(TRUSTED_DEVICES_FILE)
}

pub fn identity_key_path() -> PathBuf {
    state_dir().join(IDENTITY_KEY_FILE)
}

pub fn clipboard_history_path() -> PathBuf {
    state_dir().join(CLIPBOARD_HISTORY_FILE)
}

/// The preferred (default) WS port. Under a port collision the listener binds
/// something else, so anything peers can observe must use
/// `get_effective_ws_port()` instead.
pub fn get_ws_port() -> u32 {
    PREFERRED_WS_PORT.load(Ordering::Acquire)
}

/// The user's chosen port, set before the listener binds.
pub fn set_preferred_ws_port(port: u16) {
    PREFERRED_WS_PORT.store(u32::from(port), Ordering::Release);
}

pub fn settings_path() -> PathBuf {
    state_dir().join("settings.json")
}

/// Its presence asks the next start to make a new identity.
pub fn identity_reset_marker_path() -> PathBuf {
    state_dir().join("reset-identity")
}

/// Removes the identity and the trust tied to it, if a reset was asked for.
/// Must run before the identity is loaded. The marker goes last, so an
/// interrupted reset is finished on the following start.
pub fn apply_pending_identity_reset() -> std::io::Result<()> {
    let marker = identity_reset_marker_path();
    if !marker.exists() {
        return Ok(());
    }
    for path in [identity_key_path(), trusted_devices_path()] {
        match fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    fs::remove_file(marker)
}

/// The port the WS listener actually bound; 0 = not bound yet. Overwritten on
/// every (re)start, because the mobile bridge can stop and start the core
/// in-process and a fallback port may differ between runs.
static EFFECTIVE_WS_PORT: AtomicU32 = AtomicU32::new(0);

/// Port policy is fixed-first, random-fallback (see `netio::transport`). Read
/// this for everything peers or the UI observe: announces, identity, display.
pub fn get_effective_ws_port() -> u32 {
    match EFFECTIVE_WS_PORT.load(Ordering::Acquire) {
        0 => WEBSOCKET_SERVER_PORT,
        p => p,
    }
}

pub fn record_effective_ws_port(port: u32) {
    EFFECTIVE_WS_PORT.store(port, Ordering::Release);
}

pub fn get_current_device_type() -> DeviceType {
    #[cfg(target_os = "android")]
    return DeviceType::Android;

    #[cfg(target_os = "windows")]
    return DeviceType::Windows;

    #[cfg(target_os = "linux")]
    return DeviceType::Linux;

    #[cfg(target_os = "macos")]
    return DeviceType::Macos;

    #[cfg(target_os = "ios")]
    return DeviceType::Ios;

    #[cfg(not(any(
        target_os = "android",
        target_os = "windows",
        target_os = "linux",
        target_os = "macos",
        target_os = "ios"
    )))]
    return DeviceType::Unspecified;
}

pub fn local_ipv4_candidates() -> Vec<(String, std::net::Ipv4Addr)> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|iface| !iface.is_loopback())
        .filter_map(|iface| match iface.addr.ip() {
            std::net::IpAddr::V4(v4) if v4.is_private() => Some((iface.name, v4)),
            _ => None,
        })
        .collect()
}

pub fn preferred_local_ip() -> Option<std::net::Ipv4Addr> {
    let mut candidates = local_ipv4_candidates();
    // Rank: prefer wired-sounding names over Wi-Fi/virtual-sounding ones.
    // Cheap heuristic, not perfect — good enough until this is observed to pick wrong.
    candidates.sort_by_key(|(name, _)| {
        let n = name.to_lowercase();
        if n.contains("eth") || n.contains("ethernet") {
            0
        } else if n.contains("wl") || n.contains("wifi") || n.contains("wi-fi") {
            1
        } else if n.contains("vmnet")
            || n.contains("vboxnet")
            || n.contains("docker")
            || n.contains("tun")
            || n.contains("veth")
        {
            3
        } else {
            2
        }
    });
    candidates.into_iter().next().map(|(_, ip)| ip)
}

pub enum Gate {
    Ok { effective: u32 },
    PeerTooOld,
    SelfTooOld,
}

pub fn check_proto_version(peer_ver: u32, peer_min: u32) -> Gate {
    let (peer_ver, peer_min) = match (peer_ver, peer_min) {
        (0, 0) => (1, 1),
        // min unknown (0): assume the floor, not `ver`, so an unset min never rejects older builds
        (ver, 0) => (ver, 1),
        (ver, min) => (ver, min),
    };

    if peer_ver < MINI_PROTO_VERSION {
        return Gate::PeerTooOld;
    }

    if PROTO_VERSION < peer_min {
        return Gate::SelfTooOld;
    }

    Gate::Ok {
        effective: PROTO_VERSION.min(peer_ver),
    }
}

/// Defines this device capabilities — reuse this function to every part in the codebase as
/// needed
/// This function reduces code duplicates and provide a changes once spot.
pub fn local_hello() -> crate::message::proto::Hello {
    crate::message::proto::Hello {
        proto_version: PROTO_VERSION,
        min_proto_version: MINI_PROTO_VERSION,
        capabilities: get_device_capabilities()
            .iter()
            .map(|c| *c as i32)
            .collect(),
    }
}

/// Defines this device capabilities (see `local_hello` for the wire form).
pub fn get_device_capabilities() -> ThisDeviceCapabilities {
    Vec::from([
        CapabilityWifiDirect,
        CapabilityFileTransferStallingReRequests,
        CapabilityFileTransferControl,
        CapabilityLinkContent,
        CapabilityTls,
    ])
}
