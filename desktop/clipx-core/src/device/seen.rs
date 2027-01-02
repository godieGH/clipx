use super::types::SeenDevice;
use crate::netio::discovery::{DiscoveredPeer, PeerPath};
use crate::netio::netlink::LinkId;
use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct SeenDeviceRegistry {
    devices: HashMap<String, SeenDevice>,
}

impl SeenDeviceRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records an announcement. A new device is inserted; a known device keeps
    /// its other paths and only has the announced path added or refreshed.
    /// Returns true if the device itself was new.
    pub fn observe(&mut self, peer: DiscoveredPeer) -> bool {
        let DiscoveredPeer {
            peer_id,
            name,
            device_type,
            peer_path,
        } = peer;
        match self.devices.get_mut(&peer_id) {
            Some(device) => {
                device.name = name;
                device.device_type = device_type;
                match device
                    .paths
                    .iter_mut()
                    .find(|p| p.remote_addr == peer_path.remote_addr)
                {
                    Some(existing) => *existing = peer_path,
                    None => device.paths.push(peer_path),
                }
                false
            }
            None => {
                self.devices.insert(
                    peer_id.clone(),
                    SeenDevice {
                        id: peer_id,
                        name,
                        device_type,
                        paths: vec![peer_path],
                    },
                );
                true
            }
        }
    }

    pub fn get(&self, device_id: &str) -> Option<&SeenDevice> {
        self.devices.get(device_id)
    }

    pub fn already_seen(&self, device_id: &str) -> bool {
        self.devices.contains_key(device_id)
    }

    pub fn list(&self) -> impl Iterator<Item = &SeenDevice> {
        self.devices.values()
    }

    /// Remove paths we haven't heard on in `max_age` — the peer has likely gone
    /// offline or left that network without a graceful goodbye. A device with
    /// no paths left is removed. Returns true if anything was removed.
    pub fn prune_stale(&mut self, max_age: Duration) -> bool {
        let now = Instant::now();
        self.retain_paths(|path| now.duration_since(path.last_seen) < max_age)
    }

    /// Remove every path that goes through `link_id` (the link was removed or
    /// stopped being ready). Returns true if anything was removed.
    pub fn drop_link(&mut self, link_id: &LinkId) -> bool {
        self.retain_paths(|path| path.link_id.as_ref() != Some(link_id))
    }

    fn retain_paths(&mut self, mut keep: impl FnMut(&PeerPath) -> bool) -> bool {
        let mut changed = false;
        for device in self.devices.values_mut() {
            let before = device.paths.len();
            device.paths.retain(&mut keep);
            changed |= device.paths.len() != before;
        }
        self.devices.retain(|device_id, device| {
            let keep = !device.paths.is_empty();
            if !keep {
                tracing::info!(%device_id, "device no longer seen");
            }
            keep
        });
        changed
    }
}
