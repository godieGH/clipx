//! The Core Controller: the part of the core that decides what the user
//! should be told about the network, and what they can do about it.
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
//! [`NetworkGuidance`] is a set of **independent facts**, not one state and
//! not a layout, because several can be true together (Wi-Fi is off *and* a
//! network is being shared). The Controller never decides what a screen looks
//! like: a UI turns the facts into whatever it shows (cards, banners, nothing)
//! and keeps its own presentation state, such as which card the user already
//! dealt with.
//!
//! * `wifi_radio`: whether the Wi-Fi radio is on, off, or not known.
//! * `wifi_flow`: how turning Wi-Fi on went (working, waiting for a network,
//!   connected, or not connected after a while).
//! * `no_network`: no usable local-network link for a settle period.
//! * `quiet_network`: usable links, but no Clipx announcement was heard on
//!   them for a while.
//! * `offers`: which actions this platform can do right now.
//! * `group_exists` / `hosted`: Clipx shares a network of its own. The join
//!   details are reported for as long as it does.
//! * `join_may_disconnect`: joining another Wi-Fi network would replace the
//!   connection the device has now.
//!
//! Sharing a network is not a fallback: a user on a router may want a second
//! network for one device without putting that device on the router.
//!
//! # Where automation plugs in
//!
//! The Controller is meant to be the one place where user settings meet
//! automatic behaviour. A feature that wants to act on its own implements
//! [`AutomationPolicy`]: it reads the guidance and proposes [`Intent`]s. It
//! cannot run anything itself. Every intent passes the same authority check
//! as a user's button press ([`authorize`]), and an automated one is refused
//! unless the user enabled that specific action in
//! [`AutomationSettings`]. All of them are off by default, and no policy is
//! shipped yet.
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
use crate::netio::netlink::platform::{
    ActivationRequest, HotspotBand, JoinCredentials, SupportStatus, WifiRadioState,
};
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
    /// What the user allowed Clipx to do on its own. All off by default.
    pub automation: AutomationSettings,
}

/// Actions the user allowed Clipx to take without being asked. Each one has
/// its own switch; a general "automatic" setting would grant too much. All
/// default to off, and nothing introduced later may change that default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AutomationSettings {
    /// Turn Wi-Fi on when it is off and nothing else is connected.
    pub enable_wifi: bool,
}

/// What an automatic action relies on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutomationPermission {
    EnableWifi,
}

/// Who asked for an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// The user pressed a button.
    User,
    /// A policy decided on its own, relying on one specific permission.
    Automation {
        policy: &'static str,
        permission: AutomationPermission,
    },
}

/// An action a policy wants taken.
pub struct Intent {
    pub action: NetworkAction,
    pub origin: Origin,
}

/// A feature that acts on its own: a rule, a schedule, later perhaps an
/// assistant. It reads what the Controller observed and proposes intents. It
/// cannot run anything itself, so a policy has no more authority than a
/// button: its intents pass [`authorize`] like everything else.
pub trait AutomationPolicy: Send {
    fn name(&self) -> &'static str;
    fn evaluate(&mut self, guidance: &NetworkGuidance, now: Instant) -> Vec<Intent>;
}

/// The one authority check. A user's request always passes. An automatic one
/// passes only if the user enabled that exact action.
pub fn authorize(origin: &Origin, automation: &AutomationSettings) -> Result<(), String> {
    match origin {
        Origin::User => Ok(()),
        Origin::Automation { permission, .. } => {
            let allowed = match permission {
                AutomationPermission::EnableWifi => automation.enable_wifi,
            };
            if allowed {
                Ok(())
            } else {
                Err("the user has not allowed this to happen automatically".to_string())
            }
        }
    }
}

impl Default for ControllerSettings {
    fn default() -> Self {
        Self {
            settle: Duration::from_secs(3),
            quiet_after: Duration::from_secs(20),
            wifi_wait: Duration::from_secs(15),
            tick: Duration::from_secs(1),
            automation: AutomationSettings::default(),
        }
    }
}

/// A usable local-network link, as the user is told about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuidanceLink {
    pub name: String,
    /// `Other` means the platform could not classify it: the UI must not name
    /// a medium for it.
    pub kind: LinkKind,
}

/// The network Clipx shares. Carries a password.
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
    /// Share a legacy Wi-Fi Direct group.
    StartGroup,
    /// Share a hotspot.
    StartHotspot,
    StopGroup,
    Join,
    /// Look for nearby Clipx devices over Wi-Fi Direct.
    StartP2p,
    /// Stop looking. A group that already formed stays.
    StopP2p,
    /// Stop looking and leave the Wi-Fi Direct group.
    DisconnectP2p,
}

impl ActionKind {
    /// The name used on the wire and in logs.
    pub fn as_str(self) -> &'static str {
        match self {
            ActionKind::EnableWifi => "enable_wifi",
            ActionKind::StartGroup => "start_group",
            ActionKind::StartHotspot => "start_hotspot",
            ActionKind::StopGroup => "stop_group",
            ActionKind::Join => "join",
            ActionKind::StartP2p => "start_p2p",
            ActionKind::StopP2p => "stop_p2p",
            ActionKind::DisconnectP2p => "disconnect_p2p",
        }
    }
}

/// Something the user asked Clipx to do about the network.
#[derive(Clone)]
pub enum NetworkAction {
    /// Turn the Wi-Fi radio on. There is deliberately no "turn off".
    EnableWifi,
    /// Create a network of Clipx's own as a legacy Wi-Fi Direct group. The
    /// join details come back in the guidance.
    StartGroup,
    /// Share a hotspot. What it needs differs by platform (Windows wants a
    /// connected network to share), and the provider says so if it cannot.
    /// `prefer_5ghz` asks for the 5 GHz band; it is honored only where
    /// [`Offers::can_choose_hotspot_band`] is true, and the hotspot fails
    /// to start rather than quietly using another band.
    StartHotspot { prefer_5ghz: bool },
    /// Stop the network Clipx is sharing, whichever kind it is.
    StopGroup,
    /// Join a network with the given credentials.
    Join { ssid: String, passphrase: String },
    /// Look for nearby Clipx devices over Wi-Fi Direct, and connect to the
    /// ones found. Meant to run while the user is on the screen that shows
    /// nearby devices. Asking again while it runs does nothing.
    StartP2p,
    /// Stop looking for nearby devices. A connection that already formed is
    /// kept, and keeps working as a link. Does nothing when not looking.
    StopP2p,
    /// Stop looking and leave the Wi-Fi Direct group formed by nearby
    /// devices. For turning the feature off.
    DisconnectP2p,
}

impl NetworkAction {
    pub fn kind(&self) -> ActionKind {
        match self {
            NetworkAction::EnableWifi => ActionKind::EnableWifi,
            NetworkAction::StartGroup => ActionKind::StartGroup,
            NetworkAction::StartHotspot { .. } => ActionKind::StartHotspot,
            NetworkAction::StopGroup => ActionKind::StopGroup,
            NetworkAction::Join { .. } => ActionKind::Join,
            NetworkAction::StartP2p => ActionKind::StartP2p,
            NetworkAction::StopP2p => ActionKind::StopP2p,
            NetworkAction::DisconnectP2p => ActionKind::DisconnectP2p,
        }
    }
}

// A derived Debug would put the password in the logs.
impl fmt::Debug for NetworkAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "NetworkAction::{}", self.kind().as_str())
    }
}

/// What this platform can do, so only real options are offered. "Supported"
/// can still need the user (a system prompt) or fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Offers {
    pub can_enable_wifi: bool,
    /// Create a network of Clipx's own (legacy Wi-Fi Direct group).
    pub can_start_group: bool,
    /// Share a hotspot.
    pub can_start_hotspot: bool,
    /// The hotspot can be asked for the 5 GHz band right now. Unlike the
    /// other offers this can change with the connection being shared.
    pub can_choose_hotspot_band: bool,
    pub can_join_network: bool,
    /// Find nearby devices over Wi-Fi Direct without a network or credentials.
    pub can_wifi_direct_p2p: bool,
}

/// How turning Wi-Fi on went. Idle until the user asks for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WifiFlow {
    #[default]
    Idle,
    /// The system is turning the radio on (or asking the user to).
    Enabling,
    /// The radio is on; waiting to see if it connects to a network by itself.
    Waiting,
    /// A network connected.
    Connected,
    /// Nothing connected within the wait.
    NotConnected,
}

/// Everything a UI needs to show network guidance: independent conditions,
/// each of which a UI shows as a card while it holds.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NetworkGuidance {
    /// Whether the Wi-Fi radio is on.
    pub wifi_radio: WifiRadioState,
    /// No usable local-network link, for longer than the settle window.
    pub no_network: bool,
    /// Usable links, but no announcement heard on any of them for a while.
    /// Only reported while the UI can be seen.
    pub quiet_network: bool,
    /// How turning Wi-Fi on went.
    pub wifi_flow: WifiFlow,
    /// Joining a Wi-Fi network would replace the connection the device has
    /// now, so the user should be asked first.
    pub join_may_disconnect: bool,
    /// The usable links.
    pub links: Vec<GuidanceLink>,
    pub offers: Offers,
    /// The action in progress.
    pub busy: Option<ActionKind>,
    /// Why the last action did not work.
    pub last_error: Option<String>,
    /// Clipx shares a network of its own.
    pub group_exists: bool,
    /// Its join details, for as long as `group_exists`.
    pub hosted: Option<HostedNetwork>,
    /// Clipx is looking for nearby devices over Wi-Fi Direct.
    pub p2p_active: bool,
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
/// A device whose only ready link is a VPN tunnel or cellular is, for Clipx,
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
    /// The handle of the running Wi-Fi Direct search, if any.
    p2p: Option<String>,
    /// A stop arrived while the search was still starting.
    p2p_cancelled: bool,
    /// The platform has not yet confirmed that the group is gone.
    p2p_disconnecting: bool,
    busy: Option<ActionKind>,
    last_error: Option<String>,
    wifi_enabled_at: Option<Instant>,
    /// A network connected after Wi-Fi was turned on.
    wifi_connected_after_enable: bool,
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
            p2p: None,
            p2p_cancelled: false,
            p2p_disconnecting: false,
            busy: None,
            last_error: None,
            wifi_enabled_at: None,
            wifi_connected_after_enable: false,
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
            if self.wifi_enabled_at.is_some() {
                self.wifi_connected_after_enable = true;
            }
        }
        self.usable = usable;
    }

    /// Records something discovery reported.
    pub fn observe(&mut self, now: Instant, observation: DiscoveryObservation) {
        match observation {
            DiscoveryObservation::Started => self.discovery = DiscoveryHealth::Started(now),
            DiscoveryObservation::Unavailable => self.discovery = DiscoveryHealth::Unavailable,
            DiscoveryObservation::Heard { link } => match link {
                Some(id) => {
                    self.last_heard.insert(id, now);
                }
                None => self.last_heard_unattributed = Some(now),
            },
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
        self.wifi_connected_after_enable = !self.usable.is_empty();
    }

    /// Records what the radio is doing. When it goes off again, the earlier
    /// turn-on is history.
    pub fn set_radio(&mut self, radio: WifiRadioState) {
        if radio == WifiRadioState::Off {
            self.wifi_enabled_at = None;
            self.wifi_connected_after_enable = false;
        }
    }

    pub fn start_hosting(&mut self, handle: String, network: HostedNetwork) {
        self.hosting = Some(Hosting { handle, network });
    }

    /// Stops hosting and returns the handle that was used to start it.
    pub fn stop_hosting(&mut self) -> Option<String> {
        self.hosting.take().map(|h| h.handle)
    }

    /// The shared network ended without the user asking: forget it and say so.
    pub fn hosting_lost(&mut self) {
        self.hosting = None;
        self.last_error = Some(
        "The shared network stopped, usually because the connection it was using changed. Create it again."
            .to_string());
    }

    pub fn hosting_handle(&self) -> Option<&str> {
        self.hosting.as_ref().map(|h| h.handle.as_str())
    }

    pub fn start_p2p(&mut self, handle: String) {
        self.p2p = Some(handle);
    }

    /// Forgets the search and returns the handle that started it.
    pub fn stop_p2p(&mut self) -> Option<String> {
        self.p2p.take()
    }

    pub fn p2p_handle(&self) -> Option<&str> {
        self.p2p.as_deref()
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

    /// Works out what holds right now. `offers` and `radio` come from the
    /// provider.
    pub fn evaluate(&self, now: Instant, offers: Offers, radio: WifiRadioState) -> NetworkGuidance {
        let no_network = self.usable.is_empty()
            && self
                .no_link_since
                .is_some_and(|since| now.saturating_duration_since(since) >= self.settings.settle);

        // How turning Wi-Fi on went. A network that appears later still
        // counts as connected, so the outcome does not flip back.
        let wifi_flow = if self.busy == Some(ActionKind::EnableWifi) {
            WifiFlow::Enabling
        } else if let Some(at) = self.wifi_enabled_at {
            if self.wifi_connected_after_enable {
                WifiFlow::Connected
            } else if now.saturating_duration_since(at) < self.settings.wifi_wait {
                WifiFlow::Waiting
            } else {
                WifiFlow::NotConnected
            }
        } else {
            WifiFlow::Idle
        };

        NetworkGuidance {
            wifi_radio: radio,
            no_network,
            // Nobody is looking: stay quiet rather than nag.
            quiet_network: self.ui_visible && self.all_links_quiet(now),
            wifi_flow,
            join_may_disconnect: self.usable.iter().any(|l| l.kind == LinkKind::Wifi),
            links: self
                .usable
                .iter()
                .map(|l| GuidanceLink {
                    name: l.name.clone(),
                    kind: l.kind,
                })
                .collect(),
            offers,
            busy: self.busy,
            last_error: self.last_error.clone(),
            group_exists: self.hosting.is_some(),
            hosted: self.hosting.as_ref().map(|h| h.network.clone()),
            p2p_active: self.p2p.is_some(),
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
        policies: Vec<Box<dyn AutomationPolicy>>,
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
            policies,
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
    mut policies: Vec<Box<dyn AutomationPolicy>>,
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
        let offers = Offers {
            can_enable_wifi: capabilities.can_enable_wifi,
            can_start_group: capabilities.can_host_wifi_direct_group,
            can_start_hotspot: capabilities.can_host_hotspot,
            can_choose_hotspot_band: capabilities.can_host_hotspot
                && capabilities.can_choose_hotspot_band,
            can_join_network: capabilities.can_join_network,
            can_wifi_direct_p2p: capabilities.can_wifi_direct_p2p,
        };
        let radio = manager.wifi_radio_state().await;
        state.set_radio(radio);
        if let Some(handle) = state.hosting_handle().map(str::to_string)
            && state.busy().is_none()
            && manager.activation_alive(&handle).await == Some(false)
        {
            tracing::debug!("the shared network ended on its own");
            state.hosting_lost();
            let manager = manager.clone();
            tokio::spawn(async move {
                let _ = manager.deactivate(&handle).await;
            });
        }
        if let Some(handle) = state.p2p_handle().map(str::to_string)
            && state.busy().is_none()
            && manager.activation_alive(&handle).await == Some(false)
        {
            // The platform ended the search (the setting went off, or the radio
            // did). Nothing to tell the user: the search is simply not running.
            tracing::debug!("the Wi-Fi Direct search ended on its own");
            state.stop_p2p();
            let manager = manager.clone();
            tokio::spawn(async move {
                let _ = manager.deactivate(&handle).await;
            });
        }
        let guidance = state.evaluate(now, offers, radio);

        // Automatic behavior: policies propose, the same authority check as
        // for a user decides. No policy is shipped yet, so this is a no-op.
        for policy in policies.iter_mut() {
            for intent in policy.evaluate(&guidance, now) {
                match authorize(&intent.origin, &settings.automation) {
                    Ok(()) => {
                        if let Err(reason) =
                            start_action(intent.action, &manager, &mut state, &results_tx)
                        {
                            tracing::debug!(policy = policy.name(), %reason, "automatic action not started");
                        }
                    }
                    Err(reason) => {
                        tracing::debug!(policy = policy.name(), %reason, "automatic action refused");
                    }
                }
            }
        }

        publish(&guidance_tx, &core_events, guidance);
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
    tracing::debug!(
        radio = ?next.wifi_radio,
        no_network = next.no_network,
        quiet = next.quiet_network,
        sharing = next.group_exists,
        busy = ?next.busy,
        "network guidance changed"
    );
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
    // Stopping is never refused as busy: the screen that asked for the search
    // is already gone, and turning the feature off must take effect at once.
    if matches!(
        action,
        NetworkAction::StopP2p | NetworkAction::DisconnectP2p
    ) {
        let handle = if state.busy() == Some(ActionKind::StartP2p) {
            state.p2p_cancelled = true;
            None
        } else {
            state.stop_p2p()
        };
        let disconnect = matches!(action, NetworkAction::DisconnectP2p);
        if disconnect {
            state.p2p_disconnecting = true;
        }
        let manager = manager.clone();
        let results_tx = results_tx.clone();
        tokio::spawn(async move {
            if let Some(handle) = handle
                && let Err(error) = manager.deactivate(&handle).await
            {
                tracing::debug!(%error, "could not stop the Wi-Fi Direct search");
            }
            if disconnect {
                // Sent back to the loop only once the platform has finished,
                // so a failed teardown is reported and not assumed done.
                let result = manager
                    .disconnect_wifi_direct()
                    .await
                    .map(|()| crate::netio::netlink::platform::ActivationOutcome {
                        handle: String::new(),
                        credentials: None,
                        changed_system: false,
                    })
                    .map_err(|e| e.to_string());
                let _ = results_tx.send(ActionResult {
                    kind: ActionKind::DisconnectP2p,
                    result,
                });
            }
        });
        return Ok(());
    }
    // A search started now could be torn down by the pending disconnect.
    if matches!(action, NetworkAction::StartP2p) && state.p2p_disconnecting {
        return Err("Wi-Fi Direct is still disconnecting. Try again in a moment.".to_string());
    }
    // Asked for again while still starting: the earlier stop no longer counts.
    if matches!(action, NetworkAction::StartP2p) && state.busy() == Some(ActionKind::StartP2p) {
        state.p2p_cancelled = false;
        return Ok(());
    }
    if let Some(running) = state.busy() {
        return Err(format!(
            "Another network action ({}) is still running.",
            running.as_str()
        ));
    }
    let kind = action.kind();

    // The Wi-Fi Direct search is asked for and dropped by screens coming and
    // going, so asking twice, or to stop when it is not running, is fine.
    if let NetworkAction::StartP2p = action
        && state.p2p_handle().is_some()
    {
        return Ok(());
    }
    // Stopping the hosted network is not an activation: it undoes one.
    if let NetworkAction::StopGroup = action {
        let Some(handle) = state.hosting_handle().map(str::to_string) else {
            return Err("Clipx is not hosting a network.".to_string());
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
        NetworkAction::StartGroup | NetworkAction::StartHotspot { .. } => {
            if state.hosting_handle().is_some() {
                return Err("Clipx is already sharing a network.".to_string());
            }
            if matches!(action, NetworkAction::StartGroup) {
                ActivationRequest::StartWifiDirectGroup
            } else {
                // A 5 GHz request the provider can't honor is refused, not
                // downgraded: the user chose the band on purpose. The UI only
                // sends it while the band is offered, so this means the
                // connection changed since.
                let wants_5ghz =
                    matches!(action, NetworkAction::StartHotspot { prefer_5ghz: true });
                if wants_5ghz && !manager.capabilities().can_choose_hotspot_band {
                    return Err(
                        "The 5 GHz band isn't available for the current connection. Turn off the 5 GHz option, or try again."
                            .to_string(),
                    );
                }
                ActivationRequest::StartHotspot {
                    band: if wants_5ghz {
                        HotspotBand::FiveGhz
                    } else {
                        HotspotBand::Auto
                    },
                }
            }
        }
        NetworkAction::Join { ssid, passphrase } => {
            if ssid.trim().is_empty() {
                return Err("Enter the network name.".to_string());
            }
            ActivationRequest::JoinNetwork(JoinCredentials {
                ssid,
                passphrase,
                band: None,
            })
        }
        NetworkAction::StartP2p => ActivationRequest::StartWifiDirectDiscovery,
        NetworkAction::StopGroup | NetworkAction::StopP2p | NetworkAction::DisconnectP2p => {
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
    // A disconnect never holds `busy`, so it must not clear another action's.
    if done.kind == ActionKind::DisconnectP2p {
        state.p2p_disconnecting = false;
        if let Err(message) = done.result {
            tracing::warn!(%message, "could not leave the Wi-Fi Direct group");
            state.set_error(message);
        }
        return;
    }
    state.set_busy(None);
    match (done.kind, done.result) {
        (_, Err(message)) => {
            tracing::debug!(action = done.kind.as_str(), %message, "network action failed");
            if done.kind == ActionKind::StartP2p && std::mem::take(&mut state.p2p_cancelled) {
                return;
            }
            state.set_error(message);
        }
        (ActionKind::EnableWifi, Ok(outcome)) => {
            tracing::debug!(changed = outcome.changed_system, "Wi-Fi enable finished");
            state.wifi_enabled(now);
        }
        (ActionKind::StartGroup | ActionKind::StartHotspot, Ok(outcome)) => {
            match outcome.credentials {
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
            }
        }
        (ActionKind::StopGroup, Ok(_)) => {
            state.stop_hosting();
        }
        (ActionKind::StartP2p, Ok(outcome)) => {
            if std::mem::take(&mut state.p2p_cancelled) {
                let manager = manager.clone();
                tokio::spawn(async move {
                    let _ = manager.deactivate(&outcome.handle).await;
                });
            } else {
                state.start_p2p(outcome.handle);
            }
        }
        // Neither reports a result: they are never refused or waited for.
        (ActionKind::StopP2p | ActionKind::DisconnectP2p, Ok(_)) => {}
        (ActionKind::Join, Ok(_)) => {
            // The joined network shows up as a link on the next read.
        }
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
            automation: AutomationSettings::default(),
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

    const OFFERS: Offers = Offers {
        can_enable_wifi: true,
        can_start_group: true,
        can_start_hotspot: true,
        can_choose_hotspot_band: false,
        can_join_network: true,
        can_wifi_direct_p2p: true,
    };

    #[test]
    fn guidance_says_when_the_wifi_direct_search_runs() {
        let base = Instant::now();
        let mut state = visible(base);
        assert!(!eval(&state, base).p2p_active);

        state.start_p2p("p2p-1".to_string());
        assert!(eval(&state, base).p2p_active);
        assert_eq!(state.p2p_handle(), Some("p2p-1"));

        // Stopping hands back the handle, so the caller can end the search.
        assert_eq!(state.stop_p2p().as_deref(), Some("p2p-1"));
        assert!(!eval(&state, base).p2p_active);
        assert_eq!(state.stop_p2p(), None);
    }

    #[test]
    fn the_wifi_direct_search_is_independent_of_a_shared_network() {
        let base = Instant::now();
        let mut state = visible(base);
        state.start_hosting(
            "group-1".to_string(),
            HostedNetwork {
                ssid: "DIRECT-x".to_string(),
                passphrase: "secret".to_string(),
            },
        );
        state.start_p2p("p2p-1".to_string());
        assert!(eval(&state, base).group_exists && eval(&state, base).p2p_active);

        state.stop_p2p();
        assert!(eval(&state, base).group_exists);
        assert!(!eval(&state, base).p2p_active);
    }

    fn eval(state: &ControllerState, now: Instant) -> NetworkGuidance {
        state.evaluate(now, OFFERS, WifiRadioState::On)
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
        assert!(!eval(&state, at(base, 1)).no_network);
        assert!(eval(&state, at(base, 3)).no_network);
    }

    #[test]
    fn a_link_that_flaps_inside_the_window_shows_nothing() {
        let base = Instant::now();
        let mut state = visible(base);
        state.set_links(at(base, 0), vec![link("wifi", LinkKind::Wifi)]);
        state.set_links(at(base, 10), vec![]);
        assert!(!eval(&state, at(base, 11)).no_network);
        state.set_links(at(base, 12), vec![link("wifi", LinkKind::Wifi)]);
        assert!(!eval(&state, at(base, 14)).no_network);
    }

    #[test]
    fn only_a_tunnel_or_cellular_link_does_not_count_as_a_network() {
        for kind in [LinkKind::Tunnel, LinkKind::Cellular] {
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
        assert!(!eval(&state, at(base, 60)).quiet_network);

        state.observe(at(base, 60), DiscoveryObservation::Started);
        assert!(!eval(&state, at(base, 70)).quiet_network);
        assert!(eval(&state, at(base, 80)).quiet_network);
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
        assert!(!eval(&state, at(base, 25)).quiet_network);
        assert!(eval(&state, at(base, 35)).quiet_network);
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
        assert!(!eval(&state, at(base, 30)).quiet_network);
    }

    #[test]
    fn an_announcement_no_link_accounts_for_counts_for_every_link() {
        let base = Instant::now();
        let mut state = visible(base);
        state.set_links(at(base, 0), vec![link("wifi", LinkKind::Wifi)]);
        state.observe(at(base, 0), DiscoveryObservation::Started);
        state.observe(at(base, 25), DiscoveryObservation::Heard { link: None });
        assert!(!eval(&state, at(base, 30)).quiet_network);
    }

    #[test]
    fn unavailable_discovery_never_produces_quiet_guidance() {
        let base = Instant::now();
        let mut state = visible(base);
        state.set_links(at(base, 0), vec![link("wifi", LinkKind::Wifi)]);
        state.observe(at(base, 0), DiscoveryObservation::Unavailable);
        assert!(!eval(&state, at(base, 600)).quiet_network);
    }

    #[test]
    fn quiet_is_not_reported_while_the_ui_is_not_visible_but_facts_still_are() {
        let base = Instant::now();
        let mut state = ControllerState::new(settings(), base);
        // Not visible: the condition itself is still reported.
        assert!(eval(&state, at(base, 60)).no_network);

        state.set_links(at(base, 61), vec![link("wifi", LinkKind::Wifi)]);
        state.observe(at(base, 61), DiscoveryObservation::Started);
        assert!(!eval(&state, at(base, 100)).quiet_network);
        state.set_ui_visible(true);
        assert!(eval(&state, at(base, 100)).quiet_network);
        state.set_ui_visible(false);
        assert!(!eval(&state, at(base, 101)).quiet_network);
    }

    #[test]
    fn a_link_appearing_ends_no_network() {
        let base = Instant::now();
        let mut state = visible(base);
        assert!(eval(&state, at(base, 10)).no_network);
        state.set_links(at(base, 11), vec![link("wifi", LinkKind::Wifi)]);
        assert!(!eval(&state, at(base, 12)).no_network);
    }

    #[test]
    fn the_shared_network_and_its_details_stay_reported_while_it_exists() {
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
        state.observe(at(base, 2), DiscoveryObservation::Heard { link: None });

        // A device joined, and the details are still there to show again.
        let guidance = eval(&state, at(base, 3));
        assert!(guidance.group_exists);
        assert_eq!(
            guidance.hosted.as_ref().map(|h| h.ssid.as_str()),
            Some("DIRECT-x")
        );

        assert_eq!(state.stop_hosting().as_deref(), Some("handle"));
        let guidance = eval(&state, at(base, 4));
        assert!(!guidance.group_exists);
        assert!(guidance.hosted.is_none());
    }

    #[test]
    fn an_error_is_cleared_when_the_next_action_starts() {
        let base = Instant::now();
        let mut state = visible(base);
        state.set_error("declined by the user");
        assert!(eval(&state, at(base, 10)).last_error.is_some());
        state.set_busy(Some(ActionKind::EnableWifi));
        let guidance = eval(&state, at(base, 10));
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
    fn the_radio_state_is_passed_through() {
        let base = Instant::now();
        let state = visible(base);
        let guidance = state.evaluate(at(base, 10), OFFERS, WifiRadioState::Off);
        assert_eq!(guidance.wifi_radio, WifiRadioState::Off);
        assert!(guidance.no_network);
    }

    #[test]
    fn a_users_request_is_always_authorized_but_an_automatic_one_needs_its_own_switch() {
        let off = AutomationSettings::default();
        let on = AutomationSettings { enable_wifi: true };
        let automatic = Origin::Automation {
            policy: "test",
            permission: AutomationPermission::EnableWifi,
        };
        assert!(authorize(&Origin::User, &off).is_ok());
        assert!(authorize(&automatic, &off).is_err());
        assert!(authorize(&automatic, &on).is_ok());
    }

    #[test]
    fn nothing_is_allowed_automatically_by_default() {
        assert_eq!(
            ControllerSettings::default().automation,
            AutomationSettings::default()
        );
        assert!(!AutomationSettings::default().enable_wifi);
    }

    #[test]
    fn sharing_with_a_router_connection_warns_that_joining_would_replace_it() {
        let base = Instant::now();
        let mut state = visible(base);
        assert!(!eval(&state, at(base, 5)).join_may_disconnect);
        state.set_links(at(base, 6), vec![link("wifi", LinkKind::Wifi)]);
        assert!(eval(&state, at(base, 7)).join_may_disconnect);
        // An Ethernet connection is not replaced by joining a Wi-Fi network.
        state.set_links(at(base, 8), vec![link("eth", LinkKind::Ethernet)]);
        assert!(!eval(&state, at(base, 9)).join_may_disconnect);
    }

    #[test]
    fn turning_wifi_on_is_remembered_as_connected_even_after_the_link_settles() {
        let base = Instant::now();
        let mut state = visible(base);
        state.wifi_enabled(at(base, 5));
        assert_eq!(eval(&state, at(base, 6)).wifi_flow, WifiFlow::Waiting);
        state.set_links(at(base, 8), vec![link("wifi", LinkKind::Wifi)]);
        assert_eq!(eval(&state, at(base, 9)).wifi_flow, WifiFlow::Connected);
        assert_eq!(eval(&state, at(base, 90)).wifi_flow, WifiFlow::Connected);
        // The radio going off again ends the story.
        state.set_radio(WifiRadioState::Off);
        assert_eq!(eval(&state, at(base, 91)).wifi_flow, WifiFlow::Idle);
    }

    #[test]
    fn nothing_connecting_after_the_wait_is_reported() {
        let base = Instant::now();
        let mut state = visible(base);
        state.wifi_enabled(at(base, 5));
        assert_eq!(eval(&state, at(base, 26)).wifi_flow, WifiFlow::NotConnected);
        state.set_busy(Some(ActionKind::EnableWifi));
        assert_eq!(eval(&state, at(base, 27)).wifi_flow, WifiFlow::Enabling);
    }

    #[test]
    fn a_shared_network_that_ended_on_its_own_is_dropped_with_a_message() {
        let base = Instant::now();
        let mut state = visible(base);
        state.start_hosting(
            "h".to_string(),
            HostedNetwork {
                ssid: "x".to_string(),
                passphrase: "y".to_string(),
            },
        );
        state.hosting_lost();
        let guidance = eval(&state, at(base, 1));
        assert!(!guidance.group_exists && guidance.hosted.is_none());
        assert!(guidance.last_error.is_some());
    }
}
