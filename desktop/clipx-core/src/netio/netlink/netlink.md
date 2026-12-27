# Clipx Network Link Policy and Requirements

## 1. Purpose

Clipx is a cross-platform application that allows devices to discover one another and exchange clipboard content and files over local networks.

The Network Link subsystem (Netlink) provides a common abstraction over the networking interfaces available on the local device.

Its purpose is to discover, monitor, and manage local network links so that Clipx can use multiple networking interfaces simultaneously.

Netlink must not assume that a device has only one active network connection or that all communication must use the operating system's default network.

This document defines the networking requirements, policies, and implementation rules that platform providers and other Netlink components should follow.

## 2. Core Networking Principles

### 2.1 Multiple links are supported

A device may have several network links available simultaneously.

Examples include:

- Wi-Fi connected to a router.
- Wi-Fi Direct connected to another device.
- Ethernet connected to a local network.
- A mobile hotspot provided by the device.
- Cellular connectivity.
- VPN or other virtual network interfaces.

Netlink must be capable of tracking multiple links at the same time.

It must not enforce a single globally selected or preferred network interface.

### 2.2 Interface existence is different from connectivity

A network interface may exist without being connected to a network.

An interface may also be operational without having an assigned IP address.

Therefore:

- An interface must not be excluded merely because it has no IP address.
- An interface must not be considered ready solely because it exists.
- Interface state, network configuration, and Clipx readiness must be represented separately.
- Interfaces that are currently unavailable may still be tracked so their future state changes can be detected.

### 2.3 Local link availability is different from peer reachability

Netlink manages local networking resources.

It does not determine whether a particular remote Clipx device is reachable.

A link may be ready even when no peers have been discovered through it.

Likewise, a peer may be reachable through several different links.

Peer discovery and peer-path tracking belong to the discovery or peer-management subsystem.

### 2.4 Platform independence

The common Netlink model must not depend on operating-system-specific networking types or APIs.

Platform providers are responsible for translating native networking information into Clipx's common types.

The common manager should not need to know whether information came from Windows, Linux, Android, or macOS.

## 3. Link Identification and Classification

### 3.1 Link identity

Every tracked interface must have a platform-provided identifier.

The identifier should represent the interface itself, not its IP address.

IP addresses can change during the lifetime of an interface. Such changes must not automatically be treated as the removal of one interface and creation of another.

### 3.2 Link kinds

Clipx primarily uses:

- Ethernet
- Wi-Fi
- Wi-Fi Direct

Other interface types may be reported even when they are not currently used for local Clipx communication.

Examples include cellular and tunnel interfaces.

A mobile hotspot is generally classified as Wi-Fi, with its role represented separately.

### 3.3 Network roles

The role describes how the local device participates in the network.

Examples include:

- Infrastructure client
- Hotspot provider
- Wi-Fi Direct group owner
- Wi-Fi Direct client

The role must not be confused with the underlying link technology.

## 4. Interface State and Readiness

### 4.1 Interface state

Interface state describes the operational condition reported by the operating system.

It does not guarantee:

- An assigned IP address.
- A valid route.
- Internet connectivity.
- Reachability to another device.
- Successful Clipx communication.

### 4.2 Link readiness

Readiness describes whether Clipx can use the link for its networking operations.

A link may be operational but not ready because it lacks the configuration required for the intended operation.

Readiness must not be determined solely by whether DHCP succeeded. Static and automatically assigned addresses may also provide usable configurations.

Peer discovery must not be a prerequisite for declaring a local link ready.

Readiness is derived by the manager, not reported by providers. The exact rule is in section 11.

### 4.3 Unknown information

Platform implementations should report "Unknown" when information cannot be reliably determined.

They must not invent state, kind, role, or metrics to fill missing platform capabilities.

## 5. Address Information

A link may have zero or more assigned IP addresses.

Both IPv4 and IPv6 addresses should be reported.

Where available, address information should include the subnet prefix length.

Platform providers should report the addresses actually assigned to the interface, including applicable link-local addresses.

An empty address collection is valid and does not mean the interface does not exist.

Address changes should update the existing link rather than automatically create a new link.

IPv6 addresses are reported and tracked, but they do not yet make a link ready (see section 11).

## 6. Discovery and Communication Requirements

### 6.1 Multiple-link discovery

Clipx should be able to perform discovery over multiple usable links simultaneously.

Discovery must not assume that the default network interface is the only interface capable of reaching another Clipx device.

### 6.2 Multiple peer paths

The same peer may be discovered through multiple local links.

For example, a peer may be reachable through both infrastructure Wi-Fi and Wi-Fi Direct.

These paths must not overwrite one another merely because they belong to the same peer identity.

Each path should retain its associated local link and remote socket address.

### 6.3 Link-aware communication

When necessary, Clipx must be able to associate network operations with the intended local link.

Listening on a wildcard address does not, by itself, guarantee that an outbound connection uses a particular interface.

Platform-specific binding and routing behavior must be considered when implementing link-aware communication.

A provider that cannot bind a socket to a link must return an error. It must never silently ignore the request.

### 6.4 No assumption of Internet access

Local Clipx communication must not require Internet connectivity.

A network may be usable for local device communication even when it has no Internet access.

## 7. Platform Provider Requirements

Every platform provider should:

1. Enumerate the relevant local network interfaces.
2. Report their available names, identifiers, kinds, roles, and states.
3. Report assigned IP addresses and prefix lengths where available.
4. Preserve interfaces that currently have no addresses or are disconnected.
5. Provide accurate information without assuming all operating systems expose the same capabilities.
6. Report platform errors through the common platform error type.
7. Support monitoring of network changes where the platform provides suitable mechanisms.
8. Expose platform-specific operations through the common provider boundary when required by Netlink.
9. Never report readiness. Report links as `PlatformLink`, which has no readiness field.
10. Treat `watch` as a bare "something changed" signal. The manager re-reads the links after every notification, so providers should not try to encode state in it.
11. Declare optional abilities as capabilities, and declare one only if it works on the current platform and OS version.
12. Report `changed_system = false` when an activation changed nothing because the platform was already in the requested state.
13. Never report raw Wi-Fi Direct peers as links. A provider that lets the user pick peers reports them through `watch_p2p` and `p2p_snapshot`; Android connects to Clipx peers itself and does not expose them.
14. Declare can_wifi_direct_p2p only where the OS supports non-legacy P2P.
15. Declare a capability when the platform can do the operation, even if it needs a permission or the user's involvement. Report those requirements through `activation_support`, not by leaving the capability out (see section 13.8).
16. Report a limitation honestly. An operation that cannot be done, or cannot be undone, must say so instead of appearing to succeed.

Platform implementations should use native APIs where appropriate rather than relying on one generic interface-enumeration mechanism for every networking capability.

**Known limitation of the generic fallback provider.** The generic provider is built on `if-addrs`, which lists interfaces by address. An interface with no assigned address is therefore not reported, which conflicts with requirement 4 and section 2.2. Platform-specific providers must report such interfaces.

## 8. Manager Responsibilities

`NetworkLinkManager` is responsible for:

- Obtaining the initial interface snapshot.
- Maintaining the current collection of tracked links.
- Sanitizing provider data: dropping links with empty or duplicate ids, removing invalid prefix lengths, and ordering links and addresses deterministically.
- Deriving readiness for every link.
- Detecting additions, removals, and changes.
- Updating link state, readiness, and address information.
- Maintaining the aggregate network status.
- Coordinating platform-specific networking operations.
- Tracking the activations it created and undoing them on shutdown.
- Publishing common link events when changes need to be communicated.
- Providing consumers with the current link snapshot.

The manager must not own remote peer identities or peer discovery state.

## 9. Event Policy

Platform-specific changes should be translated into common Clipx link events by the manager.

Events describe changes to local links, such as:

- A link being added or removed.
- An interface changing operational state.
- A link becoming ready or no longer ready.

Link events are `Added`, `Removed`, `StateChanged`, `ReadinessChanged`, `AddressesChanged`, and `RoleChanged`.

Changes to a link's name, kind, or metrics update the snapshot silently and produce no event.

The manager is responsible for updating its current snapshot before publishing the corresponding event.

Consumers should not assume that events are a permanent or complete history of network state. They should be able to retrieve the latest snapshot when necessary. A subscriber that falls behind should re-read the snapshot.

## 10. Implementation Rules

- Do not assume there is only one active network interface.
- Do not use an interface's IP address as its identity.
- Do not discard interfaces simply because they have no assigned addresses.
- Do not equate interface existence with operational state.
- Do not equate operational state with Clipx readiness.
- Do not equate link readiness with peer reachability.
- Do not assume DHCP is the only way an interface obtains an address.
- Do not assume Internet access is required for local communication.
- Do not assume the operating system's default route is suitable for every peer.
- Do not assume every platform supports the same networking capabilities.
- Do not let platform-specific implementation details leak into the common network model.
- Do not allow one peer's newly discovered path to silently replace its other valid paths.
- Do not select one global link; choose per peer path.
- Do not let a provider decide readiness.
- Do not treat a discovered P2P device as a link.

## 11. Readiness Rule

A link is ready when it is not known to be down and has at least one usable IPv4 address.

11.1 A state of `Down` is never ready. `Up` and `Unknown` are both allowed.

11.2 A usable address is not unspecified, loopback, multicast, or broadcast.

11.3 Static, DHCP, and link-local addresses all count.

11.4 IPv6 addresses are reported but do not yet make a link ready, because discovery and transport are IPv4-only today.

11.5 Readiness is derived by the manager and never reported by providers.

11.6 Readiness says nothing about peers. A ready link may have no discovered peers.

## 12. Path Selection

12.1 There is no global preferred link. Selection happens per peer path, when a peer is contacted.

12.2 A path consists of a peer, a local link, and a remote address. A peer may have several paths, and a new path must not replace the others.

12.3 Only ready links are candidates for new paths. When a path's link is removed or stops being ready, the peer's other paths stay valid.

12.4 Where a received packet must be tied to a link, the manager matches the sender's address against link subnets. Two links on the same subnet cannot be told apart this way, so this must not be relied on for those cases.

12.5 To send through a chosen link, the caller uses the link's local address or asks the provider to bind the socket. A provider that cannot bind must return an error, never silently ignore the request.

12.6 Link metrics may be used to compare paths, for example to move a large transfer to a faster link. They are nominal figures and may be missing.

12.7 Peer-path storage and selection logic belong to discovery and transport, not to the link manager. The manager only provides the building blocks: link lookup by address, local address lookup, socket binding, and link metrics.

## 13. Activation

13.1 Activation means enabling Wi-Fi, starting a hotspot, creating a Wi-Fi Direct group, joining a network, or starting a P2P search. It always follows from something the user did (for P2P, opening Nearby Devices with the feature enabled).

13.2 The manager checks the provider's declared capabilities first. If the capability is missing, it fails with an "unsupported" error and does not call the platform.

13.3 Each activation returns an opaque handle that only the provider interprets.

13.4 Activations that report `changed_system = false` are not undone, so state the user set up themselves is left alone.

13.5 On shutdown the manager undoes the activations it made, newest first. A failure to undo one is logged and does not stop the rest.

13.6 Real Wi-Fi Direct (P2P).

**Who does what.** Core (the Controller) owns the common lifecycle and policy: when a search is asked for, stopped or torn down. Platform providers perform the native OS operations. Android uses the Wi-Fi Direct APIs (`WifiP2pManager`, DNS-SD service discovery). Windows uses the WinRT APIs (`WiFiDirectAdvertisementPublisher`, `WiFiDirectConnectionListener`, `WiFiDirectDevice`). Availability comes from the provider's capability, never the OS name. P2P adds no identity, pairing or transport of its own.

**Capability.** `can_wifi_direct_p2p` means the device can discover and connect to peers. It is separate from `can_host_wifi_direct_group`, which is hosting a legacy password network. Where P2P is unsupported the setting is disabled with an explanation and no search is started.

**Search.** When the feature is enabled and supported, entering Nearby Devices starts discovery and advertising. The provider may connect to Clipx devices it finds without a further Clipx prompt; the system's own confirmation still applies. Leaving the screen stops discovery and advertising and abandons a negotiation that has not formed a group. It keeps a formed group. Nearby Devices itself stays available when P2P is off or unsupported, showing devices found by ordinary discovery, pairing and Help.

**Desktop.** Off by default; the choice is kept in the UI's local preferences for now. The expanded P2P card in Nearby Devices starts the search. Collapsing it, leaving the screen or hiding the window stops the search and keeps connections. Turning the setting off also closes the connections Clipx holds. Android and desktop show the same radar and search hints.

**Windows peers.** Windows recognises another Clipx PC by a vendor tag in its advertisement; the lower nonce starts the connection and the other accepts. Android uses DNS-SD, which Windows does not, so Android-to-Windows P2P is not supported.

**States.** Searching, a raw peer seen, negotiating, group formed, and link usable are different things. Raw peers are never shown as devices and are never links. A link exists only once the platform confirms the group and the interface has an IPv4 address; it then has kind `WifiDirect` and the negotiated role. Normal Clipx discovery and transport run over it.

**Disabling.** Turning the feature off stops the search and removes the group Clipx formed. `disconnect_wifi_direct` is asynchronous: the provider answers only when the OS reports the group gone, or that removal failed (the core also gives up after `DISCONNECT_TIMEOUT`). A failure is reported in the guidance. A new search is refused while a disconnect is pending. Netlink updates the link when the provider signals the change and it re-reads the interfaces.

**Ownership.** The provider removes only a group it formed: one that answers its own connect request, or one that formed during a search and includes a device that advertised Clipx. The group's network name, as reported by the OS, is kept across restarts and forgotten once the group no longer exists. A group that Clipx cannot prove is its own is left alone. Known limit: a group that forms after the process dies mid-negotiation is not adopted and has to be disconnected in system settings.

13.7 Legacy Wi-Fi Direct (StartWifiDirectGroup) is a hosted password network. A device joins it like any Wi-Fi network (typed or from a QR code), so it works for devices without P2P support. It is independent of 13.6.

13.8 Support is not authorization. `capabilities` says whether the platform supports an operation. `activation_support` says what a request needs right now: it is `Supported`, `TemporarilyUnavailable` or `Unsupported`, and a supported request may additionally require a runtime permission, require the user to complete a system prompt, or carry platform limitations. These requirements combine. A user-mediated operation is therefore supported, not unsupported. Example: on current Android an app cannot switch Wi-Fi on, but it can ask the user to, so `can_enable_wifi` is declared and `activation_support` reports `requires_user_interaction`.

13.9 The manager gates every activation. It fails with `Unsupported` unless the capability is declared and the request is `Supported`, and with `Unavailable` when the request is `TemporarilyUnavailable`. In both cases the platform is not called. A request that needs a permission or the user is passed to the provider, which asks for it. The core does not know how.

13.10 A provider that needs the user starts the system prompt itself and reports what actually happened. If the user declines, a permission is refused, or the prompt cannot be shown, `activate` fails with a message that says so. It never reports success for something that did not happen. A prompt may only be shown when the user can see it (for example the app is in the foreground), and a provider that cannot show one reports that.

13.11 An activation that the platform cannot undo, such as turning Wi-Fi on where the app may not turn it off, still reports `changed_system = true` because the system did change. Its `deactivate` leaves the setting alone and succeeds. This matches the Controller policy that turning the radio on is a persistent setting and is not reverted at shutdown.

13.12 Radio state is an observation. `wifi_radio_state` reports whether the Wi-Fi radio is on, off, absent, or not known. It never guesses: a provider that cannot tell returns `Unknown`, and callers must then make no claim about it. It is cheap to call, because the Controller asks about once a second.

## 14. Startup State

14.1 The status is `Starting` until the first snapshot is read, then `NoReadyLink` or `HasReadyLink`.

14.2 Discovery and transport must not start until the status is `HasReadyLink`.

14.3 Waiting for a ready link must never block activation requests. Otherwise a device with no network could never create one.

14.4 A failed first read must not leave the status at `Starting`. It becomes `NoReadyLink` so that startup can continue.

## 15. Design Objective

Netlink should provide Clipx with an accurate, continuously maintainable view of the local networking resources available to the application.

It should enable discovery and transport to make use of multiple network links without coupling those subsystems to individual operating-system networking APIs.

The central objective is not to select one network for the entire application, but to make the available local networking paths visible and usable where appropriate.