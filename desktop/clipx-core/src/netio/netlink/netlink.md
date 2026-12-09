# ClipX Network Link Policy and Requirements

1. Purpose

ClipX is a cross-platform application that allows devices to discover one another and exchange clipboard content and files over local networks.

The Network Link subsystem (Netlink) provides a common abstraction over the networking interfaces available on the local device.

Its purpose is to discover, monitor, and manage local network links so that ClipX can use multiple networking interfaces simultaneously.

Netlink must not assume that a device has only one active network connection or that all communication must use the operating system's default network.

This document defines the networking requirements, policies, and implementation rules that platform providers and other Netlink components should follow.

2. Core Networking Principles

2.1 Multiple links are supported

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

2.2 Interface existence is different from connectivity

A network interface may exist without being connected to a network.

An interface may also be operational without having an assigned IP address.

Therefore:

- An interface must not be excluded merely because it has no IP address.
- An interface must not be considered ready solely because it exists.
- Interface state, network configuration, and ClipX readiness must be represented separately.
- Interfaces that are currently unavailable may still be tracked so their future state changes can be detected.

2.3 Local link availability is different from peer reachability

Netlink manages local networking resources.

It does not determine whether a particular remote ClipX device is reachable.

A link may be ready even when no peers have been discovered through it.

Likewise, a peer may be reachable through several different links.

Peer discovery and peer-path tracking belong to the discovery or peer-management subsystem.

2.4 Platform independence

The common Netlink model must not depend on operating-system-specific networking types or APIs.

Platform providers are responsible for translating native networking information into ClipX's common types.

The common manager should not need to know whether information came from Windows, Linux, Android, or macOS.

3. Link Identification and Classification

3.1 Link identity

Every tracked interface must have a platform-provided identifier.

The identifier should represent the interface itself, not its IP address.

IP addresses can change during the lifetime of an interface. Such changes must not automatically be treated as the removal of one interface and creation of another.

3.2 Link kinds

ClipX primarily uses:

- Ethernet
- Wi-Fi
- Wi-Fi Direct

Other interface types may be reported even when they are not currently used for local ClipX communication.

Examples include cellular and tunnel interfaces.

A mobile hotspot is generally classified as Wi-Fi, with its role represented separately.

3.3 Network roles

The role describes how the local device participates in the network.

Examples include:

- Infrastructure client
- Hotspot provider
- Wi-Fi Direct group owner
- Wi-Fi Direct client

The role must not be confused with the underlying link technology.

4. Interface State and Readiness

4.1 Interface state

Interface state describes the operational condition reported by the operating system.

It does not guarantee:

- An assigned IP address.
- A valid route.
- Internet connectivity.
- Reachability to another device.
- Successful ClipX communication.

4.2 Link readiness

Readiness describes whether ClipX can use the link for its networking operations.

A link may be operational but not ready because it lacks the configuration required for the intended operation.

Readiness must not be determined solely by whether DHCP succeeded. Static and automatically assigned addresses may also provide usable configurations.

Peer discovery must not be a prerequisite for declaring a local link ready.

4.3 Unknown information

Platform implementations should report "Unknown" when information cannot be reliably determined.

They must not invent state or readiness information to fill missing platform capabilities.

5. Address Information

A link may have zero or more assigned IP addresses.

Both IPv4 and IPv6 addresses should be supported.

Where available, address information should include the subnet prefix length.

Platform providers should report the addresses actually assigned to the interface, including applicable link-local addresses.

An empty address collection is valid and does not mean the interface does not exist.

Address changes should update the existing link rather than automatically create a new link.

6. Discovery and Communication Requirements

6.1 Multiple-link discovery

ClipX should be able to perform discovery over multiple usable links simultaneously.

Discovery must not assume that the default network interface is the only interface capable of reaching another ClipX device.

6.2 Multiple peer paths

The same peer may be discovered through multiple local links.

For example, a peer may be reachable through both infrastructure Wi-Fi and Wi-Fi Direct.

These paths must not overwrite one another merely because they belong to the same peer identity.

Each path should retain its associated local link and remote socket address.

6.3 Link-aware communication

When necessary, ClipX must be able to associate network operations with the intended local link.

Listening on a wildcard address does not, by itself, guarantee that an outbound connection uses a particular interface.

Platform-specific binding and routing behavior must be considered when implementing link-aware communication.

6.4 No assumption of Internet access

Local ClipX communication must not require Internet connectivity.

A network may be usable for local device communication even when it has no Internet access.

7. Platform Provider Requirements

Every platform provider should:

1. Enumerate the relevant local network interfaces.
2. Report their available names, identifiers, kinds, roles, and states.
3. Report assigned IP addresses and prefix lengths where available.
4. Preserve interfaces that currently have no addresses or are disconnected.
5. Provide accurate information without assuming all operating systems expose the same capabilities.
6. Report platform errors through the common platform error type.
7. Support monitoring of network changes where the platform provides suitable mechanisms.
8. Expose platform-specific operations through the common provider boundary when required by Netlink.

Platform implementations should use native APIs where appropriate rather than relying on one generic interface-enumeration mechanism for every networking capability.

8. Manager Responsibilities

NetworkLinkManager is responsible for:

- Obtaining the initial interface snapshot.
- Maintaining the current collection of tracked links.
- Detecting additions, removals, and changes.
- Updating link state, readiness, and address information.
- Coordinating platform-specific networking operations.
- Publishing common link events when changes need to be communicated.
- Providing consumers with the current link snapshot.

The manager must not own remote peer identities or peer discovery state.

9. Event Policy

Platform-specific changes should be translated into common ClipX link events by the manager.

Events describe changes to local links, such as:

- A link being added or removed.
- An interface changing operational state.
- A link becoming ready or no longer ready.

The manager is responsible for updating its current snapshot before publishing the corresponding event.

Consumers should not assume that events are a permanent or complete history of network state. They should be able to retrieve the latest snapshot when necessary.

10. Implementation Rules

- Do not assume there is only one active network interface.
- Do not use an interface's IP address as its identity.
- Do not discard interfaces simply because they have no assigned addresses.
- Do not equate interface existence with operational state.
- Do not equate operational state with ClipX readiness.
- Do not equate link readiness with peer reachability.
- Do not assume DHCP is the only way an interface obtains an address.
- Do not assume Internet access is required for local communication.
- Do not assume the operating system's default route is suitable for every peer.
- Do not assume every platform supports the same networking capabilities.
- Do not let platform-specific implementation details leak into the common network model.
- Do not allow one peer's newly discovered path to silently replace its other valid paths.

11. Design Objective

Netlink should provide ClipX with an accurate, continuously maintainable view of the local networking resources available to the application.

It should enable discovery and transport to make use of multiple network links without coupling those subsystems to individual operating-system networking APIs.

The central objective is not to select one network for the entire application, but to make the available local networking paths visible and usable where appropriate.