# Core Controller and Automation Policy

**Status:** Normative. This policy applies to every branch and release of `clipx-core`, whether or not the Controller is fully implemented. Where the code and this document disagree, the disagreement is a defect: fix the code, or amend this document in the same change.
**Scope:** Cross-platform `clipx-core`.
**Related documents:** The Netlink policy (`netio/netlink/netlink.md`), which owns link identity, readiness and activation mechanics. This document owns cross-component automation and guidance.

## How to read this document

- **MUST / MUST NOT** are requirements. **SHOULD** is a strong default that needs a recorded reason to deviate from. **MAY** is optional.
- Components are named by role (Netlink, Discovery, Transport, DeviceManager, the composition root), not by file or line, so the policy stays valid as code moves.
- Section 19 is a conformance checklist. A reviewer can use it at any time to judge whether a change respects this policy, including before the Controller exists.
- Examples of existing behaviour are illustrations. If they stop being true, the rules around them still hold.

## 1. Purpose and invariants

The Core Controller is a platform-independent coordinator inside Clipx Core. It observes state and events from other components, evaluates configured policies, and asks the component that owns a capability to act. It exists so that cross-component decisions, such as "there is no usable network, what should we offer the user?", have one place to live without any subsystem taking on another's job.

It is a deterministic, policy-driven coordinator. It is not an AI system (an AI-assisted policy MAY be added later, but only under the rules in section 6 and section 20), not a networking implementation, and not a replacement for the managers that do the underlying work.

The first and primary use of the Controller is network startup, network recovery, and useful connection guidance. Other policies can be added without redesigning it.

These invariants hold for every policy, now and later:

1. **Coordinate, don't own.** The Controller decides *that* something should be attempted. The owning component decides *how*, and validates and executes it.
2. **Observation is not consent.** Discovering a device, a network or a peer never authorises pairing, joining, accepting or changing system state.
3. **No silent system changes.** Automation never changes radio, hotspot, group or network state beyond what the user has specifically enabled.
4. **Never undo user-owned state.** Clipx only reverts what Clipx changed and still owns.
5. **Qualified claims.** Status and guidance say what was observed, not what must be true.
6. **Bounded behaviour.** Every wait has a deadline, every retry has a limit and a backoff, and everything stops promptly on shutdown.

## 2. Terminology

- **Core Controller:** The long-running core task that receives observations and coordinates policy decisions.
- **Automation policy:** A separately defined set of rules for one area of behaviour, such as network recovery or discovery guidance.
- **Observation:** A fact reported by another component, such as a ready link appearing or a peer announcement being received.
- **Intent:** A requested outcome, such as "enable Wi-Fi, because the user allowed it".
- **Action:** A concrete request to the component that owns the needed capability.
- **Recommendation:** Guidance shown to the user when an action needs a decision or cannot be performed automatically.
- **Capability:** An operation a platform implementation explicitly reports it can perform. A capability is not proof that the operation will succeed in the current environment.
- **Ready link:** A link that Netlink has derived as ready under its readiness rule. Readiness says nothing about link kind or about peers.
- **Local-network link:** A ready link whose kind can carry local peer traffic: Ethernet, Wi-Fi, or Wi-Fi Direct (see section 8).
- **Settle window:** The period the Controller waits after link state changes before treating the new state as stable (see section 10).

## 3. Architectural position

The Controller belongs at the core orchestration level. It is not part of Netlink, Discovery, Transport or DeviceManager.

```text
CoreService (composition root)
│
├── NetworkLinkManager ───── platform NetworkLinkProvider
├── Discovery
├── Transport
├── DeviceManager
├── ClipboardManager
├── CoreController
│   ├── NetworkRecoveryPolicy
│   ├── DiscoveryGuidancePolicy
│   └── future policies
│
└── IPC / platform event bridge ───── UI
```

The composition root constructs the components, connects their channels, starts their tasks and coordinates shutdown. The Controller is a sibling task, not their parent and not a hidden subtask of Netlink.

The Controller observes Netlink closely because network availability matters so much to Clipx, but it stays independent of any networking implementation. Adding automation for a non-network subsystem MUST NOT require platform-specific code in the Controller.

## 4. Responsibilities and boundaries

### 4.1 The Controller is responsible for

1. Observing relevant state and events from core components.
2. Keeping a compact view of the conditions its enabled policies need.
3. Evaluating policies at startup, on relevant state changes, and when deadlines expire.
4. Sending requests to the component that owns the required capability.
5. Avoiding duplicate, conflicting or rapidly repeated actions.
6. Tracking the outcome of actions it requested, including failures and timeouts.
7. Publishing meaningful state changes, recommendations and requests for user decisions.
8. Respecting user preferences, consent requirements, platform capabilities and shutdown.

### 4.2 The Controller MUST NOT

- Enumerate operating-system network interfaces itself.
- Open, bind or manage discovery or transport sockets.
- Implement Windows, Linux, Android, macOS or iOS networking APIs, or call any native OS API directly.
- Derive link readiness independently of Netlink.
- Own peer identities, peer paths, trusted-device records or live transport connections.
- Replace Discovery, Transport, DeviceManager, ClipboardManager or Netlink.
- Make UI presentation decisions or contain UI-framework code.
- Bypass capability checks or authority checks.
- Pair with, trust or accept an unknown device because it was discovered.
- Treat the absence of announcements as proof that no Clipx device exists.

It coordinates through narrow, typed messages and public component APIs, and MUST NOT gain unrestricted access to another component's internal state.

### 4.3 Connection resilience is not the Controller's job

Behaviour that concerns an individual peer connection stays in Transport and DeviceManager. That includes dropping peer paths and closing connections when their link disappears, verifying and replacing an unresponsive connection when the same peer reconnects, liveness pings and idle timeouts, and retrying or resuming transfers.

The Controller MAY surface the result of that behaviour to the user as guidance. It MUST NOT duplicate or compete with it.

## 5. Inputs and outputs

### 5.1 Inputs

| Source | Useful observations |
|---|---|
| Netlink | Initial status, current link snapshot, link additions/removals, readiness, address and role changes, link kinds, provider capabilities, activation outcomes. |
| Discovery | Per-link announcement activity, first/last peer observations, discovery availability, listener/broadcaster failure (as defined in section 12). |
| Wi-Fi Direct provider operations | Whether P2P discovery is supported, nearby P2P peers, pending incoming requests, operation results. |
| DeviceManager | Peer visibility and changes, trusted-device status through a narrow query or event, connection-state changes. |
| Core lifecycle | Startup, shutdown, subsystem failure or restart. |
| Settings | User-selected automation permissions, preferred connection strategy, timing preferences. |
| UI / IPC | Explicit user choices, approvals, cancellations, requests to try a connection method. |

Inputs are snapshots or events with clear ownership. A "something changed" notification normally causes the Controller to read the current snapshot rather than rebuild state from an event history.

### 5.2 Outputs

The Controller MAY:

- Request an operation from Netlink, subject to policy, authority and capability checks.
- Ask Discovery to start, stop or refresh a supported mode, when such a command interface exists.
- Send a narrow command to another component that owns the requested operation.
- Publish controller state, progress, recommendations and decision requests through the core event/IPC boundary.
- Record the reason for each decision in diagnostics, without secrets.

### 5.3 Internal contracts

Contracts stay small and typed:

- **`ControllerInput`:** lifecycle change, network status/snapshot change, discovery observation, peer-state change, settings update, action result, or user decision.
- **`ControllerCommand`:** update policy settings, retry an action, select a strategy, or submit a user decision.
- **`ControllerEvent`:** status changed, recommendation available, user decision required, action started/completed/failed, or recovery exhausted.
- **`AutomationPolicy`:** evaluates a snapshot plus the relevant input and returns zero or more proposed intents. It never performs platform operations.
- **`ControllerActionExecutor`:** validates and dispatches an intent to the owning component, then reports the result. All capability, authority and consent checks happen here, once, so no policy can bypass them.

## 6. Policies and extensibility

The Controller supports multiple independent policies. Each policy has a defined purpose, inputs, permitted actions, settings and tests. The initial set is:

- **`NetworkRecoveryPolicy`:** startup without a usable link, and recovery after all usable links are lost.
- **`DiscoveryGuidancePolicy`:** interprets discovery observations and prepares guidance when a link is usable but no peer announcements have been observed.

Later policies (reconnect guidance, resource-aware transfer suggestions, and similar) are added only when a real cross-component decision exists. Ordinary component-local behaviour stays in its owning component.

"Pluggable" means policies can be registered, enabled, disabled and configured independently within a build. It does not mean runtime loading of third-party code; dynamic plugins, scripting engines and executable extensions are out of scope. Builds choose policies through normal Rust module and feature selection, and runtime settings enable or disable policies that are present. The Controller reports which policies are available instead of assuming every build has every capability.

An AI-assisted policy, if ever added, is an ordinary policy. It proposes intents, nothing more. It has no extra authority, cannot call components directly, and passes through the same executor and consent checks as any other.

## 7. Automation authority and user consent

### 7.1 Authority levels

1. **Observe:** inspect state and report status. No system change.
2. **Recommend:** explain an available action and let the user choose it.
3. **Opt-in automation:** perform only the specific actions the user has enabled.
4. **Explicit confirmation:** require a current user decision for actions that expose, join, replace or materially change a network, or that accept an incoming peer request.

A general "automatic" setting MUST NOT grant permission for every possible action. Each automated action has its own setting. Defaults are conservative: introducing or upgrading the Controller MUST NOT start changing radio, hotspot, group or Wi-Fi Direct state on an existing installation.

### 7.2 Default authority per operation

| Operation | Default policy |
|---|---|
| Observe links and report readiness | Automatic. |
| Start ordinary Clipx discovery once its startup prerequisites hold | Automatic. |
| Report that no announcements have been observed on a link | Automatic, with qualified wording and a configured observation period. |
| Enable the Wi-Fi radio | Only when the user enabled this specific behaviour, or after a user decision. Check the provider capability first, and satisfy section 7.4. |
| Start real Wi-Fi Direct discovery / become discoverable | User-configurable. Automatic only after the user explicitly enabled this mode. |
| Connect to a selected Wi-Fi Direct peer | User-initiated. A future opt-in for trusted peers requires a verifiable Clipx identity from the P2P provider (section 11.2). |
| Accept an incoming Wi-Fi Direct request | Explicit user confirmation. A future trusted-peer exception is a separate setting and requires verified identity. |
| Start a legacy Wi-Fi Direct group and expose credentials | User-initiated or explicitly confirmed. |
| Start a mobile hotspot or share an upstream connection | User-initiated or explicitly confirmed. |
| Join a network using supplied credentials | Explicit user action, such as scanning or accepting a join QR code. |
| Turn Wi-Fi off and on as an automatic "reset" | Never automatic. |
| Pair with or trust a newly discovered peer | Always the normal pairing/trust flow. |

A later policy may automate a narrowly defined additional action, but only after documenting the user setting, platform requirements, failure behaviour and privacy impact here.

### 7.3 Authority MUST be enforced in the request path

Authority is a property of how a request is made, not of a comment. The common activation path MUST carry the request's origin (at minimum: a direct user request, or an automated request together with the specific automation permission it relies on) and MUST reject an automated request that has no matching permission. Alternatively the Controller MAY be the sole gateway for automated requests, provided no other component can reach the automated path.

A documentation rule such as "activation must be user-initiated" is not an enforcement boundary. Until the origin is enforced in code, no automated activation may ship.

### 7.4 Preserve user-owned state

The Controller MUST NOT undo a network or radio state that the user had already established, and MUST NOT infer ownership from the fact that something is currently active. It relies on Netlink's activation outcome and lifecycle tracking: an activation that changed nothing is never undone by Clipx.

An activation that did change the system records that Clipx changed it, but that alone does not prove that reverting it later is still safe: the user or the OS may have started depending on the new state in the meantime.

### 7.5 Persistent settings versus temporary resources

Netlink and the Controller MUST distinguish a persistent system setting from a temporary resource created for one Clipx session:

- **Temporary resources:** a Clipx-created hotspot, legacy group, or P2P advertisement. These have explicit cleanup ownership and are removed on shutdown.
- **Persistent settings:** turning the Wi-Fi radio on. After the user has opted into automatic enablement, this is treated as a persistent system preference. It MUST NOT be turned off at shutdown merely because Clipx turned it on.

If a build chooses to restore a previous radio state instead, the provider MUST implement an ownership-aware restoration contract: it detects intervening user or system changes and declines to revert a state that is now in use.

**Automatic Wi-Fi enablement MUST NOT be enabled in any build until one of these two semantics is implemented and documented**, because blanket "undo everything on shutdown" can disconnect unrelated applications and undo a connection the user made while Clipx was running.

## 8. Network state model

The Controller keeps these conditions separate and never collapses one into another:

- **Interface exists:** the OS reports an interface.
- **Link is ready:** Netlink derives that the link meets the readiness rule (not down, usable IPv4 address). Readiness is independent of link kind.
- **Local-network link:** a ready link whose kind can carry local peer traffic (Ethernet, Wi-Fi, Wi-Fi Direct).
- **Peer observed:** a valid Clipx announcement or other validated peer observation arrived through a path.
- **Peer connected:** the normal transport and device flow established a connection.
- **Alternative capability available:** the provider reports support for an operation such as Wi-Fi enablement, hotspot hosting, legacy Wi-Fi Direct group, or real P2P.

A ready link with no discovered peers is still a ready link, and MUST NOT be reported as a failed network. An available Wi-Fi Direct peer is not a link; a P2P link exists only after group formation succeeds and Netlink reports the resulting interface.

The Controller uses the current Netlink snapshot and provider capabilities as its source of truth. It MUST NOT assume a device has one usable interface, or pick one global preferred link for all peers.

### 8.1 Readiness is not usability for Clipx recovery

Because readiness ignores link kind, a device can be "ready" through an interface that cannot reach local peers (for example a VPN tunnel, or cellular). A device whose only ready link is a tunnel is, for Clipx's purposes, in the same position as a device with no ready link.

Therefore:

- Recovery and guidance MUST be keyed on the existence of a **local-network link**, not on Netlink's overall status alone.
- Links of kind Tunnel or Cellular are reported to the UI but do not satisfy "a usable link exists" for recovery.
- A provider that cannot reliably tell Wi-Fi or Ethernet from a tunnel (for example one that reports every interface with the same generic kind) cannot support automatic recovery. On such a platform the Controller MUST operate at Observe or Recommend only, and its guidance MUST NOT name a medium ("Wi-Fi", "Ethernet") it cannot establish.
- Discovery MAY still start on any ready link; this section limits only what the Controller concludes and automates.

## 9. Network startup policy

The Controller starts with the core and does not block other tasks while waiting for networking.

1. Subscribe to the relevant event sources before relying on notifications.
2. Read the initial Netlink status and link snapshot.
3. If a local-network link exists, publish the available-link summary and enter monitoring and discovery-guidance mode. Do not activate another network merely because no peer has been seen.
4. If no local-network link exists, evaluate the user's recovery settings and the provider's capabilities (section 8.1 applies).
5. If the user enabled automatic Wi-Fi enablement, section 7.4 and 7.5 are satisfied, and the provider reports the capability, request Wi-Fi enablement. Otherwise present the option.
6. Wait a bounded period for Netlink's next snapshot or status change. Do not poll aggressively or repeat the same request.
7. If a local-network link appears, end the recovery branch and let ordinary discovery proceed.
8. If none appears, evaluate supported direct-connection alternatives and present the appropriate choices. Do not silently start every available mode.
9. Keep monitoring. A later interface appearance or readiness change MUST be handled even if the first attempt failed.

Every wait is a configured or centrally defined timeout with a clear failure result, never an unbounded sleep or a tight retry loop.

### 9.1 Startup ordering

- The Netlink monitor and the Controller start early. The Controller MUST be able to request a permitted activation while the system has no ready link, or it could wait forever for the condition it exists to help create.
- Discovery MAY keep a startup gate that waits for Netlink to report a ready link. Waiting MUST NOT block activation or recovery requests. Once started, Discovery MUST subscribe to link events before reading its initial link snapshot if it keeps per-link state, and it keeps responding to later link changes.
- The passive transport listener (a wildcard TCP listener) is a separate case. It MAY start before any link is ready, because a passive listener can stay up while interfaces change. Outbound connection attempts and link-specific operations still need a valid path.
- Who owns the Discovery start gate MUST be stated in one place. While the composition root owns it, the Controller does not start or stop Discovery. If ownership moves to the Controller, the composition root MUST stop doing it.

## 10. Network recovery policy

Recovery applies both at startup and after a runtime loss of connectivity.

### 10.1 While a local-network link remains

- Keep using the remaining links.
- Do not enable Wi-Fi, create a hotspot or start a direct network merely because another link disappeared.
- Discovery and DeviceManager update or remove paths for the changed link themselves (section 4.3).
- Publish a status update when the set of usable links materially changes.

### 10.2 Settle window (hysteresis)

Link state can flap, for example when Wi-Fi drops and returns every few seconds, or when a provider only polls periodically. The Controller MUST NOT enter recovery, change the UI phase, or attempt an action on a single transient transition. It waits for a **settle window**, a configured or centrally defined duration, after the last relevant change, and re-reads the snapshot before acting. Repeated flapping MUST NOT multiply actions or notifications; cooldowns apply (section 14).

### 10.3 When the last local-network link is lost

1. After the settle window, enter a recovery state and publish that Clipx currently has no usable link.
2. Observe whether interfaces are returning before taking further action.
3. Apply only the actions the user's settings permit.
4. If an action is attempted, wait for its result and for Netlink to report the resulting link.
5. If the action fails, is unsupported or times out, move to recommendations. Never retry indefinitely.
6. If a usable link returns by any route, cancel obsolete timers and return to monitoring.

The Controller MUST NOT toggle Wi-Fi off and on to force recovery. A radio cycle can disconnect the user from a router and disrupt other applications. A future, explicitly requested diagnostic reset would be a separate design with a visible warning and platform-specific confirmation.

### 10.4 Determining radio state

"No usable link" does not say whether the Wi-Fi radio is off, Wi-Fi is on but unattached, an interface has no usable address, or only non-Wi-Fi interfaces exist. If a decision depends on "Wi-Fi is off" versus "Wi-Fi is on but not connected", Netlink MUST expose a platform-neutral radio-state observation (for example On, Off, Unavailable, Unknown). The Controller MUST NOT guess radio state from the absence of a ready link, and treats Unknown as "do not automate".

## 11. Connection strategies and their meanings

The Controller can guide the user through more than one way to establish a local network. The strategies are distinct and MUST NOT be conflated.

### 11.1 Existing infrastructure network

Wi-Fi connected to a router, or Ethernet on a LAN. If a local-network link is ready but no announcement has been observed for a configured period, the Controller MAY explain:

- which local link Clipx can use;
- that no announcement was observed on it during the observation period; and
- that the other device may need to join the same network and have Clipx running.

It MUST NOT claim that no compatible device exists, or that the router is misconfigured, based on silence. The other device may be off, the app may not be running, broadcast or multicast may be blocked, or the devices may be on different networks. The UI MAY also offer a direct-connection alternative when the platform supports one.

Clipx MUST NOT read or reveal a saved router password to build a QR code. Sharing credentials of a user-managed network is a separate, explicit operation and is never implied by discovery guidance.

### 11.2 Real Wi-Fi Direct (P2P)

Real P2P uses the provider's peer discovery and negotiated connection, not the SSID/passphrase flow. The Netlink contract expresses it as: start P2P discovery, observe peers and incoming requests, connect to a peer or accept a request, and then see the resulting group as an ordinary link in the link snapshot.

- Starting P2P discovery does not mean a usable link exists. The Controller waits for the connection result and then for Netlink to report the link.
- The local capability is necessary but not sufficient to prove a particular remote device can connect: drivers, OS versions and the peer's implementation all matter. Device type alone is never a guarantee.
- P2P discovery or advertising MAY be automatic only under an explicit user preference. Connecting to a selected peer is user-controlled, except that with the feature enabled and Nearby Devices open, a provider MAY connect to a device advertising the Clipx service; the system confirmation still applies and pairing is still required. Accepting an unidentified incoming request is always user-controlled.
- Automatic negotiation with a known, trusted peer MAY be added only if the P2P provider supplies a verifiable Clipx identity for the peer and the Controller can check that device's permission. A provider peer ID plus a display name is not sufficient for that decision.
- Normal Clipx pairing and trust still apply after network-level connectivity exists.

### 11.3 Legacy Wi-Fi Direct group

A legacy group is a hosted Wi-Fi network with join credentials: one device creates the group and receives credentials, another joins with them. It is a compatibility path for devices that cannot negotiate real P2P. It is not P2P discovery and does not mean a peer was found or connected.

It is a guided, user-confirmed flow:

1. The user chooses to host a legacy group.
2. Netlink checks the capability and creates the group.
3. The returned credentials go only to the intended UI surface, as a short-lived QR or join display.
4. The other device scans or accepts the details and joins through its own platform provider.
5. The Controller waits for Netlink to report the formed link, and normal discovery proceeds.

Credentials MUST NOT be logged, broadcast in ordinary status events, persisted unnecessarily, or exposed to unrelated IPC clients.

### 11.4 Mobile hotspot

A hotspot is a distinct platform feature and MUST NOT be conflated with either Wi-Fi Direct mode. Whether it creates a local-only network or shares an existing upstream connection varies by platform. The Controller offers hotspot hosting only when the capability is reported and the user chose or enabled it, and it explains the platform's sharing semantics when known. It MUST NOT assume a hotspot needs, or lacks, an upstream connection.

### 11.5 Strategy selection

The Controller ranks strategies by actual provider capability, user settings and the current situation, never by hard-coded device-type assumptions. A reasonable order for guidance:

1. Reuse any ready infrastructure or Ethernet link.
2. If enabled and supported, enable Wi-Fi and wait for an ordinary network.
3. Offer real P2P when supported locally and the other device is compatible.
4. Offer a legacy group when supported and a credentials-based join is appropriate.
5. Offer a hotspot only when its semantics suit the goal and it is supported.

This is a guidance order, not a sequence to launch automatically. The user's choice and each attempt's result decide what happens next.

## 12. Discovery health and "no peer observed" guidance

`NetworkStatus` alone cannot tell the user whether a link has produced discovery traffic. Discovery therefore provides an observation channel to the Controller. It is an observation channel, not a second owner of peer identity or path state: DeviceManager remains the owner of seen, trusted and connected peers.

The observation contract MUST report at least:

- the local link identifier, when it can be determined reliably;
- the time of the most recent valid announcement seen on that link;
- whether the listener and broadcaster are active or failed; and
- whether any peer was observed during the current observation window.

### 12.1 Defining "failed"

Individual announcement sends can fail without discovery being unhealthy. For example, a global-broadcast fallback target routinely fails with "network unreachable" when there is no default route while per-interface sends succeed. The contract MUST define failure at the level of the component:

- the **listener** has failed if its socket cannot receive;
- the **broadcaster** has failed if its socket errors, or if *every* target fails over a sustained period;
- a single failed target is not a failure and MUST NOT surface as one.

### 12.2 Wording and timers

Guidance uses qualified wording, for example:

> Clipx can use Wi-Fi (Home network), but has not received a Clipx announcement on this link recently. Check that the other device is on the same network and that Clipx is running.

It MUST NOT say "There are no Clipx devices on this network." A quiet period is evidence that no announcements arrived, not that no device exists. Timers are per link, reset by relevant observations, and rate-limited so the UI is not interrupted repeatedly. Guidance that names a medium requires a link kind the provider classified reliably (section 8.1).

## 13. UI and IPC boundary

The Controller is part of the core. It MUST NOT depend on React, Tauri, Android Activities, Compose or any UI framework. It publishes small domain-level events through the existing core event boundary, and the platform bridge turns them into UI updates.

Network and controller status and user-decision requests need explicit event types with matching IPC and FFI support. Extending the event model MUST be version-compatible: a UI that does not know a new event keeps working. The UI needs enough to show:

- ready links and useful labels (Wi-Fi, Ethernet, Wi-Fi Direct, and so on, where known);
- the current connection or recovery phase;
- whether discovery has observed peers on a link;
- a recommendation and the reason for it;
- which decisions the user can make;
- progress and result of an action.

The UI MUST NOT decide on its own to enable Wi-Fi, create a group or retry a strategy. It sends the user's chosen action through authenticated IPC, and the Controller validates it against current state, policy, authority and capability.

Network credentials are sensitive. QR payloads and join credentials use a dedicated, narrowly scoped response or prompt path, not general status events. They are short-lived and never logged.

## 14. Reliability, lifecycle and diagnostics

The Controller MUST:

- start without blocking other core tasks;
- subscribe before depending on event delivery, then read current snapshots to close startup races;
- treat events as change notifications, not a durable log, and re-read the snapshot after a missed or lagged event;
- use bounded timeouts for activations and for waiting for a network to appear;
- use backoff and cooldowns so an action is not repeated rapidly;
- make actions idempotent where possible and never start a duplicate operation;
- cancel obsolete timers and recovery branches when a usable link returns;
- distinguish unsupported, denied, transient-failure and timed-out outcomes;
- give the UI a useful reason without exposing raw platform internals needlessly;
- stop promptly on shutdown and let the owning component clean up what it created.

It emits structured diagnostics that state the policy decision, the relevant link identifiers, the action requested and its result. It MUST NOT log Wi-Fi passphrases, QR payloads, authentication tokens or other secrets.

## 15. Existing automation and platform-native automation

### 15.1 Component-local automation stays where it is

Behaviour with a clear owning component and its own per-device or per-transfer state stays there and is not moved into the Controller. Examples: automatic connection to a newly discovered trusted device with auto-connect enabled, automatic clipboard sending that honours per-device and per-content-kind preferences, transfer retry and resume, user-controlled transfer pause/resume/cancel, link-loss connection closing, and stale-connection replacement.

A behaviour moves only when it genuinely needs decisions across several components. If it moves, its existing settings and observable behaviour are preserved.

### 15.2 One owner per platform operation

Some platforms have native automation outside Netlink, for example a mobile app's own Wi-Fi Direct flow, or a standalone desktop task that hosts or scans for a Wi-Fi Direct group. The rules are:

- For any platform operation there MUST be exactly one owner. Two implementations running at once cause competing operations, duplicate scans, socket or binding conflicts and unclear resource ownership.
- Native automation that the Controller is meant to coordinate MUST be brought behind the platform provider contract (or an explicit status/command contract) so the Controller can see its state and reconcile its links and cleanup. Starting a second, controller-owned copy while the native one stays active is forbidden.
- Native automation that is deliberately kept separate MUST be documented as platform-owned, with the coordination interface the Controller will use (or an explicit statement that none exists).
- A replacement MUST NOT remove the old implementation until it covers the behaviour still required, including platform lifecycle and permission handling. When the replacement is active on a platform, the old task MUST be removed or disabled there.
- Existing automatic behaviour MUST be reconciled with section 7: either preserved as an explicit, user-configurable mode, or intentionally changed with that change documented. It MUST NOT silently contradict the consent rules.

## 16. Capability honesty

- Provider capabilities reflect what the local platform implementation can actually do. Unsupported operations are reported as unsupported, never attempted and never offered.
- A capability advertised to *remote peers* (for example "supports Wi-Fi Direct") MUST reflect real local capability on that platform and build, not be declared unconditionally. The Controller MUST NOT use a peer's advertised capability or device type as proof of compatibility for a connection strategy. It treats them as hints.
- The Controller reports when an operation is unavailable through the current provider boundary instead of failing silently.
- Platforms without a full provider run the Controller at Observe or Recommend, as section 8.1 requires.

## 17. Alignment with the Netlink policy

This policy deliberately refines some Netlink rules. The two documents MUST be kept consistent and updated together. Netlink's text MUST say:

1. Activation is initiated either by an explicit user request, or by the Controller when a specific automation permission is enabled. Operations not covered by a permission remain user-confirmed. (Replaces any "always by the user, never automatically" wording.)
2. Real P2P discovery runs only while Nearby Devices is open and the feature is enabled (netlink.md 13.6). Accepting an unidentified incoming request stays user-controlled. Discovered P2P devices are not links; a link exists only after group formation.
3. Legacy Wi-Fi Direct stays distinct from real P2P. Group creation and credential display are user-confirmed by default.
4. The Discovery readiness gate stays if that remains the startup policy. The Controller and the monitor start before a ready link exists. A passive wildcard transport listener MAY start earlier. Link-dependent outbound operations need a usable path.
5. Waiting for a ready link never blocks activation or recovery requests.
6. Shutdown cleanup distinguishes persistent settings from temporary resources (section 7.5).
7. Readiness is independent of link kind, and link kind classification is what lets the Controller tell a local-network link from a tunnel (section 8.1).

No Controller implementation may silently contradict the Netlink policy.

## 18. Required behavioural tests

At minimum, policy tests cover:

- A ready Wi-Fi or Ethernet link at startup: no radio activation or alternate network is requested.
- Only a tunnel (or cellular) link is ready: treated as no local-network link; recovery behaves as for no link, subject to settings.
- A provider that cannot classify link kinds: the Controller stays at Observe/Recommend and names no medium.
- A ready link but no announcement during the observation window: the Controller reports "no announcement observed", not "no devices exist".
- Discovery send failure on a single target: not reported as discovery failure. All targets failing over the sustained period: reported.
- No usable link and automatic Wi-Fi enablement disabled: a recommendation is shown and Wi-Fi is not enabled.
- No usable link and automatic enablement enabled: enablement is requested only if supported, then the Controller waits for a real Netlink state change.
- Wi-Fi enablement unsupported, denied or timed out: the right outcome is reported, with no infinite retry.
- Link flapping inside the settle window: no recovery, no repeated actions, no notification storm.
- A usable link appears during recovery: recovery stops and the link is used.
- One of several usable links disappears: the others are kept, and no unnecessary recovery occurs.
- Automatic Wi-Fi enablement followed by shutdown: the radio is not turned off, unless the ownership-aware restoration contract says it is safe.
- An automated activation request with no matching permission is rejected by the activation path, not just by the policy.
- Real P2P unsupported: it is not offered.
- P2P discovery finds a peer: no link is reported until the group forms and Netlink reports the interface.
- An incoming P2P request: the Controller asks the user and does not accept automatically.
- A legacy group started: credentials reach only the intended flow and are absent from logs and general events.
- A hotspot requested: the Controller distinguishes it from legacy Wi-Fi Direct and reports platform prerequisites.
- Duplicate or reordered events and lagged subscriptions: the Controller re-reads the snapshot and stays consistent.
- Shutdown during an activation or wait: the Controller stops promptly and Netlink cleans up only what it owns.

## 19. Conformance checklist

A change conforms to this policy if all of these hold. Use it in review at any stage of the Controller's life:

- [ ] The Controller makes no native OS calls and opens no sockets.
- [ ] Every automated activation passes through the common path with an origin and a matching permission (7.3).
- [ ] No setting changes system state without its own specific opt-in (7.1, 7.2).
- [ ] Automatic Wi-Fi enablement exists only if the persistent-versus-temporary semantics are implemented (7.5).
- [ ] No code undoes state that Clipx did not change (7.4).
- [ ] Recovery and guidance are keyed on local-network links, not on bare readiness, and unreliable classification degrades to Observe/Recommend (8.1).
- [ ] Recovery has a settle window, deadlines, backoff and a retry limit (10, 14).
- [ ] Guidance wording is qualified and names only what was observed (11.1, 12.2).
- [ ] Discovery health defines failure at component level (12.1).
- [ ] Connection-level resilience remains in Transport and DeviceManager (4.3).
- [ ] Each platform operation has exactly one owner; no duplicate native and Controller flows (15.2).
- [ ] Credentials never appear in logs, general events or unrelated IPC (11.3, 13, 14).
- [ ] Capabilities advertised to peers reflect real local capability (16).
- [ ] The Controller and Netlink documents agree (17).

## 20. Governing principle

The Core Controller coordinates policy; component managers own capabilities; platform providers implement operating-system operations; and the UI presents information and gathers user decisions.

The Controller makes Clipx more helpful and resilient without becoming a second owner of networking, device or transfer state. Its intelligence comes from combining trustworthy observations and applying explicit policy, not from guessing, silently changing user settings, or bypassing the boundaries that keep the core maintainable. No policy, including an AI-assisted one, may directly perform an operation owned by another component; it submits an intent through the Controller's command and authorization flow.
