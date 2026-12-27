//! Cross-platform fallback provider built on the `if-addrs` crate.
//!
//! This provider works on every platform the core supports, but it only
//! knows what the C library reports: interface name, addresses, prefix
//! lengths, and operational status. It cannot determine an interface's
//! kind or role, so every link is reported as [`LinkKind::Other`] and
//! [`NetworkRole::Unknown`]. These values are never guessed.
//!
//! It does not report readiness. Readiness is derived by the manager from
//! the state and addresses reported here (see [`PlatformLink`]).
//!
//! Operating systems have no portable change-notification API, so changes
//! are detected by polling every 3 seconds. A change can therefore be
//! reported up to that long after it happens, and it is always reported as
//! [`NetworkChange::Other`].
//!
//! Platform-specific providers replace this one where richer information
//! is needed, such as Wi-Fi details, hotspots, or Wi-Fi Direct.

use super::platform::{NetworkChange, NetworkLinkProvider, PlatformLink, PlatformNetworkError};
use super::{LinkAddress, LinkId, LinkKind, LinkMetrics, LinkState, NetworkRole};

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::watch;

/// How often the background task re-reads the interface list.
const POLL_INTERVAL: Duration = Duration::from_secs(3);

/// A [`NetworkLinkProvider`] that reports links using only portable
/// operating-system information.
///
/// Creating one starts a background polling task, so it must be created
/// inside a Tokio runtime. The task stops on its own once the provider is
/// dropped.
///
/// This provider cannot bind sockets to a link, and supports no activation
/// requests.
pub struct GenericLinkProvider {
    shared: Arc<Shared>,
}

/// State shared between the provider and its polling task.
///
/// The task holds only a `Weak` reference, so it never keeps the provider
/// alive.
struct Shared {
    /// Notifies subscribers that the link list changed.
    changed: watch::Sender<NetworkChange>,
    /// The link list seen by the most recent successful poll, used to
    /// detect changes.
    last: Mutex<Vec<PlatformLink>>,
}

impl GenericLinkProvider {
    /// Creates the provider and starts its polling task.
    ///
    /// The current interfaces are read once up front, so the first poll
    /// does not report a change that never happened. If that first read
    /// fails, the first successful poll reports one harmless change.
    ///
    /// # Panics
    ///
    /// Panics if called outside a Tokio runtime.
    pub fn new() -> Self {
        let initial = enumerate().unwrap_or_default();
        let (changed, _) = watch::channel(NetworkChange::Initial);
        let shared = Arc::new(Shared {
            changed,
            last: Mutex::new(initial),
        });
        let weak = Arc::downgrade(&shared);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(POLL_INTERVAL);
            loop {
                ticker.tick().await;
                // Upgrade after the await and drop before the next one, so
                // the task never keeps the provider alive.
                let Some(shared) = weak.upgrade() else { break };
                let current = match enumerate() {
                    Ok(current) => current,
                    Err(error) => {
                        // Keep the previous state. Treating a failed read as
                        // "no interfaces" would report a false change.
                        tracing::debug!(%error, "interface enumeration failed");
                        continue;
                    }
                };
                let differs = {
                    let mut last = shared.last.lock().unwrap_or_else(|p| p.into_inner());
                    if *last == current {
                        false
                    } else {
                        *last = current;
                        true
                    }
                };
                if differs {
                    shared.changed.send_replace(NetworkChange::Other);
                }
            }
        });
        Self { shared }
    }
}

impl Default for GenericLinkProvider {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait]
impl NetworkLinkProvider for GenericLinkProvider {
    /// Reads the interface list from the operating system.
    ///
    /// Loopback interfaces are excluded. Every returned link has kind
    /// `Other` and role `Unknown`, and default (all `None`) metrics.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformNetworkError`] if the operating system cannot list
    /// its interfaces.
    async fn get_links(&self) -> Result<Vec<PlatformLink>, PlatformNetworkError> {
        enumerate()
    }

    /// Subscribes to change notifications.
    ///
    /// The receiver is notified when a poll finds a different link list
    /// than the previous one. This provider cannot tell what changed, so it
    /// always sends [`NetworkChange::Other`]. Call
    /// [`get_links`](Self::get_links) to see the current state.
    fn watch(&self) -> watch::Receiver<NetworkChange> {
        self.shared.changed.subscribe()
    }

    /// Always fails: this provider cannot bind sockets to a specific link.
    ///
    /// # Errors
    ///
    /// Always returns [`PlatformNetworkError`] reporting that socket binding
    /// is unsupported.
    async fn bind_socket(
        &self,
        _socket: &socket2::Socket,
        _link_id: &LinkId,
    ) -> Result<(), PlatformNetworkError> {
        Err(PlatformNetworkError::unsupported("socket binding"))
    }
}

/// Reads the current interfaces and groups them into one [`PlatformLink`]
/// each, skipping loopback.
///
/// `if-addrs` returns one entry per address, so entries with the same link
/// id are merged. Links come back in id order and each link's addresses are
/// sorted, so equal network states always compare equal.
///
/// The link id is the adapter GUID on Windows, which survives renames, and
/// the interface name elsewhere.
///
/// # Errors
///
/// Returns [`PlatformNetworkError`] if `if-addrs` fails to list interfaces.
fn enumerate() -> Result<Vec<PlatformLink>, PlatformNetworkError> {
    let interfaces = if_addrs::get_if_addrs().map_err(|error| {
        PlatformNetworkError::new(format!("interface enumeration failed: {error}"))
    })?;

    let mut links: BTreeMap<String, PlatformLink> = BTreeMap::new();
    for iface in interfaces {
        if iface.is_loopback() {
            continue;
        }
        let (address, prefix_len) = match &iface.addr {
            if_addrs::IfAddr::V4(v4) => (IpAddr::V4(v4.ip), v4.prefixlen),
            if_addrs::IfAddr::V6(v6) => (IpAddr::V6(v6.ip), v6.prefixlen),
        };
        // Windows exposes a permanent adapter GUID, which survives renames.
        // Elsewhere the interface name is the only stable identifier.
        #[cfg(windows)]
        let id = iface.adapter_name.clone();
        #[cfg(not(windows))]
        let id = iface.name.clone();

        let state = match iface.oper_status {
            if_addrs::IfOperStatus::Up => LinkState::Up,
            if_addrs::IfOperStatus::Down
            | if_addrs::IfOperStatus::NotPresent
            | if_addrs::IfOperStatus::LowerLayerDown => LinkState::Down,
            _ => LinkState::Unknown,
        };

        links
            .entry(id.clone())
            .or_insert_with(|| PlatformLink {
                id: LinkId(id),
                name: iface.name.clone(),
                kind: LinkKind::Other,
                role: NetworkRole::Unknown,
                state,
                addresses: Vec::new(),
                metrics: LinkMetrics::default(),
            })
            .addresses
            .push(LinkAddress {
                address,
                prefix_len,
            });
    }

    let mut links: Vec<PlatformLink> = links.into_values().collect();
    for link in &mut links {
        link.addresses.sort_by_key(|a| (a.address, a.prefix_len));
    }
    Ok(links)
}
