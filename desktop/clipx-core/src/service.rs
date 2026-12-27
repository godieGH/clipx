use crate::{
    clipboard::manager::{ClipboardManager, ClipboardOutbound},
    controller::{ControllerHandle, ControllerSettings, CoreController},
    device,
    netio::{self, discovery::DiscoveryObservation, netlink::NetworkLinkManager},
    platform::{ClipboardSink, CoreEvent, CoreEventListener},
};

/// Runtime lifecycle state for the core clipboard service.
#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
use crate::platform::ArboardClipboardSink;
use device::identity::DeviceIdentity;
use std::sync::Arc;
use tokio::{
    sync::{broadcast, mpsc, watch},
    task::JoinHandle,
};

#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
use tokio::signal;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ServiceState {
    #[default]
    Stopped,
    Running,
    Stopping,
}

/// Central coordinator for the desktop clipboard engine.
///
/// The service owns the main task graph used for clipboard watching, discovery,
/// device coordination, and shutdown orchestration.
pub struct CoreService {
    state: ServiceState,
    #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
    shutdown_tx: Option<watch::Sender<bool>>,
    #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
    tasks: Vec<JoinHandle<()>>,
}

impl Default for CoreService {
    fn default() -> Self {
        Self {
            state: ServiceState::Stopped,
            #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
            shutdown_tx: None,
            #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
            tasks: vec![],
        }
    }
}

impl CoreService {
    /// Creates a new service in the stopped state.
    pub fn new() -> Self {
        Self::default()
    }

    #[allow(unused)]
    /// Returns the latest lifecycle state of the service.
    pub fn state(&self) -> ServiceState {
        self.state
    }

    /// Marks the service as running and activates the internal task graph.
    pub fn start(&mut self) {
        self.state = ServiceState::Running;
    }

    /// Requests a graceful shutdown transition.
    pub fn stop(&mut self) {
        self.state = ServiceState::Stopping;
    }

    /// Resets the service back to the stopped state after shutdown completes.
    pub fn finish_stop(&mut self) {
        self.state = ServiceState::Stopped;
    }

    /// Starts the core, creates and manage all core tasks
    /// This is only available on desktop builds — it is the entry point to make
    /// the entire core up and running
    #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
    pub async fn run(mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.start();
        tracing::info!("Core service starting");

        let clipboard_sink = ArboardClipboardSink::new();
        // The native engine stays as the fallback: it is used whenever no UI has
        // attached to show prompts itself.
        let notification_engine = crate::notification::ipc_engine::IpcNotificationEngine::new(
            crate::notification::NotificationEngine::new(),
        );
        let prompt_hub = notification_engine.hub();
        let (
            tasks,
            shutdown_tx,
            clipboard_cmd_tx,
            device_tx,
            core_events_tx,
            _network_link_manager,
            controller,
        ) = spawn_core_tasks(clipboard_sink, notification_engine.clone(), None)?;
        self.tasks = tasks;
        tracing::debug!(tasks = self.tasks.len(), "core task graph spawned");
        self.shutdown_tx = Some(shutdown_tx.clone());

        let (stop_tx, mut stop_rx) = mpsc::unbounded_channel::<()>();

        let mut ipc_service = netio::ipc::IpcService::new(
            "clipx",
            shutdown_tx.subscribe(),
            device_tx,
            clipboard_cmd_tx,
            core_events_tx,
            stop_tx,
            prompt_hub,
            controller,
        );
        self.tasks
            .push(tokio::spawn(async move { ipc_service.start().await }));

        tokio::select! {
            r = signal::ctrl_c() => { r?; }
            _ = stop_rx.recv() => {
                tracing::info!("Shutdown requested over IPC");
                // let the Shutdown reply flush before the sockets close
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }
        }

        self.stop();
        self.shutdown().await;
        Ok(())
    }

    /// Desktops use this as shutdown lifecycle hook
    ///
    /// Ensures that all other parts of the core are completed; The `CoreService`
    /// broadcasts a shutdown signal to all other tasks/services
    /// and waits for them to wrap it up, clean or release resources for a graceful shutdown
    #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
    async fn shutdown(&mut self) {
        tracing::info!(tasks = self.tasks.len(), "core service shutdown started");
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(true);
        }

        for (task_index, task) in self.tasks.drain(..).enumerate() {
            match task.await {
                Ok(()) => tracing::trace!(task_index, "core task stopped cleanly"),
                Err(error) => tracing::warn!(task_index, %error, "core task did not stop cleanly"),
            }
        }

        self.finish_stop();
        tracing::info!("Core service stopped");
    }
}

/// Constructs the main task graph used by the clipboard runtime.
///
/// This helper wires clipboard observation, peer discovery, device management,
/// transport, and event forwarding into a single set of Tokio tasks.
pub fn spawn_core_tasks<S, N>(
    clipboard_sink: S,
    notification_engine: N,
    core_events: Option<Arc<dyn CoreEventListener>>,
) -> Result<
    (
        Vec<JoinHandle<()>>,
        watch::Sender<bool>,
        mpsc::UnboundedSender<crate::clipboard::manager::ClipboardCommand>,
        mpsc::UnboundedSender<crate::device::manager::DeviceCommands>,
        broadcast::Sender<CoreEvent>,
        NetworkLinkManager,
        ControllerHandle,
    ),
    Box<dyn std::error::Error + Send + Sync>,
>
where
    S: ClipboardSink + 'static,
    N: crate::notification::platform::NotificationEngine + Clone + Send + Sync + 'static,
{
    let mut tasks = Vec::<JoinHandle<()>>::new();
    tracing::debug!("constructing core task graph");
    device::config::apply_pending_identity_reset()?;
    let settings = device::settings::SettingsStore::load(device::config::settings_path());
    device::config::set_preferred_ws_port(settings.get().port);
    let identity = Arc::new(DeviceIdentity::load_or_create(
        device::config::identity_key_path(),
    )?);
    let (shutdown_tx, shutdown_rx) = watch::channel(false);

    let (clipboard_cmd_tx, clipboard_cmd_rx) = mpsc::unbounded_channel();
    let (clipboard_out_tx, clipboard_out_rx) = mpsc::unbounded_channel::<ClipboardOutbound>();
    let (discovered_tx, discovered_rx) = mpsc::unbounded_channel();
    let (device_tx, device_rx) = mpsc::unbounded_channel();
    let (transport_tx, transport_rx) = mpsc::unbounded_channel();
    let (peer_event_tx, peer_event_rx) = mpsc::unbounded_channel();
    let (core_events_tx, _) = broadcast::channel::<CoreEvent>(32);
    let (observations_tx, observations_rx) = mpsc::unbounded_channel::<DiscoveryObservation>();

    // Local network links. `default_provider` is the only place an OS-specific
    // provider replaces the generic one. Subscribe before the monitor starts so
    // no event is missed.
    let network_link_manager =
        netio::netlink::NetworkLinkManager::new(netio::netlink::default_provider());
    let link_events_for_device_manager = network_link_manager.subscribe();
    tasks.push(network_link_manager.spawn(shutdown_rx.clone()));

    // The Controller observes the links and discovery and decides what the
    // user should be told. It acts only when the user asks it to.
    let (controller_task, controller) = CoreController::spawn(
        network_link_manager.clone(),
        observations_rx,
        core_events_tx.clone(),
        shutdown_rx.clone(),
        ControllerSettings::default(),
        // No automatic behaviour is shipped yet; policies plug in here.
        Vec::new(),
    );
    tasks.push(controller_task);

    // Bind synchronously, before discovery or the device manager exist, so
    // the effective WS port is recorded before anything can read it.
    let transport = crate::netio::transport::Transport::create_transport(
        shutdown_rx.clone(),
        transport_rx,
        peer_event_tx,
        &identity,
        Some(network_link_manager.clone()),
    )
    .expect("websocket listener failed bind");
    tracing::trace!("spawning transport task");
    tasks.push(tokio::spawn(async move {
        transport.run().await;
    }));

    const MAX_CLIPBOARD_HISTORY: usize = 200;
    let clipboard_manager = ClipboardManager::new(
        device::config::clipboard_history_path(),
        MAX_CLIPBOARD_HISTORY,
        notification_engine.clone(),
        clipboard_sink,
        clipboard_out_tx,
        core_events_tx.clone(),
    )
    .with_settings(settings.clone());
    tracing::trace!("spawning clipboard manager task");
    let shutdown_for_clipboard = shutdown_rx.clone();
    tasks.push(tokio::spawn(async move {
        clipboard_manager
            .run(shutdown_for_clipboard, clipboard_cmd_rx)
            .await;
    }));

    // Discovery is best-effort: a busy UDP port (for example another core on
    // a shared network namespace) must not take the whole core down. Without
    // discovery the core still starts; IPC and the transport stay up.
    let mut status_rx = network_link_manager.watch_status();
    let mut shutdown_for_discovery = shutdown_rx.clone();
    let discovery_network_link_manager = network_link_manager.clone();
    let identity_for_discovery = identity.clone();
    tasks.push(tokio::spawn(async move {
        // Wait until at least one usable network link exists.
        tracing::debug!("Discovery waiting for a ready network link");
        let ready = tokio::select! {
            result = status_rx.wait_for(|status| {
                *status == netio::netlink::NetworkStatus::HasReadyLink
            }) => result.is_ok(),
            _ = shutdown_for_discovery.wait_for(|shutdown| *shutdown) => false,
        };

        if !ready || *shutdown_for_discovery.borrow() {
            return;
        }

        tracing::info!("Network link ready; starting UDP discovery");
        match netio::discovery::spawn(
            shutdown_for_discovery.clone(),
            identity_for_discovery,
            discovery_network_link_manager,
            discovered_tx,
            observations_tx.clone(),
        ) {
            Ok(discovery_tasks) => {
                tracing::debug!(tasks = discovery_tasks.len(), "UDP discovery tasks started");
                let _ = observations_tx.send(DiscoveryObservation::Started);

                for task in discovery_tasks {
                    if let Err(error) = task.await {
                        tracing::warn!(%error, "UDP discovery task failed");
                    }
                }
            }
            Err(error) => {
                tracing::warn!(
                    %error,
                    "UDP discovery unavailable (port 9999 in use?); running without auto-discovery"
                );
                // Tell the Controller, so it does not take silence for a quiet network.
                let _ = observations_tx.send(DiscoveryObservation::Unavailable);
            }
        }
    }));

    // Wi-Fi Direct between Windows PCs. The provider only reports Clipx
    // devices, and only while the user's search is running.
    #[cfg(windows)]
    {
        use netio::netlink::platform::ActivationRequest;
        let manager = network_link_manager.clone();
        let mut shutdown = shutdown_rx.clone();
        tasks.push(tokio::spawn(async move {
            let mut attempts = std::collections::HashMap::<String, u8>::new();
            loop {
                tokio::select! {
                    () = tokio::time::sleep(std::time::Duration::from_secs(2)) => {}
                    _ = shutdown.wait_for(|stop| *stop) => break,
                }
                let Ok(snapshot) = manager.p2p_snapshot().await else {
                    continue;
                };
                if snapshot.peers.is_empty() && snapshot.incoming_requests.is_empty() {
                    attempts.clear();
                    continue;
                }
                let request = if let Some(incoming) = snapshot.incoming_requests.into_iter().next()
                {
                    ActivationRequest::AcceptWifiDirectRequest(incoming.id)
                } else {
                    let Some(peer) = snapshot
                        .peers
                        .into_iter()
                        .find(|peer| attempts.get(&peer.id.0).copied().unwrap_or(0) < 3)
                    else {
                        continue;
                    };
                    *attempts.entry(peer.id.0.clone()).or_default() += 1;
                    ActivationRequest::ConnectWifiDirectPeer(peer.id)
                };
                match manager.activate(request).await {
                    Ok(_) => tracing::info!("Wi-Fi Direct connected"),
                    Err(error) => tracing::warn!(%error, "Wi-Fi Direct could not connect"),
                }
            }
        }));
    }

    #[cfg(windows)]
    tasks.push(netio::p2p_windows::spawn(
        shutdown_rx.clone(),
        hex::encode(identity.get_this_device_fingerprint()),
        device_tx.clone(),
    ));

    let device_manager = crate::device::manager::DeviceManager::new(
        device::config::trusted_devices_path(),
        identity,
        Some(transport_tx),
        notification_engine,
        clipboard_cmd_tx.clone(),
        core_events_tx.clone(),
    )
    .with_settings(settings);
    tracing::trace!("spawning device manager task");
    let shutdown_for_device_manager = shutdown_rx.clone();
    let clipboard_cmd_tx_for_device_manager = clipboard_cmd_tx.clone();
    tasks.push(tokio::spawn(async move {
        device_manager
            .run(
                shutdown_for_device_manager,
                discovered_rx,
                device_rx,
                peer_event_rx,
                clipboard_out_rx,
                clipboard_cmd_tx_for_device_manager.clone(),
                link_events_for_device_manager,
            )
            .await;
    }));

    if let Some(events) = core_events {
        let mut events_rx = core_events_tx.subscribe();
        let mut shutdown_for_events = shutdown_rx.clone();
        tasks.push(tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = shutdown_for_events.changed() => {
                        if *shutdown_for_events.borrow() { break; }
                    }
                    result = events_rx.recv() => {
                        match result {
                            Ok(event) => match event {
                                crate::platform::CoreEvent::DevicesChanged => events.on_device_change(),
                                crate::platform::CoreEvent::ClipboardChanged => events.on_clipboard_change(),
                                crate::platform::CoreEvent::NetworkGuidanceChanged => {
                                    events.on_network_guidance_change()
                                }
                                crate::platform::CoreEvent::PairingChanged { device_id, state, message } => {
                                    let state = match state {
                                        crate::platform::PairingEventState::Started => 0,
                                        crate::platform::PairingEventState::Failed => 1,
                                        crate::platform::PairingEventState::Succeeded => 2,
                                    };
                                    events.on_pairing_change(device_id, state, message);
                                }
                                crate::platform::CoreEvent::FileTransferChanged { entry_id, file_id, file_name, direction, done, total, state, message, device_id, device_name, can_pause } => {
                                    events.on_file_transfer(entry_id, file_id, file_name, direction, done, total, state, message, device_id, device_name, can_pause);
                                }
                            },
                            Err(broadcast::error::RecvError::Lagged(count)) => {
                                tracing::debug!(missed_events = count, "platform event listener lagged");
                                continue;
                            }
                            Err(broadcast::error::RecvError::Closed) => break,
                        }
                    }
                }
            }
        }));
    }

    Ok((
        tasks,
        shutdown_tx,
        clipboard_cmd_tx,
        device_tx,
        core_events_tx,
        network_link_manager,
        controller,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_state_transitions_cleanly() {
        let mut service = CoreService::new();

        assert_eq!(service.state(), ServiceState::Stopped);

        service.start();
        assert_eq!(service.state(), ServiceState::Running);

        service.stop();
        assert_eq!(service.state(), ServiceState::Stopping);

        service.finish_stop();
        assert_eq!(service.state(), ServiceState::Stopped);
    }
}
