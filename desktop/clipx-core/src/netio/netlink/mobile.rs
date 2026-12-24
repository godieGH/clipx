//! Mobile integration for Netlink.
//!
//! Android (and later iOS) networking is done by native host code that the
//! core cannot call directly. The host implements [`MobileNetwork`], a
//! small synchronous interface made of core types, and the FFI layer
//! adapts the host's own types to it. [`MobileLinkProvider`] turns that
//! into a [`NetworkLinkProvider`], so the manager treats a phone like any
//! other platform.
//!
//! This keeps every mobile platform's FFI crate thin. Conversion between
//! FFI types and core types lives there. Everything that is the same on
//! every mobile platform lives here: change notifications, running
//! blocking host calls off the async workers, waiting for host-completed
//! activations with a deadline, and the registry through which the host
//! hands its provider to [`default_provider`](super::default_provider).
//!
//! # Lifecycle
//!
//! 1. The FFI layer creates a [`MobileLinkProvider`] around its
//!    [`MobileNetwork`]. Creation calls [`MobileNetwork::attach`], which
//!    gives the host a [`MobileChangeNotifier`] for reporting changes.
//! 2. The FFI layer calls [`register_provider`], before the core starts.
//! 3. The core starts, and `default_provider` returns the registered
//!    provider instead of the generic one.
//! 4. When the core has stopped (the manager has undone its activations
//!    through the provider), the FFI layer calls
//!    [`MobileLinkProvider::detach`] and then [`unregister_provider`].
//!
//! # Activations
//!
//! Activations on a phone are often completed by the user, for example in
//! a system dialog, so they cannot be a plain return value. The host
//! receives an [`ActivationDone`] and calls it exactly once, from any
//! thread, when the operation finishes. Dropping it without calling it
//! makes the activation fail, so a host that loses track of a request
//! cannot leave the core waiting forever. The core also gives up after
//! [`ACTIVATION_TIMEOUT`]. Hosts should use a shorter deadline of their
//! own and release anything they create after the core has given up.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use socket2::Socket;
use tokio::sync::{oneshot, watch};

use super::LinkId;
use super::platform::{
    ActivationOutcome, ActivationRequest, ActivationSupport, NetworkChange, NetworkLinkProvider,
    PlatformLink, PlatformNetworkError, ProviderCapabilities, WifiRadioState,
};

/// How long the core waits for the host to finish an activation.
///
/// Generous, because the user may have to read and answer a system prompt.
pub const ACTIVATION_TIMEOUT: Duration = Duration::from_secs(120);

/// Completion callback for an activation. The host calls it exactly once.
///
/// Dropping it without calling it fails the activation.
pub type ActivationDone = Box<dyn FnOnce(Result<ActivationOutcome, PlatformNetworkError>) + Send>;

/// Reports how a Wi-Fi Direct disconnect ended.
pub type DisconnectDone = Box<dyn FnOnce(Result<(), PlatformNetworkError>) + Send>;

/// How long the host has to confirm a Wi-Fi Direct disconnect.
pub const DISCONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// Lets the host report that the network environment changed.
///
/// Like [`NetworkLinkProvider::watch`], this is a bare "something changed"
/// signal: the manager re-reads the links afterwards. It is cheap to clone
/// and safe to call from any thread, with or without a Tokio runtime.
#[derive(Clone)]
pub struct MobileChangeNotifier {
    changed: Arc<watch::Sender<NetworkChange>>,
}

impl MobileChangeNotifier {
    /// Reports a change. Use the most specific [`NetworkChange`] available.
    pub fn notify(&self, change: NetworkChange) {
        let _ = self.changed.send_replace(change);
    }
}

/// The operations the mobile host implements.
///
/// The methods are synchronous because they cross a native boundary. The
/// provider calls the blocking ones from `spawn_blocking`, so
/// implementations may take a moment, but they must not wait for the user:
/// anything that waits for the user goes through [`activate`](Self::activate).
///
/// Implementations report problems as [`PlatformNetworkError`]s and never
/// panic. Messages should say what went wrong and what the user can do.
pub trait MobileNetwork: Send + Sync {
    /// Called once when the provider is created. Keep `notifier` and call
    /// it when links change. Start any platform callbacks here.
    fn attach(&self, notifier: MobileChangeNotifier);

    /// Called after the core has stopped. Release the notifier and every
    /// platform callback and resource that is still held.
    fn detach(&self);

    /// Returns the current links. See [`NetworkLinkProvider::get_links`].
    fn links(&self) -> Result<Vec<PlatformLink>, PlatformNetworkError>;

    /// Returns the supported optional operations. Support, not permission:
    /// an operation that needs the user is still supported.
    fn capabilities(&self) -> ProviderCapabilities;

    /// Describes what `request` needs right now. See
    /// [`NetworkLinkProvider::activation_support`].
    fn activation_support(&self, request: &ActivationRequest) -> ActivationSupport;

    /// Whether the Wi-Fi radio is on. Cheap and non-blocking: the Controller
    /// asks every second.
    fn wifi_radio_state(&self) -> WifiRadioState {
        WifiRadioState::Unknown
    }

    /// See [`NetworkLinkProvider::activation_alive`].
    fn activation_alive(&self, _handle: &str) -> Option<bool> {
        None
    }

    /// See [`NetworkLinkProvider::disconnect_wifi_direct`]. Returns at once.
    /// Call `done` exactly once, when the platform has confirmed that the
    /// group is gone or that it could not be removed. Accepting the request
    /// is not completion.
    fn disconnect_wifi_direct(&self, done: DisconnectDone) {
        done(Err(PlatformNetworkError::unsupported(
            "Wi-Fi Direct disconnect",
        )))
    }

    /// Binds the socket with file descriptor `fd` to the link `link_id`.
    ///
    /// The descriptor belongs to the core. Do not close it. Return an error
    /// if the link cannot be bound to; never silently succeed.
    fn bind_socket_fd(&self, fd: i32, link_id: &LinkId) -> Result<(), PlatformNetworkError>;

    /// Starts `request` and returns immediately. Call `done` exactly once
    /// when the operation has finished, including when the user declined
    /// or the operation failed.
    fn activate(&self, request: ActivationRequest, done: ActivationDone);

    /// Undoes an activation by the handle it returned.
    fn deactivate(&self, handle: &str) -> Result<(), PlatformNetworkError>;
}

/// A [`NetworkLinkProvider`] backed by a mobile host.
pub struct MobileLinkProvider {
    native: Arc<dyn MobileNetwork>,
    changed: Arc<watch::Sender<NetworkChange>>,
}

impl MobileLinkProvider {
    /// Creates the provider and attaches the host to it.
    ///
    /// Does not need a Tokio runtime. [`MobileNetwork::attach`] is called
    /// before this returns.
    pub fn new(native: Arc<dyn MobileNetwork>) -> Self {
        let (changed, _) = watch::channel(NetworkChange::Initial);
        let changed = Arc::new(changed);
        native.attach(MobileChangeNotifier {
            changed: changed.clone(),
        });
        Self { native, changed }
    }

    /// Detaches the host, which releases its callbacks and resources.
    ///
    /// Call this after the core has stopped, because stopping the manager
    /// undoes its activations through the host.
    pub fn detach(&self) {
        self.native.detach();
    }
}

/// Runs a blocking host call on a blocking thread.
async fn blocking<T, F>(operation: F) -> Result<T, PlatformNetworkError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, PlatformNetworkError> + Send + 'static,
{
    match tokio::task::spawn_blocking(operation).await {
        Ok(result) => result,
        Err(error) => Err(PlatformNetworkError::new(format!(
            "the platform call did not finish: {error}"
        ))),
    }
}

#[async_trait::async_trait]
impl NetworkLinkProvider for MobileLinkProvider {
    async fn get_links(&self) -> Result<Vec<PlatformLink>, PlatformNetworkError> {
        let native = self.native.clone();
        blocking(move || native.links()).await
    }

    fn watch(&self) -> watch::Receiver<NetworkChange> {
        self.changed.subscribe()
    }

    async fn bind_socket(
        &self,
        socket: &Socket,
        link_id: &LinkId,
    ) -> Result<(), PlatformNetworkError> {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            let fd = socket.as_raw_fd();
            let native = self.native.clone();
            let link_id = link_id.clone();
            blocking(move || native.bind_socket_fd(fd, &link_id)).await
        }
        #[cfg(not(unix))]
        {
            let _ = (socket, link_id);
            Err(PlatformNetworkError::unsupported("socket binding"))
        }
    }

    fn requires_socket_binding(&self) -> bool {
        // A phone joins networks for the app alone, so they are never the
        // default: outgoing sockets have to be bound to reach their peers.
        true
    }

    fn capabilities(&self) -> ProviderCapabilities {
        self.native.capabilities()
    }

    fn activation_support(&self, request: &ActivationRequest) -> ActivationSupport {
        self.native.activation_support(request)
    }

    async fn wifi_radio_state(&self) -> WifiRadioState {
        self.native.wifi_radio_state()
    }

    async fn activation_alive(&self, handle: &str) -> Option<bool> {
        self.native.activation_alive(handle)
    }

    async fn disconnect_wifi_direct(&self) -> Result<(), PlatformNetworkError> {
        let (sender, receiver) = oneshot::channel();
        self.native.disconnect_wifi_direct(Box::new(move |result| {
            // The receiver is gone if the core already gave up.
            let _ = sender.send(result);
        }));
        match tokio::time::timeout(DISCONNECT_TIMEOUT, receiver).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(PlatformNetworkError::new(
                "the platform stopped handling the Wi-Fi Direct disconnect without a result",
            )),
            Err(_) => Err(PlatformNetworkError::new(
                "timed out waiting for Wi-Fi Direct to disconnect",
            )),
        }
    }

    async fn activate(
        &self,
        request: ActivationRequest,
    ) -> Result<ActivationOutcome, PlatformNetworkError> {
        let name = request.kind_name();
        let (sender, receiver) = oneshot::channel();
        let done: ActivationDone = Box::new(move |result| {
            // The receiver is gone if the core already gave up; nothing to do.
            let _ = sender.send(result);
        });
        self.native.activate(request, done);

        match tokio::time::timeout(ACTIVATION_TIMEOUT, receiver).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(PlatformNetworkError::new(format!(
                "the platform stopped handling the request to {name} without a result"
            ))),
            Err(_) => Err(PlatformNetworkError::new(format!(
                "timed out waiting for the platform to {name}"
            ))),
        }
    }

    async fn deactivate(&self, handle: &str) -> Result<(), PlatformNetworkError> {
        let native = self.native.clone();
        let handle = handle.to_string();
        blocking(move || native.deactivate(&handle)).await
    }
}

/// The provider registered by the mobile host, if any.
static REGISTERED: Mutex<Option<Arc<dyn NetworkLinkProvider>>> = Mutex::new(None);

fn registered() -> std::sync::MutexGuard<'static, Option<Arc<dyn NetworkLinkProvider>>> {
    REGISTERED.lock().unwrap_or_else(|p| p.into_inner())
}

/// Registers the provider that [`default_provider`](super::default_provider)
/// returns on mobile builds. Call it before the core starts.
///
/// Replaces any provider registered earlier.
pub fn register_provider(provider: Arc<dyn NetworkLinkProvider>) {
    *registered() = Some(provider);
}

/// Returns the registered provider, if there is one.
pub fn registered_provider() -> Option<Arc<dyn NetworkLinkProvider>> {
    registered().clone()
}

/// Removes `provider` from the registry, but only if it is the one
/// currently registered.
///
/// The check matters when a host restarts the core: a late stop of the old
/// instance must not remove the provider of the new one.
pub fn unregister_provider<P: NetworkLinkProvider + 'static>(provider: &Arc<P>) {
    let mut slot = registered();
    let ours = Arc::as_ptr(provider) as *const ();
    let is_current = slot
        .as_ref()
        .is_some_and(|current| std::ptr::eq(Arc::as_ptr(current) as *const (), ours));
    if is_current {
        *slot = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host that records its notifier and answers activations as told.
    struct FakeHost {
        notifier: Mutex<Option<MobileChangeNotifier>>,
        answer: Mutex<Option<Result<ActivationOutcome, PlatformNetworkError>>>,
        detached: Mutex<bool>,
    }

    impl FakeHost {
        fn new(answer: Option<Result<ActivationOutcome, PlatformNetworkError>>) -> Arc<Self> {
            Arc::new(Self {
                notifier: Mutex::new(None),
                answer: Mutex::new(answer),
                detached: Mutex::new(false),
            })
        }
    }

    impl MobileNetwork for FakeHost {
        fn attach(&self, notifier: MobileChangeNotifier) {
            *self.notifier.lock().unwrap() = Some(notifier);
        }

        fn detach(&self) {
            *self.detached.lock().unwrap() = true;
        }

        fn links(&self) -> Result<Vec<PlatformLink>, PlatformNetworkError> {
            Ok(Vec::new())
        }

        fn capabilities(&self) -> ProviderCapabilities {
            ProviderCapabilities {
                can_enable_wifi: true,
                ..ProviderCapabilities::default()
            }
        }

        fn activation_support(&self, request: &ActivationRequest) -> ActivationSupport {
            match request {
                ActivationRequest::EnableWifi => ActivationSupport {
                    requires_user_interaction: true,
                    ..ActivationSupport::immediate()
                },
                _ => ActivationSupport::unsupported("no"),
            }
        }

        fn bind_socket_fd(&self, _fd: i32, _link_id: &LinkId) -> Result<(), PlatformNetworkError> {
            Err(PlatformNetworkError::unsupported("socket binding"))
        }

        fn activate(&self, _request: ActivationRequest, done: ActivationDone) {
            // Complete right away if there is an answer; otherwise drop
            // `done` without calling it, like a host that lost the request.
            if let Some(answer) = self.answer.lock().unwrap().take() {
                done(answer);
            }
        }

        fn deactivate(&self, _handle: &str) -> Result<(), PlatformNetworkError> {
            Ok(())
        }
    }

    fn outcome() -> ActivationOutcome {
        ActivationOutcome {
            handle: "h".to_string(),
            credentials: None,
            changed_system: true,
        }
    }

    #[tokio::test]
    async fn activation_result_reaches_the_caller() {
        let host = FakeHost::new(Some(Ok(outcome())));
        let provider = MobileLinkProvider::new(host);
        assert_eq!(
            provider.activate(ActivationRequest::EnableWifi).await,
            Ok(outcome())
        );
    }

    #[tokio::test]
    async fn failure_from_the_host_reaches_the_caller() {
        let host = FakeHost::new(Some(Err(PlatformNetworkError::new("declined by the user"))));
        let provider = MobileLinkProvider::new(host);
        let error = provider
            .activate(ActivationRequest::EnableWifi)
            .await
            .unwrap_err();
        assert!(error.0.contains("declined"));
    }

    #[tokio::test]
    async fn dropped_completion_fails_instead_of_hanging() {
        let host = FakeHost::new(None);
        let provider = MobileLinkProvider::new(host);
        let error = provider
            .activate(ActivationRequest::EnableWifi)
            .await
            .unwrap_err();
        assert!(error.0.contains("without a result"));
    }

    #[tokio::test]
    async fn host_notifications_wake_watchers() {
        let host = FakeHost::new(None);
        let provider = MobileLinkProvider::new(host.clone());
        let mut changes = provider.watch();
        assert_eq!(*changes.borrow_and_update(), NetworkChange::Initial);

        let notifier = host.notifier.lock().unwrap().clone().unwrap();
        notifier.notify(NetworkChange::WifiConnected);
        assert!(changes.has_changed().unwrap());
        assert_eq!(*changes.borrow_and_update(), NetworkChange::WifiConnected);
    }

    #[test]
    fn capabilities_and_support_come_from_the_host() {
        let host = FakeHost::new(None);
        let provider = MobileLinkProvider::new(host.clone());
        assert!(provider.capabilities().can_enable_wifi);
        assert!(
            provider
                .activation_support(&ActivationRequest::EnableWifi)
                .requires_user_interaction
        );
        assert!(
            !provider
                .activation_support(&ActivationRequest::StartHotspot {
                    band: crate::netio::netlink::platform::HotspotBand::Auto,
                })
                .is_supported()
        );
        provider.detach();
        assert!(*host.detached.lock().unwrap());
    }

    #[test]
    fn registry_only_unregisters_the_current_provider() {
        let first = Arc::new(MobileLinkProvider::new(FakeHost::new(None)));
        let second = Arc::new(MobileLinkProvider::new(FakeHost::new(None)));

        register_provider(first.clone());
        assert!(registered_provider().is_some());

        // A late stop of an older instance leaves the newer one in place.
        register_provider(second.clone());
        unregister_provider(&first);
        assert!(registered_provider().is_some());

        unregister_provider(&second);
        assert!(registered_provider().is_none());
    }
}
