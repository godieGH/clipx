//! The Core Controller: the part of the core that decides when the user
//! needs to be told something about the network, and what they can do about
//! it.
//!
//! See `CORE_CONTROLLER_POLICY.md` for the rules this follows. In short:
//!
//! * It **coordinates, it does not own.** It reads links from the
//!   [`NetworkLinkManager`], hears facts from discovery
//!   ([`DiscoveryObservation`]), and asks the manager to act. It opens no
//!   sockets and calls no OS API.
//! * It **only reports and offers.** Every network change here is something
//!   the user asked for by pressing a button. There is no automation yet, so
//!   the authority rules for automated requests (policy section 7.3) are not
//!   needed yet: when automation is added, the activation path must carry the
//!   request's origin first.
//! * It **says what was observed**, never that nothing exists.
//!
//! # What it reports
//!
//! [`NetworkGuidance`] is the one thing the UI needs. Its state is:
//!
//! * [`GuidanceState::NoNetwork`]: no usable local-network link for a
//!   settle period. The user can turn Wi-Fi on, host a network, or join one.
//! * [`GuidanceState::QuietNetwork`]: there are usable links, but no ClipX
//!   announcement was heard on any of them for a while.
//! * [`GuidanceState::Hosting`]: ClipX hosts a network and shows the join
//!   details until a device is heard.
//! * [`GuidanceState::None`]: nothing to say. This is also the state while
//!   nobody is looking at the UI, or when silence would mean nothing
//!   (discovery is not running).
//!
//! The decision is a plain state machine ([`ControllerState`]) that takes the
//! current time as an argument, so it is tested without a runtime or a clock.
//! [`CoreController`] feeds it and publishes the result.

use std::collections::HashMap;
use std::fmt;
use std::time::{Duration, Instant};

use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinHandle;

use crate::netio::discovery::DiscoveryObservation;
use crate::netio::netlink::platform::{ActivationRequest, JoinCredentials, SupportStatus};
use crate::netio::netlink::{LinkId, LinkKind, LinkReadiness, NetworkLink, NetworkLinkManager};
use crate::platform::CoreEvent;

/// Timings the Controller uses. Constants for now; they become user settings
/// when the core has a settings store.
#[derive(Debug, Clone, Copy)]
pub struct ControllerSettings {
    /// How long there must be no usable link before it counts as lost. Keeps a
    /// flapping connection, or the first moments after startup, from showing
    /// guidance.
    pub settle: Duration,
    /// How long a usable link must stay silent before the Controller says no
    /// announcement was heard on it. Announcements go out every couple of
    /// seconds, so this is many missed ones.
    pub quiet_after: Duration,
    /// How long to wait after Wi-Fi was turned on for a network to appear
    /// before saying Wi-Fi is on but nothing connected.
    pub wifi_wait: Duration,
    /// How often the Controller re-reads the links and re-evaluates.
    pub tick: Duration,
}

impl Default for ControllerSettings {
    fn default() -> Self {
        Self {
            settle: Duration::from_secs(3),
            quiet_after: Duration::from_secs(20),
            wifi_wait: Duration::from_secs(15),
            tick: Duration::from_secs(1),
        }
    }
}

/// What the user should currently be told about the network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GuidanceState {
    /// Nothing to tell.
    #[default]
    None,
    /// No usable local-network link.
    NoNetwork,
    /// Usable links, but no announcement heard on them.
    QuietNetwork,
    /// ClipX hosts a network and waits for a device to join.
    Hosting,
}

/// A usable local-network link, as the user is told about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuidanceLink {
    pub name: String,
    /// `Other` means the platform could not classify it: the UI must not name
    /// a medium for it.
    pub kind: LinkKind,
}

/// The network ClipX hosts. Carries a password.
#[derive(Clone, PartialEq, Eq)]
pub struct HostedNetwork {
    pub ssid: String,
    pub passphrase: String,
}

// A derived Debug would put the password in the logs.
impl fmt::Debug for HostedNetwork {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostedNetwork")
            .field("ssid", &self.ssid)
            .field("passphrase", &"<hidden>")
            .finish()
    }
}

/// Which action is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionKind {
    EnableWifi,
    StartGroup,
    StopGroup,
    Join,
    ShowGroup,
    HideGroup,
}

impl ActionKind {
    /// The name used on the wire and in logs.
    pub fn as_str(self) -> &'static str {
        match self {
            ActionKind::EnableWifi => "enable_wifi",
            ActionKind::StartGroup => "start_group",
            ActionKind::StopGroup => "stop_group",
            ActionKind::Join => "join",
            ActionKind::ShowGroup => "show_group",
            ActionKind::HideGroup => "hide_group",
        }
    }
}

/// Something the user asked ClipX to do about the network.
#[derive(Clone)]
pub enum NetworkAction {
    /// Turn the Wi-Fi radio on. There is deliberately no "turn off".
    EnableWifi,
    /// Host a legacy Wi-Fi Direct group and show its join details.
    StartGroup,
    /// Stop the group ClipX is hosting.
    StopGroup,
    /// Show the join details of the group ClipX already hosts, again. They
    /// stay up until [`NetworkAction::HideGroup`].
    ShowGroup,
    /// Close the join details. The group itself keeps running.
    HideGroup,
    /// Join a network with the given credentials.
    Join { ssid: String, passphrase: String },
}

impl NetworkAction {
    pub fn kind(&self) -> ActionKind {
        match self {
            NetworkAction::EnableWifi => ActionKind::EnableWifi,
            NetworkAction::StartGroup => ActionKind::StartGroup,
            NetworkAction::StopGroup => ActionKind::StopGroup,
            NetworkAction::ShowGroup => ActionKind::ShowGroup,
            NetworkAction::HideGroup => ActionKind::HideGroup,
            NetworkAction::Join { .. } => ActionKind::Join,
        }
    }
}

// A derived Debug would put the password in the logs.
impl fmt::Debug for NetworkAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "NetworkAction::{}", self.kind().as_str())
    }
}

/// Everything the UI needs to show network guidance.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NetworkGuidance {
    pub state: GuidanceState,
    /// What this platform can do, so only real options are offered. These say
    /// "supported", which can still need the user (a system prompt) or fail.
    pub can_enable_wifi: bool,
    pub can_host_group: bool,
    pub can_join_network: bool,
    /// The usable links. Empty when there are none.
    pub links: Vec<GuidanceLink>,
    /// The action in progress.
    pub busy: Option<ActionKind>,
    /// Why the last action did not work.
    pub last_error: Option<String>,
    /// Wi-Fi was turned on, but no network appeared in time.
    pub wifi_on_no_network: bool,
    /// Wi-Fi was just turned on and the core is waiting for it to connect to
    /// a network, so the UI can show that something is happening.
    pub waiting_for_network: bool,
    /// ClipX already hosts a group. Its join details can be shown again, so
    /// the UI offers that instead of creating another.
    pub group_exists: bool,
    /// Set only while the state is [`GuidanceState::Hosting`].
    pub hosted: Option<HostedNetwork>,
}

/// A link that can carry local peer traffic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsableLink {
    pub id: LinkId,
    pub name: String,
    pub kind: LinkKind,
}

/// Returns `true` for link kinds that cannot reach local peers.
///
/// A device whose only ready link is a VPN tunnel or cellular is, for ClipX,
/// in the same position as one with no link (policy section 8.1). `Other`
/// counts as usable: the provider could not classify it, and claiming there
/// is no network because of that would be wrong.
fn cannot_carry_local_peers(kind: LinkKind) -> bool {
    matches!(kind, LinkKind::Cellular | LinkKind::Tunnel)
}

/// Picks the usable links out of the manager's snapshot.
pub fn usable_links(links: &[NetworkLink]) -> Vec<UsableLink> {
    links
        .iter()
        .filter(|l| l.readiness == LinkReadiness::Ready && !cannot_carry_local_peers(l.kind))
        .map(|l| UsableLink {
            id: l.id.clone(),
            name: l.name.clone(),
            kind: l.kind,
        })
        .collect()
}

/// What the Controller knows about discovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiscoveryHealth {
    /// Not reported yet. Discovery starts once a link is ready.
    Unknown,
    Started(Instant),
    /// Never going to hear anything, so silence is no evidence.
    Unavailable,
}

struct Hosting {
    handle: String,
    network: HostedNetwork,
    /// A device was heard after hosting began: the join worked, so the join
    /// details close by themselves.
    heard: bool,
    /// The user asked to see the details again, so they stay up until the
    /// user closes them, however many announcements arrive.
    pinned: bool,
}

/// The decision logic, without any runtime. Feed it facts and the time, and
/// ask what to say.
pub struct ControllerState {
    settings: ControllerSettings,
    usable: Vec<UsableLink>,
    /// When each usable link became usable.
    link_since: HashMap<LinkId, Instant>,
    /// When there last stopped being a usable link. `None` while there is one.
    no_link_since: Option<Instant>,
    discovery: DiscoveryHealth,
    last_heard: HashMap<LinkId, Instant>,
    /// An announcement arrived that no known link accounts for. It could have
    /// come in on any of them, so it counts for all.
    last_heard_unattributed: Option<Instant>,
    ui_visible: bool,
    hosting: Option<Hosting>,
    busy: Option<ActionKind>,
    last_error: Option<String>,
    wifi_enabled_at: Option<Instant>,
}

impl ControllerState {
    /// Starts at `now` with no usable link known yet. The settle window
    /// applies from here, so a slow first snapshot is not a lost network.
    pub fn new(settings: ControllerSettings, now: Instant) -> Self {
        Self {
            settings,
            usable: Vec::new(),
            link_since: HashMap::new(),
            no_link_since: Some(now),
            discovery: DiscoveryHealth::Unknown,
            last_heard: HashMap::new(),
            last_heard_unattributed: None,
            ui_visible: false,
            hosting: None,
            busy: None,
            last_error: None,
            wifi_enabled_at: None,
        }
    }

    /// Records the current usable links.
    pub fn set_links(&mut self, now: Instant, usable: Vec<UsableLink>) {
        self.link_since
            .retain(|id, _| usable.iter().any(|l| &l.id == id));
        self.last_heard
            .retain(|id, _| usable.iter().any(|l| &l.id == id));
        for link in &usable {
            self.link_since.entry(link.id.clone()).or_insert(now);
        }
        if usable.is_empty() {
            if self.no_link_since.is_none() {
                self.no_link_since = Some(now);
            }
        } else {
            self.no_link_since = None;
            // A network appeared, so Wi-Fi did what it was turned on for.
            self.wifi_enabled_at = None;
        }
        self.usable = usable;
    }

    /// Records something discovery reported.
    pub fn observe(&mut self, now: Instant, observation: DiscoveryObservation) {
        match observation {
            DiscoveryObservation::Started => self.discovery = DiscoveryHealth::Started(now),
            DiscoveryObservation::Unavailable => self.discovery = DiscoveryHealth::Unavailable,
            DiscoveryObservation::Heard { link } => {
                match link {
                    Some(id) => {
                        self.last_heard.insert(id, now);
                    }
                    None => self.last_heard_unattributed = Some(now),
                }
                if let Some(hosting) = &mut self.hosting {
                    hosting.heard = true;
                }
            }
        }
    }

    pub fn set_ui_visible(&mut self, visible: bool) {
        self.ui_visible = visible;
    }

    pub fn set_busy(&mut self, busy: Option<ActionKind>) {
        self.busy = busy;
        if busy.is_some() {
            self.last_error = None;
        }
    }

    pub fn busy(&self) -> Option<ActionKind> {
        self.busy
    }

    pub fn set_error(&mut self, message: impl Into<String>) {
        self.last_error = Some(message.into());
    }

    /// Wi-Fi was turned on at `now`.
    pub fn wifi_enabled(&mut self, now: Instant) {
        self.wifi_enabled_at = Some(now);
    }

    pub fn start_hosting(&mut self, handle: String, network: HostedNetwork) {
        self.hosting = Some(Hosting {
            handle,
            network,
            heard: false,
            pinned: false,
        });
    }

    /// Stops hosting and returns the handle that was used to start it.
    pub fn stop_hosting(&mut self) -> Option<String> {
        self.hosting.take().map(|h| h.handle)
    }

    pub fn hosting_handle(&self) -> Option<&str> {
        self.hosting.as_ref().map(|h| h.handle.as_str())
    }

    /// Pins the join details open. Returns `false` if there is no group.
    pub fn show_group(&mut self) -> bool {
        match &mut self.hosting {
            Some(hosting) => {
                hosting.pinned = true;
                true
            }
            None => false,
        }
    }

    /// Closes the join details. The group itself is left alone.
    pub fn hide_group(&mut self) {
        if let Some(hosting) = &mut self.hosting {
            hosting.pinned = false;
            hosting.heard = true;
        }
    }

    /// Every usable link has been silent for the quiet period, and discovery
    /// is running, so the silence means something.
    fn all_links_quiet(&self, now: Instant) -> bool {
        let DiscoveryHealth::Started(started) = self.discovery else {
            return false;
        };
        if self.usable.is_empty() {
            return false;
        }
        self.usable.iter().all(|link| {
            let mut baseline = started;
            if let Some(since) = self.link_since.get(&link.id) {
                baseline = baseline.max(*since);
            }
            if let Some(heard) = self.last_heard.get(&link.id) {
                baseline = baseline.max(*heard);
            }
            if let Some(heard) = self.last_heard_unattributed {
                baseline = baseline.max(heard);
            }
            now.saturating_duration_since(baseline) >= self.settings.quiet_after
        })
    }

    /// Decides what to tell the user. `can_*` come from the provider.
    pub fn evaluate(
        &self,
        now: Instant,
        can_enable_wifi: bool,
        can_host_group: bool,
        can_join_network: bool,
    ) -> NetworkGuidance {
        let no_network = self.usable.is_empty()
            && self
                .no_link_since
                .is_some_and(|since| now.saturating_duration_since(since) >= self.settings.settle);
        let hosting_visible = self.hosting.as_ref().is_some_and(|h| !h.heard || h.pinned);

        let state = if !self.ui_visible {
            // Nobody is looking: stay quiet.
            GuidanceState::None
        } else if hosting_visible {
            GuidanceState::Hosting
        } else if no_network {
            GuidanceState::NoNetwork
        } else if self.all_links_quiet(now) {
            GuidanceState::QuietNetwork
        } else {
            GuidanceState::None
        };

        // After Wi-Fi was turned on, there are two phases while no network
        // shows up: first waiting (the phone or PC may still auto-connect),
        // then giving up and saying so.
        let since_wifi_on = self
            .wifi_enabled_at
            .map(|at| now.saturating_duration_since(at));
        let wifi_on_no_network = state == GuidanceState::NoNetwork
            && since_wifi_on.is_some_and(|d| d >= self.settings.wifi_wait);
        let waiting_for_network = state == GuidanceState::NoNetwork
            && since_wifi_on.is_some_and(|d| d < self.settings.wifi_wait);

        let hosted = match (state, &self.hosting) {
            (GuidanceState::Hosting, Some(h)) => Some(h.network.clone()),
            _ => None,
        };

        NetworkGuidance {
            state,
            can_enable_wifi,
            can_host_group,
            can_join_network,
            links: if state == GuidanceState::None {
                Vec::new()
            } else {
                self.usable
                    .iter()
                    .map(|l| GuidanceLink {
                        name: l.name.clone(),
                        kind: l.kind,
                    })
                    .collect()
            },
            busy: self.busy,
            last_error: self.last_error.clone(),
            wifi_on_no_network,
            waiting_for_network,
            group_exists: self.hosting.is_some(),
            hosted,
        }
    }
}

/// What can be sent to the Controller.
pub enum ControllerCommand {
    /// The UI says whether the user can currently see it.
    UiVisible(bool),
    /// The user asked for a network action. The reply says whether it was
    /// accepted; the outcome shows up in the guidance.
    Action {
        action: NetworkAction,
        reply: oneshot::Sender<Result<(), String>>,
    },
}

/// How the rest of the core talks to the Controller. Cheap to clone.
#[derive(Clone)]
pub struct ControllerHandle {
    commands: mpsc::UnboundedSender<ControllerCommand>,
    guidance: watch::Receiver<NetworkGuidance>,
}

impl ControllerHandle {
    /// A handle to no controller, for tests of the components that hold one:
    /// the guidance is empty and every action is refused.
    #[cfg(test)]
    pub(crate) fn detached() -> Self {
        let (commands, _) = mpsc::unbounded_channel();
        let (_, guidance) = watch::channel(NetworkGuidance::default());
        Self { commands, guidance }
    }

    /// The guidance right now.
    pub fn guidance(&self) -> NetworkGuidance {
        self.guidance.borrow().clone()
    }

    /// Tells the Controller whether the user can see the UI.
    pub fn set_ui_visible(&self, visible: bool) {
        let _ = self.commands.send(ControllerCommand::UiVisible(visible));
    }

    /// Asks for a network action on the user's behalf. Returns as soon as it
    /// is accepted or refused; it does not wait for the action to finish.
    pub async fn request_action(&self, action: NetworkAction) -> Result<(), String> {
        let (reply, answer) = oneshot::channel();
        self.commands
            .send(ControllerCommand::Action { action, reply })
            .map_err(|_| "The network controller is not running.".to_string())?;
        answer
            .await
            .map_err(|_| "The network controller stopped.".to_string())?
    }
}

/// The finished outcome of an action, sent back to the Controller loop.
struct ActionResult {
    kind: ActionKind,
    result: Result<crate::netio::netlink::platform::ActivationOutcome, String>,
}

/// The running Controller.
pub struct CoreController;

impl CoreController {
    /// Starts the Controller task. It stops with `shutdown_rx`.
    pub fn spawn(
        manager: NetworkLinkManager,
        observations: mpsc::UnboundedReceiver<DiscoveryObservation>,
        core_events: broadcast::Sender<CoreEvent>,
        shutdown_rx: watch::Receiver<bool>,
        settings: ControllerSettings,
    ) -> (JoinHandle<()>, ControllerHandle) {
        let (commands_tx, commands_rx) = mpsc::unbounded_channel();
        let (guidance_tx, guidance_rx) = watch::channel(NetworkGuidance::default());
        let handle = ControllerHandle {
            commands: commands_tx,
            guidance: guidance_rx,
        };
        let task = tokio::spawn(run(
            manager,
            observations,
            commands_rx,
            guidance_tx,
            core_events,
            shutdown_rx,
            settings,
        ));
        (task, handle)
    }
}

async fn run(
    manager: NetworkLinkManager,
    mut observations: mpsc::UnboundedReceiver<DiscoveryObservation>,
    mut commands: mpsc::UnboundedReceiver<ControllerCommand>,
    guidance_tx: watch::Sender<NetworkGuidance>,
    core_events: broadcast::Sender<CoreEvent>,
    mut shutdown_rx: watch::Receiver<bool>,
    settings: ControllerSettings,
) {
    tracing::debug!("network controller started");
    let mut state = ControllerState::new(settings, Instant::now());
    let (results_tx, mut results_rx) = mpsc::unbounded_channel::<ActionResult>();
    let mut tick = tokio::time::interval(settings.tick);
    let mut observations_open = true;
    let mut commands_open = true;

    loop {
        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() { break; }
            }
            observation = observations.recv(), if observations_open => match observation {
                Some(observation) => state.observe(Instant::now(), observation),
                None => observations_open = false,
            },
            command = commands.recv(), if commands_open => match command {
                Some(command) => handle_command(command, &manager, &mut state, &results_tx),
                None => commands_open = false,
            },
            Some(done) = results_rx.recv() => {
                handle_result(done, &manager, &mut state);
            }
            _ = tick.tick() => {}
        }

        // Every wake-up re-reads the links and re-evaluates. Reading the
        // snapshot is cheap, and it means no link event can be missed.
        let now = Instant::now();
        state.set_links(now, usable_links(&manager.links()));
        let capabilities = manager.capabilities();
        let next = state.evaluate(
            now,
            capabilities.can_enable_wifi,
            capabilities.can_host_wifi_direct_group,
            capabilities.can_join_network,
        );
        publish(&guidance_tx, &core_events, next);
    }
    tracing::debug!("network controller stopped");
}

/// Publishes `next` if it differs from what was last published.
fn publish(
    guidance_tx: &watch::Sender<NetworkGuidance>,
    core_events: &broadcast::Sender<CoreEvent>,
    next: NetworkGuidance,
) {
    if *guidance_tx.borrow() == next {
        return;
    }
    tracing::debug!(state = ?next.state, busy = ?next.busy, "network guidance changed");
    let _ = guidance_tx.send_replace(next);
    // No receivers is fine: nobody is listening yet.
    let _ = core_events.send(CoreEvent::NetworkGuidanceChanged);
}

fn handle_command(
    command: ControllerCommand,
    manager: &NetworkLinkManager,
    state: &mut ControllerState,
    results_tx: &mpsc::UnboundedSender<ActionResult>,
) {
    match command {
        ControllerCommand::UiVisible(visible) => state.set_ui_visible(visible),
        ControllerCommand::Action { action, reply } => {
            let answer = start_action(action, manager, state, results_tx);
            let _ = reply.send(answer);
        }
    }
}

/// Checks the action and, if it is allowed, starts it in the background.
///
/// Actions take as long as the user takes to answer a system prompt, so they
/// never run inside the Controller loop.
fn start_action(
    action: NetworkAction,
    manager: &NetworkLinkManager,
    state: &mut ControllerState,
    results_tx: &mpsc::UnboundedSender<ActionResult>,
) -> Result<(), String> {
    // Showing or hiding the join details of the group is instant and local.
    match action {
        NetworkAction::ShowGroup => {
            return if state.show_group() {
                Ok(())
            } else {
                Err("ClipX is not hosting a network.".to_string())
            };
        }
        NetworkAction::HideGroup => {
            state.hide_group();
            return Ok(());
        }
        _ => {}
    }

    if let Some(running) = state.busy() {
        return Err(format!(
            "Another network action ({}) is still running.",
            running.as_str()
        ));
    }
    let kind = action.kind();

    // Stopping the hosted network is not an activation: it undoes one.
    if let NetworkAction::StopGroup = action {
        let Some(handle) = state.hosting_handle().map(str::to_string) else {
            return Err("ClipX is not hosting a network.".to_string());
        };
        state.set_busy(Some(kind));
        let manager = manager.clone();
        let results_tx = results_tx.clone();
        tokio::spawn(async move {
            let result = manager
                .deactivate(&handle)
                .await
                .map(|()| crate::netio::netlink::platform::ActivationOutcome {
                    handle,
                    credentials: None,
                    changed_system: false,
                })
                .map_err(|e| e.to_string());
            let _ = results_tx.send(ActionResult { kind, result });
        });
        return Ok(());
    }

    let request = match action {
        NetworkAction::EnableWifi => ActivationRequest::EnableWifi,
        NetworkAction::StartGroup => ActivationRequest::StartWifiDirectGroup,
        NetworkAction::Join { ssid, passphrase } => {
            if ssid.trim().is_empty() {
                return Err("Enter the network name.".to_string());
            }
            ActivationRequest::JoinNetwork(JoinCredentials { ssid, passphrase })
        }
        NetworkAction::StopGroup | NetworkAction::ShowGroup | NetworkAction::HideGroup => {
            unreachable!("handled above")
        }
    };

    // Ask the provider what this needs right now. Supported requests that
    // need the user are fine: the provider asks them itself.
    let support = manager.activation_support(&request);
    match support.status {
        SupportStatus::Supported => {}
        SupportStatus::Unsupported => {
            return Err(support
                .detail
                .unwrap_or_else(|| "This device cannot do that.".to_string()));
        }
        SupportStatus::TemporarilyUnavailable => {
            return Err(support
                .detail
                .unwrap_or_else(|| "That is not possible right now.".to_string()));
        }
    }

    state.set_busy(Some(kind));
    let manager = manager.clone();
    let results_tx = results_tx.clone();
    tokio::spawn(async move {
        let result = manager.activate(request).await.map_err(|e| e.to_string());
        let _ = results_tx.send(ActionResult { kind, result });
    });
    Ok(())
}

fn handle_result(done: ActionResult, manager: &NetworkLinkManager, state: &mut ControllerState) {
    let now = Instant::now();
    state.set_busy(None);
    match (done.kind, done.result) {
        (_, Err(message)) => {
            tracing::debug!(action = done.kind.as_str(), %message, "network action failed");
            state.set_error(message);
        }
        (ActionKind::EnableWifi, Ok(outcome)) => {
            tracing::debug!(changed = outcome.changed_system, "Wi-Fi enable finished");
            state.wifi_enabled(now);
        }
        (ActionKind::StartGroup, Ok(outcome)) => match outcome.credentials {
            Some(credentials) => {
                state.start_hosting(
                    outcome.handle,
                    HostedNetwork {
                        ssid: credentials.ssid,
                        passphrase: credentials.passphrase,
                    },
                );
            }
            None => {
                // A group nobody can join is no use: take it down again.
                state.set_error("The group started but gave no join details.");
                let manager = manager.clone();
                let handle = outcome.handle;
                tokio::spawn(async move {
                    let _ = manager.deactivate(&handle).await;
                });
            }
        },
        (ActionKind::StopGroup, Ok(_)) => {
            state.stop_hosting();
        }
        (ActionKind::Join, Ok(_)) => {
            // The joined network shows up as a link on the next read.
        }
        // These are handled instantly and never run as a background action.
        (ActionKind::ShowGroup | ActionKind::HideGroup, Ok(_)) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> ControllerSettings {
        ControllerSettings {
            settle: Duration::from_secs(3),
            quiet_after: Duration::from_secs(20),
            wifi_wait: Duration::from_secs(20),
            tick: Duration::from_secs(1),
        }
    }

    fn link(id: &str, kind: LinkKind) -> UsableLink {
        UsableLink {
            id: LinkId(id.to_string()),
            name: id.to_string(),
            kind,
        }
    }

    fn at(base: Instant, secs: u64) -> Instant {
        base + Duration::from_secs(secs)
    }

    fn eval(state: &ControllerState, now: Instant) -> GuidanceState {
        state.evaluate(now, true, true, true).state
    }

    fn visible(base: Instant) -> ControllerState {
        let mut state = ControllerState::new(settings(), base);
        state.set_ui_visible(true);
        state
    }

    #[test]
    fn no_network_is_reported_only_after_the_settle_window() {
        let base = Instant::now();
        let state = visible(base);
        assert_eq!(eval(&state, at(base, 1)), GuidanceState::None);
        assert_eq!(eval(&state, at(base, 3)), GuidanceState::NoNetwork);
    }

    #[test]
    fn a_link_that_flaps_inside_the_window_shows_nothing() {
        let base = Instant::now();
        let mut state = visible(base);
        state.set_links(at(base, 0), vec![link("wifi", LinkKind::Wifi)]);
        state.set_links(at(base, 10), vec![]);
        assert_eq!(eval(&state, at(base, 11)), GuidanceState::None);
        state.set_links(at(base, 12), vec![link("wifi", LinkKind::Wifi)]);
        assert_eq!(eval(&state, at(base, 14)), GuidanceState::None);
    }

    #[test]
    fn only_a_tunnel_or_cellular_link_does_not_count_as_a_network() {
        let kinds = [LinkKind::Tunnel, LinkKind::Cellular];
        for kind in kinds {
            assert!(cannot_carry_local_peers(kind));
        }
        for kind in [
            LinkKind::Wifi,
            LinkKind::Ethernet,
            LinkKind::WifiDirect,
            LinkKind::Other,
        ] {
            assert!(!cannot_carry_local_peers(kind));
        }
    }

    #[test]
    fn a_quiet_link_is_reported_only_after_discovery_started_and_the_quiet_period() {
        let base = Instant::now();
        let mut state = visible(base);
        state.set_links(at(base, 0), vec![link("wifi", LinkKind::Wifi)]);

        // Discovery has not started: silence means nothing.
        assert_eq!(eval(&state, at(base, 60)), GuidanceState::None);

        state.observe(at(base, 60), DiscoveryObservation::Started);
        assert_eq!(eval(&state, at(base, 70)), GuidanceState::None);
        assert_eq!(eval(&state, at(base, 80)), GuidanceState::QuietNetwork);
    }

    #[test]
    fn hearing_a_device_resets_the_quiet_period() {
        let base = Instant::now();
        let mut state = visible(base);
        state.set_links(at(base, 0), vec![link("wifi", LinkKind::Wifi)]);
        state.observe(at(base, 0), DiscoveryObservation::Started);
        state.observe(
            at(base, 15),
            DiscoveryObservation::Heard {
                link: Some(LinkId("wifi".to_string())),
            },
        );
        assert_eq!(eval(&state, at(base, 25)), GuidanceState::None);
        assert_eq!(eval(&state, at(base, 35)), GuidanceState::QuietNetwork);
    }

    #[test]
    fn one_link_with_devices_is_enough_to_stay_quiet_about_the_others() {
        let base = Instant::now();
        let mut state = visible(base);
        state.set_links(
            at(base, 0),
            vec![
                link("eth", LinkKind::Ethernet),
                link("wifi", LinkKind::Wifi),
            ],
        );
        state.observe(at(base, 0), DiscoveryObservation::Started);
        state.observe(
            at(base, 25),
            DiscoveryObservation::Heard {
                link: Some(LinkId("wifi".to_string())),
            },
        );
        // Ethernet has been silent for 30 seconds, but Wi-Fi has a device.
        assert_eq!(eval(&state, at(base, 30)), GuidanceState::None);
    }

    #[test]
    fn an_announcement_no_link_accounts_for_counts_for_every_link() {
        let base = Instant::now();
        let mut state = visible(base);
        state.set_links(at(base, 0), vec![link("wifi", LinkKind::Wifi)]);
        state.observe(at(base, 0), DiscoveryObservation::Started);
        state.observe(at(base, 25), DiscoveryObservation::Heard { link: None });
        assert_eq!(eval(&state, at(base, 30)), GuidanceState::None);
    }

    #[test]
    fn unavailable_discovery_never_produces_quiet_guidance() {
        let base = Instant::now();
        let mut state = visible(base);
        state.set_links(at(base, 0), vec![link("wifi", LinkKind::Wifi)]);
        state.observe(at(base, 0), DiscoveryObservation::Unavailable);
        assert_eq!(eval(&state, at(base, 600)), GuidanceState::None);
    }

    #[test]
    fn nothing_is_said_while_the_ui_is_not_visible() {
        let base = Instant::now();
        let mut state = ControllerState::new(settings(), base);
        assert_eq!(eval(&state, at(base, 60)), GuidanceState::None);
        state.set_ui_visible(true);
        assert_eq!(eval(&state, at(base, 60)), GuidanceState::NoNetwork);
        state.set_ui_visible(false);
        assert_eq!(eval(&state, at(base, 61)), GuidanceState::None);
    }

    #[test]
    fn a_link_appearing_ends_no_network() {
        let base = Instant::now();
        let mut state = visible(base);
        assert_eq!(eval(&state, at(base, 10)), GuidanceState::NoNetwork);
        state.set_links(at(base, 11), vec![link("wifi", LinkKind::Wifi)]);
        assert_eq!(eval(&state, at(base, 12)), GuidanceState::None);
    }

    #[test]
    fn hosting_shows_the_join_details_until_a_device_is_heard() {
        let base = Instant::now();
        let mut state = visible(base);
        state.set_links(at(base, 0), vec![link("p2p", LinkKind::WifiDirect)]);
        state.start_hosting(
            "handle".to_string(),
            HostedNetwork {
                ssid: "DIRECT-x".to_string(),
                passphrase: "secret123".to_string(),
            },
        );
        let guidance = state.evaluate(at(base, 2), true, true, true);
        assert_eq!(guidance.state, GuidanceState::Hosting);
        assert_eq!(
            guidance.hosted.as_ref().map(|h| h.ssid.as_str()),
            Some("DIRECT-x")
        );

        state.observe(at(base, 5), DiscoveryObservation::Heard { link: None });
        let guidance = state.evaluate(at(base, 6), true, true, true);
        assert_eq!(guidance.state, GuidanceState::None);
        assert!(guidance.hosted.is_none());
        // The group itself stays up so the connection keeps working.
        assert_eq!(state.hosting_handle(), Some("handle"));
    }

    #[test]
    fn wifi_on_with_no_network_is_noticed_after_the_wait() {
        let base = Instant::now();
        let mut state = visible(base);
        state.wifi_enabled(at(base, 5));
        assert!(
            !state
                .evaluate(at(base, 20), true, true, true)
                .wifi_on_no_network
        );
        assert!(
            state
                .evaluate(at(base, 26), true, true, true)
                .wifi_on_no_network
        );
        // A network appearing clears it.
        state.set_links(at(base, 27), vec![link("wifi", LinkKind::Wifi)]);
        assert!(
            !state
                .evaluate(at(base, 40), true, true, true)
                .wifi_on_no_network
        );
    }

    #[test]
    fn an_error_is_cleared_when_the_next_action_starts() {
        let base = Instant::now();
        let mut state = visible(base);
        state.set_error("declined by the user");
        assert!(
            state
                .evaluate(at(base, 10), true, true, true)
                .last_error
                .is_some()
        );
        state.set_busy(Some(ActionKind::EnableWifi));
        let guidance = state.evaluate(at(base, 10), true, true, true);
        assert!(guidance.last_error.is_none());
        assert_eq!(guidance.busy, Some(ActionKind::EnableWifi));
    }

    #[test]
    fn debug_output_never_contains_the_password() {
        let network = HostedNetwork {
            ssid: "x".to_string(),
            passphrase: "hunter2hunter2".to_string(),
        };
        assert!(!format!("{network:?}").contains("hunter2"));
        let action = NetworkAction::Join {
            ssid: "x".to_string(),
            passphrase: "hunter2hunter2".to_string(),
        };
        assert!(!format!("{action:?}").contains("hunter2"));
    }

    #[test]
    fn showing_the_group_again_survives_announcements_until_hidden() {
        let base = Instant::now();
        let mut state = visible(base);
        state.set_links(at(base, 0), vec![link("p2p", LinkKind::WifiDirect)]);
        state.start_hosting(
            "h".to_string(),
            HostedNetwork {
                ssid: "DIRECT-x".to_string(),
                passphrase: "secret123".to_string(),
            },
        );
        state.observe(at(base, 2), DiscoveryObservation::Heard { link: None });

        // The join worked, so the details closed. The group still exists.
        let guidance = state.evaluate(at(base, 3), true, true, true);
        assert_eq!(guidance.state, GuidanceState::None);
        assert!(guidance.group_exists);

        // Asking for them again keeps them up, even as announcements arrive.
        assert!(state.show_group());
        state.observe(at(base, 4), DiscoveryObservation::Heard { link: None });
        let guidance = state.evaluate(at(base, 5), true, true, true);
        assert_eq!(guidance.state, GuidanceState::Hosting);
        assert_eq!(
            guidance.hosted.as_ref().map(|h| h.ssid.as_str()),
            Some("DIRECT-x")
        );

        state.hide_group();
        let guidance = state.evaluate(at(base, 6), true, true, true);
        assert_eq!(guidance.state, GuidanceState::None);
        assert!(guidance.group_exists);
    }

    #[test]
    fn showing_a_group_that_does_not_exist_is_refused() {
        let mut state = ControllerState::new(settings(), Instant::now());
        assert!(!state.show_group());
    }

    #[test]
    fn after_wifi_is_turned_on_the_core_waits_before_giving_up() {
        let base = Instant::now();
        let mut state = visible(base);
        state.wifi_enabled(at(base, 5));

        let guidance = state.evaluate(at(base, 10), true, true, true);
        assert!(guidance.waiting_for_network);
        assert!(!guidance.wifi_on_no_network);

        let guidance = state.evaluate(at(base, 26), true, true, true);
        assert!(!guidance.waiting_for_network);
        assert!(guidance.wifi_on_no_network);
    }
}
