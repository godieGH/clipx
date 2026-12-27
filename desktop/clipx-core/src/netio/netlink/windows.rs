//! Windows implementation of [`NetworkLinkProvider`].
//!
//! [`WindowsLinkProvider`] reports the adapters Windows knows about, tells
//! the manager when they change, and can create or join networks. It is
//! selected by [`default_provider`](super::default_provider) on Windows and
//! declared in `netlink.rs` as `#[cfg(windows)] pub mod windows;`.
//!
//! # Public API
//!
//! - [`WindowsLinkProvider`]: the provider. Everything the manager needs
//!   goes through the [`NetworkLinkProvider`] trait. A few extra
//!   operations (turning Wi-Fi off, disabling an adapter, declining a
//!   Wi-Fi Direct request) are inherent methods, because the trait has no
//!   equivalent.
//! - [`WindowsOptions`]: tunables passed to
//!   [`WindowsLinkProvider::with_options`].
//!
//! # What is reported
//!
//! Every adapter Windows lists is reported, including adapters that are
//! down or have no address, except loopback. For each link:
//!
//! - **id**: the adapter GUID, which survives renames.
//! - **kind and role**: derived from the adapter type and description. The
//!   one inference made is documented in the rules for the Wi-Fi Direct
//!   virtual adapter, which Windows reuses for hotspots, legacy groups and
//!   P2P groups. Anything that cannot be determined is `Unknown` or
//!   `Other`.
//! - **metrics**: link speed from the adapter, plus metered status and
//!   signal strength from the WinRT connection profile. Signal is
//!   Windows' 0-5 bars scaled to 0-100, so it is coarse.
//!
//! The provider never reports readiness. The manager derives it.
//!
//! # Change notifications
//!
//! [`watch`](NetworkLinkProvider::watch) is driven by OS callbacks, not by
//! polling, so changes are reported immediately. The sources are IP Helper
//! (interfaces, addresses, routes), the WLAN service (Wi-Fi connect and
//! disconnect), and WinRT (Internet reachability and cost). The value is
//! only a "something changed" signal; call
//! [`get_links`](NetworkLinkProvider::get_links) for the state.
//!
//! # Activations
//!
//! Nothing is activated automatically. Every activation is an explicit
//! [`ActivationRequest`] from the caller, and every one that changed the
//! system can be undone with the handle it returned. See
//! [`WindowsLinkProvider::activate`](NetworkLinkProvider::activate) for the
//! behavior of each request.
//!
//! Windows runs one Wi-Fi Direct advertisement at a time here, so a legacy
//! Wi-Fi Direct group and Wi-Fi Direct discovery cannot run together.
//!
//! # Errors
//!
//! Errors are [`PlatformNetworkError`]s whose message says what went wrong
//! and, where possible, what the user can do about it (for example "turn
//! Wi-Fi on and try again"). Messages are suitable for showing to users.
//!
//! # Threading
//!
//! WinRT calls block (`.join()`), so every one runs on a `spawn_blocking`
//! thread initialised as MTA. OS callbacks only call
//! `watch::Sender::send_replace`, which is safe from any thread.
//! Creating the provider does not need a Tokio runtime. Activations,
//! discovery scans and `get_links` do.
//!
//! # Native APIs used
//!
//! | Need                         | API                                                        |
//! |------------------------------|------------------------------------------------------------|
//! | Link snapshot                | IP Helper `GetAdaptersAddresses` (includes down adapters)  |
//! | Interface / address / route  | IP Helper `NotifyIpInterfaceChange`,                       |
//! | change events                | `NotifyUnicastIpAddressChange`, `NotifyRouteChange2`       |
//! | Wi-Fi connect / disconnect   | WLAN API `WlanRegisterNotification` (ACM source)           |
//! | Internet up / down, metered  | WinRT `NetworkInformation` (+ `ConnectionCost`)            |
//! | Wi-Fi on / off               | WinRT `Windows.Devices.Radios`                             |
//! | Join a Wi-Fi network         | WinRT `Windows.Devices.WiFi.WiFiAdapter`                   |
//! | Mobile hotspot               | WinRT `NetworkOperatorTetheringManager`                    |
//! | Legacy Wi-Fi Direct group    | WinRT `WiFiDirectAdvertisementPublisher` (legacy settings) |
//! | Real Wi-Fi Direct (P2P)      | WinRT `WiFiDirectDevice`, `WiFiDirectConnectionListener`   |
//! | Bind a socket to a link      | `IP_UNICAST_IF` / `IPV6_UNICAST_IF` + bind to link address |
//! | Disable / enable one adapter | `netsh interface set interface` (needs administrator)      |
//!
//! # Cargo checklist (`[target.'cfg(windows)'.dependencies]`)
//!
//! `windows` (0.62) features to add to the existing list:
//! `Devices_Enumeration`, `Devices_Radios`, `Networking_Connectivity`,
//! `Networking_NetworkOperators`, `Foundation`.
//!
//! `windows-sys` (0.61) features to add to the existing list:
//! `Win32_NetworkManagement_IpHelper`, `Win32_NetworkManagement_Ndis`,
//! `Win32_NetworkManagement_WiFi`, `Win32_Networking_WinSock`.
//!
//! If the compiler reports a missing item, it is almost always a missing
//! feature flag of the module the item lives in.

use std::{
    collections::HashMap,
    ffi::{CStr, c_char, c_void},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    os::windows::{io::AsRawSocket, process::CommandExt},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use ::windows::{
    Devices::{
        Enumeration::{
            DeviceInformation, DeviceInformationCustomPairing, DevicePairingKinds,
            DevicePairingProtectionLevel, DevicePairingRequestedEventArgs,
            DevicePairingResultStatus,
        },
        Radios::{Radio, RadioAccessStatus, RadioKind, RadioState},
        WiFi::{WiFiAccessStatus, WiFiAdapter, WiFiConnectionStatus, WiFiReconnectionKind},
        WiFiDirect::{
            WiFiDirectAdvertisementListenStateDiscoverability, WiFiDirectAdvertisementPublisher,
            WiFiDirectAdvertisementPublisherStatus,
            WiFiDirectAdvertisementPublisherStatusChangedEventArgs, WiFiDirectConfigurationMethod,
            WiFiDirectConnectionListener, WiFiDirectConnectionParameters,
            WiFiDirectConnectionRequest, WiFiDirectConnectionRequestedEventArgs,
            WiFiDirectConnectionStatus, WiFiDirectDevice, WiFiDirectDeviceSelectorType,
            WiFiDirectInformationElement, WiFiDirectPairingProcedure,
        },
    },
    Foundation::{IClosable, TypedEventHandler},
    Networking::{
        Connectivity::{
            NetworkConnectivityLevel, NetworkCostType, NetworkInformation,
            NetworkStatusChangedEventHandler,
        },
        NetworkOperators::{
            NetworkOperatorTetheringManager, TetheringCapability, TetheringOperationStatus,
            TetheringOperationalState, TetheringWiFiBand,
        },
    },
    Security::Credentials::PasswordCredential,
    Storage::Streams::{DataReader, DataWriter, IBuffer},
    Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
    core::{HSTRING, IInspectable, Interface},
};
use ::windows_collections::IIterable;
use ::windows_sys::Win32::{
    Foundation::HANDLE,
    NetworkManagement::{
        IpHelper::{
            CancelMibChangeNotify2, GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH,
            IP_ADAPTER_UNICAST_ADDRESS_LH, MIB_IPFORWARD_ROW2, MIB_IPINTERFACE_ROW,
            MIB_NOTIFICATION_TYPE, MIB_UNICASTIPADDRESS_ROW, NotifyIpInterfaceChange,
            NotifyRouteChange2, NotifyUnicastIpAddressChange,
        },
        WiFi::{L2_NOTIFICATION_DATA, WlanCloseHandle, WlanOpenHandle, WlanRegisterNotification},
    },
    Networking::WinSock::{SOCKADDR, WSAGetLastError, setsockopt},
};
use rand::{RngCore, rngs::OsRng};
use socket2::Socket;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use super::{
    LinkAddress, LinkId, LinkKind, LinkMetrics, LinkState, NetworkRole,
    platform::{
        ActivationOutcome, ActivationRequest, HotspotBand, JoinCredentials, NetworkChange,
        NetworkLinkProvider, P2pIncomingRequest, P2pPeer, P2pPeerId, P2pRequestId, P2pSnapshot,
        PlatformLink, PlatformNetworkError, ProviderCapabilities, WifiBand, WifiRadioState,
    },
};

type Error = PlatformNetworkError;
type Notifier = Arc<watch::Sender<NetworkChange>>;

// ───────────────────────────── constants ─────────────────────────────

// IANA ifType values, as reported in `IP_ADAPTER_ADDRESSES::IfType`.
const IF_TYPE_ETHERNET: u32 = 6;
const IF_TYPE_PPP: u32 = 23;
const IF_TYPE_LOOPBACK: u32 = 24;
const IF_TYPE_WIFI: u32 = 71;
const IF_TYPE_TUNNEL: u32 = 131;
const IF_TYPE_WWAN: u32 = 243;
const IF_TYPE_WWAN2: u32 = 244;

const OPER_UP: i32 = 1;
const OPER_UNKNOWN: i32 = 4;
/// `NL_DAD_STATE::IpDadStatePreferred`: the address is usable.
const DAD_PREFERRED: i32 = 4;

// `MIB_NOTIFICATION_TYPE`
const MIB_PARAMETER_NOTIFICATION: i32 = 0;
const MIB_ADD_INSTANCE: i32 = 1;
const MIB_DELETE_INSTANCE: i32 = 2;

// WLAN API
const WLAN_SOURCE_NONE: u32 = 0;
const WLAN_SOURCE_ACM: u32 = 8;
const WLAN_ACM_CONNECTION_COMPLETE: u32 = 10;
const WLAN_ACM_INTERFACE_ARRIVAL: u32 = 13;
const WLAN_ACM_INTERFACE_REMOVAL: u32 = 14;
const WLAN_ACM_DISCONNECTED: u32 = 21;

// Socket options for forcing the outgoing interface.
const IPPROTO_IP: i32 = 0;
const IPPROTO_IPV6: i32 = 41;
const IP_UNICAST_IF: i32 = 31;
const IPV6_UNICAST_IF: i32 = 31;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// ───────────────────────────── options ─────────────────────────────

/// Tunables for [`WindowsLinkProvider`].
///
/// Use [`Default`] unless there is a reason to change a value.
#[derive(Debug, Clone)]
pub struct WindowsOptions {
    /// SSID prefix of the legacy Wi-Fi Direct groups this provider creates.
    /// A random 8-character hex suffix is appended, so keep the prefix to at
    /// most 24 bytes to stay within the 32-byte SSID limit.
    ///
    /// Default: `"DIRECT-cw-"`.
    pub wifi_direct_ssid_prefix: String,

    /// How long to wait between Wi-Fi Direct discovery scans while
    /// discovery is running. Each scan itself takes several seconds.
    ///
    /// Default: 10 seconds.
    pub p2p_scan_interval: Duration,

    /// Windows shares an existing connection through its hotspot. When
    /// `true`, only a Wi-Fi upstream is accepted. When `false`, any
    /// connected network is, including Ethernet.
    ///
    /// Default: `false`.
    pub hotspot_requires_wlan_upstream: bool,
}

impl Default for WindowsOptions {
    fn default() -> Self {
        Self {
            wifi_direct_ssid_prefix: "DIRECT-cw-".to_string(),
            p2p_scan_interval: Duration::from_secs(10),
            hotspot_requires_wlan_upstream: false,
        }
    }
}

// ───────────────────────────── small utilities ─────────────────────────────

/// Wrapper that lets WinRT objects live in `Send + Sync` containers.
///
/// Sound here because every thread that touches these objects is
/// initialised as MTA (see [`com_init`]), and MTA interface pointers may be
/// called from any MTA thread without marshaling. Always go through
/// [`Agile::get`] inside closures so the whole wrapper is captured (edition
/// 2021+ closures would otherwise capture only the non-`Send` field).
struct Agile<T>(T);

// SAFETY: see the type documentation.
unsafe impl<T> Send for Agile<T> {}
// SAFETY: see the type documentation.
unsafe impl<T> Sync for Agile<T> {}

impl<T> Agile<T> {
    fn get(&self) -> &T {
        &self.0
    }
}

impl<T: Clone> Clone for Agile<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Adds context and the HRESULT to a WinRT error.
trait Ctx<T> {
    fn ctx(self, what: &str) -> Result<T, Error>;
}

impl<T> Ctx<T> for ::windows::core::Result<T> {
    fn ctx(self, what: &str) -> Result<T, Error> {
        self.map_err(|e| {
            Error::new(format!(
                "{what}: {} ({:#010X})",
                e.message().trim(),
                e.code().0 as u32
            ))
        })
    }
}

/// Initialises COM as MTA on the current thread, once.
fn com_init() {
    thread_local! {
        static INIT: () = {
            // Failure (for example RPC_E_CHANGED_MODE on a thread that is
            // already an STA) is fine: COM is usable either way.
            // SAFETY: plain COM initialisation of the calling thread.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        };
    }
    INIT.with(|_| {});
}

/// Runs blocking Windows work off the async runtime.
async fn blocking<T, F>(work: F) -> Result<T, Error>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, Error> + Send + 'static,
{
    tokio::task::spawn_blocking(move || {
        com_init();
        work()
    })
    .await
    .map_err(|e| Error::new(format!("background network task failed: {e}")))?
}

/// Keeps a panic inside an OS callback from unwinding into Windows.
fn guarded(f: impl FnOnce()) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
}

fn notify(notifier: &Notifier, change: NetworkChange) {
    let _ = notifier.send_replace(change);
}

fn random_ssid(prefix: &str) -> String {
    let mut bytes = [0u8; 4];
    OsRng.fill_bytes(&mut bytes);
    format!("{prefix}{}", hex::encode(bytes))
}

/// 20 characters from a 32-letter alphabet without look-alikes (~100 bits).
fn random_passphrase() -> String {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut bytes = [0u8; 20];
    OsRng.fill_bytes(&mut bytes);
    bytes
        .iter()
        .map(|b| ALPHABET[(*b & 31) as usize] as char)
        .collect()
}

/// Parses `{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}` into the same `u128` that
/// `windows::core::GUID::to_u128` yields, so adapters can be matched to
/// WinRT connection profiles.
fn parse_guid(text: &str) -> Option<u128> {
    let hex: String = text.chars().filter(char::is_ascii_hexdigit).collect();
    if hex.len() != 32 {
        return None;
    }
    u128::from_str_radix(&hex, 16).ok()
}

// ───────────────────────────── adapter enumeration ─────────────────────────────

/// One adapter as Windows reports it, before translation to a link.
#[derive(Debug, Clone)]
struct RawAdapter {
    id: String,
    name: String,
    description: String,
    if_type: u32,
    oper_status: i32,
    addresses: Vec<LinkAddress>,
    link_speed_bps: Option<u64>,
    has_gateway: bool,
    /// The adapter gets its IPv4 address from a DHCP server.
    dhcp_client: bool,
    if_index: u32,
    ipv6_if_index: u32,
}

impl RawAdapter {
    fn description_lower(&self) -> String {
        self.description.to_lowercase()
    }

    fn is_wifi_direct_virtual(&self) -> bool {
        self.description_lower()
            .contains("wi-fi direct virtual adapter")
    }

    fn is_physical_wifi(&self) -> bool {
        self.if_type == IF_TYPE_WIFI && !self.is_wifi_direct_virtual()
    }

    fn is_live(&self) -> bool {
        self.oper_status == OPER_UP && !self.addresses.is_empty()
    }
}

/// Reads a NUL-terminated UTF-16 string.
///
/// # Safety
/// `ptr` must be null or point to a NUL-terminated UTF-16 string.
unsafe fn wide_to_string(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    // SAFETY: caller guarantees termination.
    while unsafe { *ptr.add(len) } != 0 {
        len += 1;
    }
    // SAFETY: `len` elements were just read successfully.
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(ptr, len) })
}

/// Decodes an IPv4 or IPv6 `SOCKADDR` without depending on struct layouts.
///
/// # Safety
/// `sa` must be null or point to `len` readable bytes.
unsafe fn sockaddr_ip(sa: *const SOCKADDR, len: i32) -> Option<IpAddr> {
    if sa.is_null() || len < 2 {
        return None;
    }
    // SAFETY: caller guarantees `len` readable bytes.
    let bytes = unsafe { std::slice::from_raw_parts(sa.cast::<u8>(), len as usize) };
    parse_sockaddr_bytes(bytes)
}

fn parse_sockaddr_bytes(bytes: &[u8]) -> Option<IpAddr> {
    if bytes.len() < 2 {
        return None;
    }
    match u16::from_ne_bytes([bytes[0], bytes[1]]) {
        // AF_INET: family(2) port(2) addr(4)
        2 if bytes.len() >= 8 => Some(IpAddr::V4(Ipv4Addr::new(
            bytes[4], bytes[5], bytes[6], bytes[7],
        ))),
        // AF_INET6: family(2) port(2) flowinfo(4) addr(16) scope(4)
        23 if bytes.len() >= 24 => {
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&bytes[8..24]);
            Some(IpAddr::V6(Ipv6Addr::from(octets)))
        }
        _ => None,
    }
}

/// Reads every adapter, including the ones that are down or unaddressed.
fn read_adapters() -> Result<Vec<RawAdapter>, Error> {
    // SKIP_ANYCAST | SKIP_MULTICAST | SKIP_DNS_SERVER | INCLUDE_GATEWAYS
    const FLAGS: u32 = 0x2 | 0x4 | 0x8 | 0x80;
    const ERROR_BUFFER_OVERFLOW: u32 = 111;
    const ERROR_NO_DATA: u32 = 232;

    let mut size: u32 = 32 * 1024;
    // The list can grow between the sizing call and the filling call.
    for _ in 0..5 {
        // u64 elements give the 8-byte alignment the structure needs.
        let mut buffer: Vec<u64> = vec![0; (size as usize).div_ceil(8)];
        let head = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: `head` points to `size` writable, 8-byte aligned bytes.
        let code =
            unsafe { GetAdaptersAddresses(0, FLAGS, std::ptr::null(), head, &mut size) } as u32;
        match code {
            0 => {
                // SAFETY: the call succeeded, so the list is valid while
                // `buffer` is alive, and everything is copied out.
                return Ok(unsafe { collect_adapters(head) });
            }
            ERROR_NO_DATA => return Ok(Vec::new()),
            ERROR_BUFFER_OVERFLOW => continue,
            other => {
                return Err(Error::new(format!(
                    "could not list network adapters (Win32 error {other})"
                )));
            }
        }
    }
    Err(Error::new(
        "the list of network adapters kept changing while it was read; try again",
    ))
}

/// # Safety
/// `head` must be the head of a valid `IP_ADAPTER_ADDRESSES_LH` list.
unsafe fn collect_adapters(head: *const IP_ADAPTER_ADDRESSES_LH) -> Vec<RawAdapter> {
    let mut out = Vec::new();
    let mut current = head;
    while !current.is_null() {
        // SAFETY: list nodes are valid per the function contract.
        let a = unsafe { &*current };
        current = a.Next;

        if a.IfType == IF_TYPE_LOOPBACK {
            continue;
        }
        // SAFETY: AdapterName is a NUL-terminated ANSI GUID string.
        let id = if a.AdapterName.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(a.AdapterName.cast::<c_char>()) }
                .to_string_lossy()
                .into_owned()
        };
        if id.is_empty() {
            continue;
        }

        let mut addresses = Vec::new();
        let mut unicast = a.FirstUnicastAddress as *const IP_ADAPTER_UNICAST_ADDRESS_LH;
        while !unicast.is_null() {
            // SAFETY: unicast nodes are valid per the function contract.
            let u = unsafe { &*unicast };
            unicast = u.Next;
            // Tentative or duplicate addresses are not usable yet.
            if u.DadState != DAD_PREFERRED {
                continue;
            }
            // SAFETY: the sockaddr is valid for `iSockaddrLength` bytes.
            if let Some(address) =
                unsafe { sockaddr_ip(u.Address.lpSockaddr, u.Address.iSockaddrLength) }
            {
                addresses.push(LinkAddress {
                    address,
                    prefix_len: u.OnLinkPrefixLength,
                });
            }
        }

        let speed = a.TransmitLinkSpeed;
        out.push(RawAdapter {
            id,
            // SAFETY: both are NUL-terminated UTF-16 strings or null.
            name: unsafe { wide_to_string(a.FriendlyName) },
            description: unsafe { wide_to_string(a.Description) },
            if_type: a.IfType,
            oper_status: a.OperStatus,
            addresses,
            // 0 and u64::MAX both mean "unknown".
            link_speed_bps: (speed != 0 && speed != u64::MAX).then_some(speed),
            has_gateway: !a.FirstGatewayAddress.is_null(),
            dhcp_client: !a.Dhcpv4Server.lpSockaddr.is_null(),
            // SAFETY: both union views are plain integers.
            if_index: unsafe { a.Anonymous1.Anonymous.IfIndex },
            ipv6_if_index: a.Ipv6IfIndex,
        });
    }
    out
}

// ───────────────────────────── classification ─────────────────────────────

/// What this provider is currently hosting or holding open. Used to label
/// the Wi-Fi Direct virtual adapter, which Windows reuses for hotspots,
/// legacy groups and P2P groups alike.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Activity {
    hotspot: bool,
    legacy_group: bool,
    p2p_links: usize,
}

/// Technology of an adapter, from its ifType and description.
fn classify_kind(if_type: u32, description_lower: &str) -> LinkKind {
    const TUNNEL_WORDS: &[&str] = &[
        "wireguard",
        "wintun",
        "tap-windows",
        "openvpn",
        "vpn",
        "tailscale",
        "zerotier",
    ];
    const VIRTUAL_WORDS: &[&str] = &[
        "hyper-v",
        "vethernet",
        "vmware",
        "virtualbox",
        "vbox",
        "npcap",
        "bluetooth",
        "wsl",
        "docker",
        "virtual ethernet",
    ];

    if description_lower.contains("wi-fi direct virtual adapter") {
        return LinkKind::WifiDirect;
    }
    if TUNNEL_WORDS.iter().any(|w| description_lower.contains(w)) {
        return LinkKind::Tunnel;
    }
    // Hyper-V, VMware and friends present themselves as Ethernet. Reporting
    // them as Ethernet would make Clipx treat the host's virtual switch as
    // a real LAN.
    if VIRTUAL_WORDS.iter().any(|w| description_lower.contains(w)) {
        return LinkKind::Other;
    }
    match if_type {
        IF_TYPE_ETHERNET => LinkKind::Ethernet,
        IF_TYPE_WIFI => LinkKind::Wifi,
        IF_TYPE_TUNNEL | IF_TYPE_PPP => LinkKind::Tunnel,
        IF_TYPE_WWAN | IF_TYPE_WWAN2 => LinkKind::Cellular,
        _ => LinkKind::Other,
    }
}

/// Decides kind and role of an adapter.
///
/// Windows reports hotspots, legacy Wi-Fi Direct groups and P2P groups all
/// through "Microsoft Wi-Fi Direct Virtual Adapter", so the adapter alone
/// does not say which one it is. The rules, in order:
///
/// 1. An adapter that is not up with an address has role `Unknown`.
/// 2. A virtual adapter whose IPv4 address comes from DHCP is a client of
///    someone else's group: `WifiDirectClient`.
/// 3. A virtual adapter with a static address is hosting. If this provider
///    runs exactly one of {hotspot, legacy group}, that is what it is
///    (a hotspot is a Wi-Fi link whose role is `Hotspot`). If it runs only
///    P2P links, it is the group owner, because only the owner serves DHCP
///    (an inference from the protocol, not something Windows reports).
///    Anything else stays `Unknown` rather than guessed.
/// 4. Any other live adapter with a default gateway is `Infrastructure`.
fn assign_kind_role(raw: &RawAdapter, activity: Activity) -> (LinkKind, NetworkRole) {
    let kind = classify_kind(raw.if_type, &raw.description_lower());

    if raw.is_wifi_direct_virtual() {
        if !raw.is_live() {
            return (kind, NetworkRole::Unknown);
        }
        if raw.dhcp_client {
            return (LinkKind::WifiDirect, NetworkRole::WifiDirectClient);
        }
        return match (
            activity.hotspot,
            activity.legacy_group,
            activity.p2p_links > 0,
        ) {
            (true, false, _) => (LinkKind::Wifi, NetworkRole::Hotspot),
            (false, true, _) => (LinkKind::WifiDirect, NetworkRole::WifiDirectGroupOwner),
            (false, false, true) => (LinkKind::WifiDirect, NetworkRole::WifiDirectGroupOwner),
            _ => (LinkKind::WifiDirect, NetworkRole::Unknown),
        };
    }

    if raw.is_live() && raw.has_gateway {
        (kind, NetworkRole::Infrastructure)
    } else {
        (kind, NetworkRole::Unknown)
    }
}

/// Metered status and signal strength from a WinRT connection profile.
#[derive(Debug, Clone, Copy, Default)]
struct ProfileInfo {
    metered: Option<bool>,
    signal_percent: Option<u8>,
}

/// Best-effort per-adapter extras, keyed by adapter GUID. Never fails: a
/// missing entry simply means the value is unknown.
fn read_profile_info() -> HashMap<u128, ProfileInfo> {
    let mut map = HashMap::new();
    let Ok(profiles) = NetworkInformation::GetConnectionProfiles() else {
        return map;
    };
    for profile in profiles {
        let connected = profile
            .GetNetworkConnectivityLevel()
            .is_ok_and(|l| l != NetworkConnectivityLevel::None);
        if !connected {
            continue;
        }
        let Some(guid) = profile
            .NetworkAdapter()
            .and_then(|a| a.NetworkAdapterId())
            .ok()
            .map(|g| g.to_u128())
        else {
            continue;
        };
        let metered = profile
            .GetConnectionCost()
            .and_then(|c| c.NetworkCostType())
            .ok()
            .and_then(|t| {
                if t == NetworkCostType::Unknown {
                    None
                } else {
                    Some(t != NetworkCostType::Unrestricted)
                }
            });
        // Windows exposes 0-5 "bars"; scale to the 0-100 the model uses.
        let signal_percent = if profile.IsWlanConnectionProfile().unwrap_or(false) {
            profile
                .GetSignalBars()
                .ok()
                .and_then(|r| r.Value().ok())
                .map(|bars| (u16::from(bars) * 20).min(100) as u8)
        } else {
            None
        };
        map.insert(
            guid,
            ProfileInfo {
                metered,
                signal_percent,
            },
        );
    }
    map
}

fn to_link(
    raw: RawAdapter,
    activity: Activity,
    extras: &HashMap<u128, ProfileInfo>,
) -> PlatformLink {
    let (kind, role) = assign_kind_role(&raw, activity);
    let extra = parse_guid(&raw.id)
        .and_then(|g| extras.get(&g).copied())
        .unwrap_or_default();
    let state = match raw.oper_status {
        OPER_UP => LinkState::Up,
        OPER_UNKNOWN => LinkState::Unknown,
        _ => LinkState::Down,
    };
    PlatformLink {
        id: LinkId(raw.id),
        name: if raw.name.is_empty() {
            raw.description
        } else {
            raw.name
        },
        kind,
        role,
        state,
        addresses: raw.addresses,
        metrics: LinkMetrics {
            link_speed_bps: raw.link_speed_bps,
            signal_percent: extra.signal_percent,
            metered: extra.metered,
        },
    }
}

// ───────────────────────────── change notifications ─────────────────────────────

/// Owns every OS change registration. Dropping it cancels them all.
///
/// Callbacks receive a raw pointer to the `watch::Sender`. The `Arc` stored
/// here keeps it alive, and `Drop` cancels the registrations first (the OS
/// waits for in-flight callbacks), so the pointer never dangles. Never drop
/// this from inside a callback.
struct Subscriptions {
    notifier: Notifier,
    ip_handles: Vec<usize>,
    wlan_handle: Option<usize>,
    network_status_token: Option<i64>,
}

fn sender_from<'a>(ctx: *const c_void) -> &'a watch::Sender<NetworkChange> {
    // SAFETY: `ctx` is `Arc::as_ptr` of the notifier kept alive by
    // `Subscriptions` for as long as the callbacks are registered.
    unsafe { &*(ctx.cast::<watch::Sender<NetworkChange>>()) }
}

unsafe extern "system" fn on_interface_change(
    ctx: *const c_void,
    _row: *const MIB_IPINTERFACE_ROW,
    kind: MIB_NOTIFICATION_TYPE,
) {
    guarded(|| {
        let change = match kind {
            MIB_ADD_INSTANCE => NetworkChange::Appear,
            MIB_DELETE_INSTANCE => NetworkChange::Disappear,
            MIB_PARAMETER_NOTIFICATION => NetworkChange::StateChanged,
            _ => return, // initial notification
        };
        let _ = sender_from(ctx).send_replace(change);
    });
}

unsafe extern "system" fn on_address_change(
    ctx: *const c_void,
    _row: *const MIB_UNICASTIPADDRESS_ROW,
    kind: MIB_NOTIFICATION_TYPE,
) {
    guarded(|| {
        if matches!(
            kind,
            MIB_ADD_INSTANCE | MIB_DELETE_INSTANCE | MIB_PARAMETER_NOTIFICATION
        ) {
            let _ = sender_from(ctx).send_replace(NetworkChange::AddressChanged);
        }
    });
}

unsafe extern "system" fn on_route_change(
    ctx: *const c_void,
    _row: *const MIB_IPFORWARD_ROW2,
    kind: MIB_NOTIFICATION_TYPE,
) {
    guarded(|| {
        if matches!(
            kind,
            MIB_ADD_INSTANCE | MIB_DELETE_INSTANCE | MIB_PARAMETER_NOTIFICATION
        ) {
            // A default-route change decides the Infrastructure role but is
            // not one of the specific variants.
            let _ = sender_from(ctx).send_replace(NetworkChange::Other);
        }
    });
}

unsafe extern "system" fn on_wlan_event(data: *mut L2_NOTIFICATION_DATA, ctx: *mut c_void) {
    guarded(|| {
        if data.is_null() || ctx.is_null() {
            return;
        }
        // SAFETY: the WLAN service passes a valid notification.
        let d = unsafe { &*data };
        if d.NotificationSource != WLAN_SOURCE_ACM {
            return;
        }
        let change = match d.NotificationCode {
            WLAN_ACM_CONNECTION_COMPLETE => NetworkChange::WifiConnected,
            WLAN_ACM_DISCONNECTED => NetworkChange::WifiDisconnected,
            WLAN_ACM_INTERFACE_ARRIVAL => NetworkChange::Appear,
            WLAN_ACM_INTERFACE_REMOVAL => NetworkChange::Disappear,
            _ => return,
        };
        let _ = sender_from(ctx.cast_const()).send_replace(change);
    });
}

fn has_internet() -> bool {
    NetworkInformation::GetInternetConnectionProfile()
        .and_then(|p| p.GetNetworkConnectivityLevel())
        .is_ok_and(|level| level == NetworkConnectivityLevel::InternetAccess)
}

impl Subscriptions {
    fn register(notifier: &Notifier) -> Self {
        com_init();
        let ctx = Arc::as_ptr(notifier).cast::<c_void>();
        let mut subs = Self {
            notifier: notifier.clone(),
            ip_handles: Vec::new(),
            wlan_handle: None,
            network_status_token: None,
        };

        // Interfaces appearing, disappearing, going up or down.
        let mut handle: HANDLE = std::ptr::null_mut();
        // SAFETY: valid callback and context; the handle is cancelled in Drop.
        let status = unsafe {
            NotifyIpInterfaceChange(0, Some(on_interface_change), ctx, false, &mut handle)
        } as i64;
        subs.keep_ip(status, handle, "interface changes");

        // Addresses added, removed or changed (DHCP, link-local, static).
        let mut handle: HANDLE = std::ptr::null_mut();
        // SAFETY: as above.
        let status = unsafe {
            NotifyUnicastIpAddressChange(0, Some(on_address_change), ctx, false, &mut handle)
        } as i64;
        subs.keep_ip(status, handle, "address changes");

        // Routes: the default gateway appearing or vanishing.
        let mut handle: HANDLE = std::ptr::null_mut();
        // SAFETY: as above.
        let status =
            unsafe { NotifyRouteChange2(0, Some(on_route_change), ctx, false, &mut handle) } as i64;
        subs.keep_ip(status, handle, "route changes");

        subs.register_wlan(ctx);
        subs.register_network_status();
        subs
    }

    fn keep_ip(&mut self, status: i64, handle: HANDLE, what: &str) {
        if status == 0 {
            self.ip_handles.push(handle as usize);
        } else {
            tracing::warn!(status, "could not subscribe to Windows {what}");
        }
    }

    /// Wi-Fi connect / disconnect. Absent on machines without the WLAN
    /// service (some Server SKUs), which is fine.
    fn register_wlan(&mut self, ctx: *const c_void) {
        let mut negotiated = 0u32;
        let mut handle: HANDLE = std::ptr::null_mut();
        // SAFETY: valid out-pointers.
        let opened = unsafe { WlanOpenHandle(2, std::ptr::null(), &mut negotiated, &mut handle) };
        if opened != 0 {
            tracing::debug!(code = opened, "WLAN service unavailable; no Wi-Fi events");
            return;
        }
        // SAFETY: valid handle, callback and context.
        let registered = unsafe {
            WlanRegisterNotification(
                handle,
                WLAN_SOURCE_ACM,
                1, // ignore duplicate notifications
                Some(on_wlan_event),
                ctx,
                std::ptr::null(),
                std::ptr::null_mut(),
            )
        };
        if registered != 0 {
            tracing::debug!(code = registered, "could not subscribe to Wi-Fi events");
            // SAFETY: handle was opened above.
            unsafe { WlanCloseHandle(handle, std::ptr::null()) };
            return;
        }
        self.wlan_handle = Some(handle as usize);
    }

    /// Internet reachability and cost changes (WinRT).
    fn register_network_status(&mut self) {
        let notifier = self.notifier.clone();
        let had_internet = Arc::new(AtomicBool::new(has_internet()));
        let handler = NetworkStatusChangedEventHandler::new(move |_| {
            let now = has_internet();
            let before = had_internet.swap(now, Ordering::SeqCst);
            notify(
                &notifier,
                match (before, now) {
                    (false, true) => NetworkChange::NetworkAvailable,
                    (true, false) => NetworkChange::NetworkLost,
                    _ => NetworkChange::MetricsChanged,
                },
            );
            Ok(())
        });
        match NetworkInformation::NetworkStatusChanged(&handler) {
            Ok(token) => self.network_status_token = Some(token),
            Err(e) => tracing::debug!(error = %e, "could not subscribe to network status"),
        }
    }
}

impl Drop for Subscriptions {
    fn drop(&mut self) {
        for handle in self.ip_handles.drain(..) {
            // SAFETY: registered by `register`; waits for running callbacks.
            unsafe { CancelMibChangeNotify2(handle as HANDLE) };
        }
        if let Some(handle) = self.wlan_handle.take() {
            // SAFETY: unregister, then close; handle was opened by `register`.
            unsafe {
                WlanRegisterNotification(
                    handle as HANDLE,
                    WLAN_SOURCE_NONE,
                    0,
                    None,
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null_mut(),
                );
                WlanCloseHandle(handle as HANDLE, std::ptr::null());
            }
        }
        if let Some(token) = self.network_status_token.take() {
            let _ = NetworkInformation::RemoveNetworkStatusChanged(token);
        }
    }
}

// ───────────────────────────── activations ─────────────────────────────

/// Everything an activation holds open. The key in the map is the opaque
/// handle given to the caller.
enum Activation {
    /// Wi-Fi radios this provider turned on (to turn them off again).
    WifiRadios(Vec<Agile<Radio>>),
    Hotspot(HotspotHold),
    LegacyGroup(LegacyGroup),
    /// A Wi-Fi network this provider connected to.
    Joined(Agile<WiFiAdapter>),
    P2pDiscovery(P2pSession),
    P2pLink(P2pLink),
}

struct LegacyGroup {
    publisher: Agile<WiFiDirectAdvertisementPublisher>,
    token: i64,
}

struct P2pSession {
    publisher: Agile<WiFiDirectAdvertisementPublisher>,
    listener: Agile<WiFiDirectConnectionListener>,
    token: i64,
    cancel: CancellationToken,
}

struct P2pLink {
    device: Agile<WiFiDirectDevice>,
    token: i64,
}

/// A connection request from a nearby device, waiting for the user.
struct IncomingRequest {
    id: P2pRequestId,
    from: P2pPeer,
    request: Agile<WiFiDirectConnectionRequest>,
}

#[derive(Default)]
struct P2pState {
    /// Clipx devices this PC should connect to (see `find_peers_blocking`).
    peers: Vec<P2pPeer>,
    requests: Vec<IncomingRequest>,
    /// Sent in this PC's tag; the lower of two nonces starts the connection.
    nonce: [u8; 8],
    /// Every device the last scan found carrying the Clipx tag.
    known: HashMap<String, Agile<DeviceInformation>>,
}

struct P2pShared {
    tx: watch::Sender<()>,
    state: Mutex<P2pState>,
}

impl P2pShared {
    fn signal(&self) {
        self.tx.send_replace(());
    }

    fn set_peers(&self, mut peers: Vec<P2pPeer>) {
        peers.sort_by(|a, b| a.id.0.cmp(&b.id.0));
        let changed = {
            let mut state = lock(&self.state);
            if state.peers == peers {
                false
            } else {
                state.peers = peers;
                true
            }
        };
        if changed {
            self.signal();
        }
    }

    fn clear(&self) {
        let had_any = {
            let mut state = lock(&self.state);
            let had = !state.peers.is_empty() || !state.requests.is_empty();
            state.peers.clear();
            state.requests.clear();
            state.known.clear();
            had
        };
        if had_any {
            self.signal();
        }
    }
}

#[derive(Default)]
struct Hardware {
    /// A physical Wi-Fi adapter exists.
    wifi: AtomicBool,
    /// Windows created Wi-Fi Direct virtual adapters, which it only does
    /// when the Wi-Fi driver supports Wi-Fi Direct.
    wifi_direct: AtomicBool,
    /// Windows allows the hotspot to be set to 5 GHz for the connection it
    /// would share right now. Unlike the flags above this depends on the
    /// current connection, so `get_links` re-reads it on every change.
    hotspot_band: AtomicBool,
}

impl Hardware {
    fn update(&self, adapters: &[RawAdapter]) {
        self.wifi.store(
            adapters.iter().any(RawAdapter::is_physical_wifi),
            Ordering::Relaxed,
        );
        self.wifi_direct.store(
            adapters.iter().any(RawAdapter::is_wifi_direct_virtual),
            Ordering::Relaxed,
        );
    }
}

struct Inner {
    notifier: Notifier,
    options: WindowsOptions,
    hardware: Hardware,
    active: Mutex<HashMap<String, Activation>>,
    next_handle: AtomicU64,
    p2p: Arc<P2pShared>,
}

impl Inner {
    fn new_handle(&self, kind: &str) -> String {
        format!(
            "{kind}-{}",
            self.next_handle.fetch_add(1, Ordering::Relaxed)
        )
    }

    fn insert(&self, handle: &str, activation: Activation) {
        lock(&self.active).insert(handle.to_string(), activation);
    }

    fn activity(&self) -> Activity {
        let active = lock(&self.active);
        let mut activity = Activity::default();
        for activation in active.values() {
            match activation {
                Activation::Hotspot(_) => activity.hotspot = true,
                Activation::LegacyGroup(_) => activity.legacy_group = true,
                Activation::P2pLink(link) => {
                    let connected = link
                        .device
                        .get()
                        .ConnectionStatus()
                        .is_ok_and(|s| s == WiFiDirectConnectionStatus::Connected);
                    if connected {
                        activity.p2p_links += 1;
                    }
                }
                _ => {}
            }
        }
        activity
    }

    /// Windows runs one Wi-Fi Direct advertisement at a time here, so a
    /// legacy group and P2P discovery exclude each other.
    fn ensure_wifi_direct_free(&self) -> Result<(), Error> {
        let active = lock(&self.active);
        for activation in active.values() {
            match activation {
                Activation::LegacyGroup(_) => {
                    return Err(Error::new(
                        "a Wi-Fi Direct group is already running; stop it before starting Wi-Fi Direct discovery",
                    ));
                }
                Activation::P2pDiscovery(_) => {
                    return Err(Error::new(
                        "Wi-Fi Direct discovery is already running; stop it before creating a Wi-Fi Direct group",
                    ));
                }
                _ => {}
            }
        }
        Ok(())
    }
}

// ───────────────────────────── Wi-Fi radio ─────────────────────────────

fn describe_radio_state(state: RadioState) -> &'static str {
    if state == RadioState::Disabled {
        "disabled by the system (airplane mode, a hardware switch or policy)"
    } else if state == RadioState::Unknown {
        "in an unknown state"
    } else {
        "unavailable"
    }
}

/// Sets every Wi-Fi radio (or only the one named `only`) to `target` and
/// returns the radios whose state actually changed.
fn set_wifi_radios(only: Option<&str>, target: RadioState) -> Result<Vec<Agile<Radio>>, Error> {
    let access = Radio::RequestAccessAsync()
        .ctx("asking Windows for radio control")?
        .join()
        .ctx("asking Windows for radio control")?;
    if access != RadioAccessStatus::Allowed {
        return Err(Error::new(
            "Windows did not allow Clipx to control the Wi-Fi radio; allow it in Settings > Privacy > Radios",
        ));
    }
    let radios = Radio::GetRadiosAsync()
        .ctx("listing radios")?
        .join()
        .ctx("listing radios")?;

    let mut found = false;
    let mut changed = Vec::new();
    for radio in radios {
        if radio.Kind().ctx("reading radio kind")? != RadioKind::WiFi {
            continue;
        }
        if let Some(name) = only
            && radio.Name().ctx("reading radio name")? != name
        {
            continue;
        }
        found = true;
        let state = radio.State().ctx("reading radio state")?;
        if state == target {
            continue;
        }
        if state != RadioState::On && state != RadioState::Off {
            return Err(Error::new(format!(
                "the Wi-Fi radio is {}",
                describe_radio_state(state)
            )));
        }
        let result = radio
            .SetStateAsync(target)
            .ctx("changing the Wi-Fi radio")?
            .join()
            .ctx("changing the Wi-Fi radio")?;
        if result != RadioAccessStatus::Allowed {
            return Err(Error::new(
                "Windows refused to change the Wi-Fi radio state",
            ));
        }
        changed.push(Agile(radio));
    }
    if !found {
        return Err(Error::new(match only {
            Some(name) => format!("no Wi-Fi radio named `{name}` was found"),
            None => "this PC has no Wi-Fi radio".to_string(),
        }));
    }
    Ok(changed)
}

// ───────────────────────────── hotspot ─────────────────────────────

struct HotspotStart {
    manager: Agile<NetworkOperatorTetheringManager>,
    credentials: Option<JoinCredentials>,
    /// `false` if the hotspot was already on.
    started: bool,
    /// Asking for 5 GHz changes the band Windows saves for its hotspot. This
    /// is the band that was saved before, to put back when Clipx stops the
    /// hotspot. `None` when nothing was changed.
    restore_band: Option<TetheringWiFiBand>,
}

/// A hotspot Clipx started, and what to undo when it stops.
struct HotspotHold {
    manager: Agile<NetworkOperatorTetheringManager>,
    restore_band: Option<TetheringWiFiBand>,
}

const NO_5GHZ: &str = "this Wi-Fi adapter can't host a 5 GHz hotspot while connected to the current network. \
Turn off the 5 GHz option to use the default band";

/// Whether the hotspot can be set to 5 GHz for the connection it would share.
///
/// The band calls exist from Windows 10 version 2004. On an older build the
/// call fails and this is `false`, so no version check is needed. Any failure
/// along the way also means `false`: the option is simply not offered.
fn probe_hotspot_5ghz(require_wlan: bool) -> bool {
    let Ok(profile) = NetworkInformation::GetInternetConnectionProfile() else {
        return false;
    };
    match profile.GetNetworkConnectivityLevel() {
        Ok(level) if level != NetworkConnectivityLevel::None => {}
        _ => return false,
    }
    if require_wlan && !profile.IsWlanConnectionProfile().unwrap_or(false) {
        return false;
    }
    match NetworkOperatorTetheringManager::GetTetheringCapabilityFromConnectionProfile(&profile) {
        Ok(capability) if capability == TetheringCapability::Enabled => {}
        _ => return false,
    }
    let Ok(manager) = NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile) else {
        return false;
    };
    let Ok(config) = manager.GetCurrentAccessPointConfiguration() else {
        return false;
    };
    config
        .IsBandSupported(TetheringWiFiBand::FiveGigahertz)
        .unwrap_or(false)
}

/// Saves 5 GHz as the hotspot band. Returns the band that was saved before,
/// or `None` if it was already 5 GHz and nothing changed.
fn select_5ghz(
    manager: &NetworkOperatorTetheringManager,
) -> Result<Option<TetheringWiFiBand>, Error> {
    let config = manager
        .GetCurrentAccessPointConfiguration()
        .ctx("reading the hotspot settings")?;
    if !config
        .IsBandSupported(TetheringWiFiBand::FiveGigahertz)
        .unwrap_or(false)
    {
        return Err(Error::new(format!(
            "can't start a 5 GHz hotspot: {NO_5GHZ}"
        )));
    }
    let previous = config.Band().ctx("reading the hotspot band")?;
    if previous == TetheringWiFiBand::FiveGigahertz {
        return Ok(None);
    }
    config
        .SetBand(TetheringWiFiBand::FiveGigahertz)
        .ctx("choosing the 5 GHz band")?;
    manager
        .ConfigureAccessPointAsync(&config)
        .ctx("choosing the 5 GHz band")?
        .join()
        .ctx("choosing the 5 GHz band")?;
    Ok(Some(previous))
}

/// Puts a hotspot band saved by [`select_5ghz`] back. Best effort: the
/// hotspot is already stopped by now, so a failure is only logged.
fn restore_hotspot_band(manager: &NetworkOperatorTetheringManager, previous: TetheringWiFiBand) {
    let outcome = (|| -> ::windows::core::Result<()> {
        let config = manager.GetCurrentAccessPointConfiguration()?;
        config.SetBand(previous)?;
        manager.ConfigureAccessPointAsync(&config)?.join()
    })();
    if let Err(error) = outcome {
        tracing::debug!(%error, "could not put the saved hotspot band back");
    }
}

fn stop_hotspot(manager: &NetworkOperatorTetheringManager) -> Result<(), Error> {
    let result = manager
        .StopTetheringAsync()
        .ctx("stopping the hotspot")?
        .join()
        .ctx("stopping the hotspot")?;
    let status = result.Status().ctx("reading the hotspot result")?;
    if status == TetheringOperationStatus::Success {
        Ok(())
    } else {
        Err(Error::new(format!(
            "Windows could not stop the hotspot: {}",
            describe_tethering_status(status.0)
        )))
    }
}

const NO_UPSTREAM: &str = "can't start a hotspot: this PC has no connected network. \
Windows needs an active connection (Wi-Fi or Ethernet), even one without Internet, to start a hotspot";

/// `TetheringCapability` values other than `Enabled`.
fn describe_tethering_capability(code: i32) -> &'static str {
    match code {
        1 => "a group policy disables the hotspot on this PC",
        2 => "this PC's hardware or driver does not support a hotspot",
        3 => "the mobile operator disables the hotspot on this connection",
        4 => "this edition of Windows does not include the hotspot",
        5 => "a required operator app is not installed",
        7 => "the system has disabled the hotspot capability",
        _ => "Windows reports the hotspot as unavailable for an unknown reason",
    }
}

/// `TetheringOperationStatus` values other than `Success`.
fn describe_tethering_status(code: i32) -> &'static str {
    match code {
        2 => "the mobile broadband device is off",
        3 => "Wi-Fi is turned off; turn it on and try again",
        4 | 5 => "the operator's entitlement check failed",
        6 => "another hotspot operation is still in progress; try again in a moment",
        7 => "Bluetooth is off",
        8 => "the upstream connection has limited connectivity",
        _ => "Windows gave no specific reason",
    }
}

fn read_hotspot_credentials(manager: &NetworkOperatorTetheringManager) -> Option<JoinCredentials> {
    let config = manager.GetCurrentAccessPointConfiguration().ok()?;
    // Only a band Windows was told to use is a fact. "Auto" leaves the choice
    // to Windows, so the band is unknown and joiners must not force one.
    let band = match config.Band() {
        Ok(TetheringWiFiBand::FiveGigahertz) => Some(WifiBand::Ghz5),
        Ok(TetheringWiFiBand::TwoPointFourGigahertz) => Some(WifiBand::Ghz24),
        _ => None,
    };
    Some(JoinCredentials {
        ssid: config.Ssid().ok()?.to_string(),
        passphrase: config.Passphrase().ok()?.to_string(),
        band,
    })
}

fn start_hotspot_blocking(require_wlan: bool, band: HotspotBand) -> Result<HotspotStart, Error> {
    let profile =
        NetworkInformation::GetInternetConnectionProfile().map_err(|_| Error::new(NO_UPSTREAM))?;
    let level = profile
        .GetNetworkConnectivityLevel()
        .ctx("checking the active connection")?;
    // The tethering manager only needs a connected default-route profile, not
    // Internet reachability. LocalAccess / ConstrainedInternetAccess are fine.
    if level == NetworkConnectivityLevel::None {
        return Err(Error::new(NO_UPSTREAM));
    }
    if require_wlan
        && !profile
            .IsWlanConnectionProfile()
            .ctx("checking the active connection")?
    {
        return Err(Error::new(
            "can't start a hotspot: the active connection is not Wi-Fi. Connect to a Wi-Fi network first",
        ));
    }

    let capability =
        NetworkOperatorTetheringManager::GetTetheringCapabilityFromConnectionProfile(&profile)
            .ctx("checking hotspot support")?;
    if capability != TetheringCapability::Enabled {
        return Err(Error::new(format!(
            "can't start a hotspot: {}",
            describe_tethering_capability(capability.0)
        )));
    }

    let manager = NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile)
        .ctx("preparing the hotspot")?;
    let mut credentials = read_hotspot_credentials(&manager);
    let state = manager
        .TetheringOperationalState()
        .ctx("reading the hotspot state")?;

    let wants_5ghz = band == HotspotBand::FiveGhz;
    if state == TetheringOperationalState::On {
        // A running hotspot's band can't be changed from here. Reusing it
        // would hand back a 2.4 GHz network to someone who asked for 5 GHz.
        if wants_5ghz {
            let on_5ghz = manager
                .GetCurrentAccessPointConfiguration()
                .and_then(|config| config.Band())
                .map(|band| band == TetheringWiFiBand::FiveGigahertz)
                .unwrap_or(false);
            if !on_5ghz {
                return Err(Error::new(
                    "the hotspot is already on, and not set to 5 GHz. Turn it off in Windows settings, then start it again here",
                ));
            }
        }
        return Ok(HotspotStart {
            manager: Agile(manager),
            credentials,
            started: false,
            restore_band: None,
        });
    }
    if state == TetheringOperationalState::InTransition {
        return Err(Error::new(
            "the hotspot is changing state; try again in a moment",
        ));
    }

    let restore_band = if wants_5ghz {
        select_5ghz(&manager)?
    } else {
        None
    };
    // The credentials were read before the band was switched.
    if wants_5ghz && let Some(credentials) = credentials.as_mut() {
        credentials.band = Some(WifiBand::Ghz5);
    }
    // From here on a failure must put the saved band back.
    let put_back = |manager: &NetworkOperatorTetheringManager| {
        if let Some(previous) = restore_band {
            restore_hotspot_band(manager, previous);
        }
    };

    let result = match manager
        .StartTetheringAsync()
        .ctx("starting the hotspot")
        .and_then(|op| op.join().ctx("starting the hotspot"))
    {
        Ok(result) => result,
        Err(error) => {
            put_back(&manager);
            return Err(error);
        }
    };
    let status = result.Status().ctx("reading the hotspot result")?;
    if status != TetheringOperationStatus::Success {
        put_back(&manager);
        let detail = result
            .AdditionalErrorMessage()
            .map(|m| m.to_string())
            .unwrap_or_default();
        return Err(Error::new(format!(
            "Windows could not start the hotspot: {}{}",
            describe_tethering_status(status.0),
            if detail.is_empty() {
                String::new()
            } else {
                format!(" ({detail})")
            }
        )));
    }
    Ok(HotspotStart {
        manager: Agile(manager),
        credentials,
        started: true,
        restore_band,
    })
}

// ───────────────────────────── Wi-Fi join ─────────────────────────────

fn first_wifi_adapter() -> Result<WiFiAdapter, Error> {
    let access = WiFiAdapter::RequestAccessAsync()
        .ctx("asking Windows for Wi-Fi access")?
        .join()
        .ctx("asking Windows for Wi-Fi access")?;
    if access != WiFiAccessStatus::Allowed {
        return Err(Error::new(
            "Windows did not allow Clipx to use Wi-Fi; allow it in Settings > Privacy > Location",
        ));
    }
    let adapters = WiFiAdapter::FindAllAdaptersAsync()
        .ctx("listing Wi-Fi adapters")?
        .join()
        .ctx("listing Wi-Fi adapters")?;
    if adapters.Size().ctx("listing Wi-Fi adapters")? == 0 {
        return Err(Error::new("this PC has no Wi-Fi adapter"));
    }
    adapters.GetAt(0).ctx("listing Wi-Fi adapters")
}

fn connected_ssid(adapter: &WiFiAdapter) -> Option<String> {
    adapter
        .NetworkAdapter()
        .ok()?
        .GetConnectedProfileAsync()
        .ok()?
        .join()
        .ok()?
        .WlanConnectionProfileDetails()
        .ok()?
        .GetConnectedSsid()
        .ok()
        .map(|s| s.to_string())
}

/// Returns the adapter and whether this call changed the connection.
fn join_network_blocking(
    credentials: &JoinCredentials,
) -> Result<(Agile<WiFiAdapter>, bool), Error> {
    let adapter = first_wifi_adapter()?;
    if connected_ssid(&adapter).as_deref() == Some(credentials.ssid.as_str()) {
        return Ok((Agile(adapter), false));
    }
    adapter
        .ScanAsync()
        .ctx("scanning for Wi-Fi networks")?
        .join()
        .ctx("scanning for Wi-Fi networks")?;
    let report = adapter.NetworkReport().ctx("reading scan results")?;
    let mut target = None;
    for network in report.AvailableNetworks().ctx("reading scan results")? {
        if network.Ssid().ctx("reading scan results")? == credentials.ssid {
            target = Some(network);
            break;
        }
    }
    let Some(network) = target else {
        return Err(Error::new(format!(
            "the network `{}` is not in range; move closer and try again",
            credentials.ssid
        )));
    };

    // Manual: do not reconnect to a temporary group on every start.
    let kind = WiFiReconnectionKind::Manual;
    let result = if credentials.passphrase.is_empty() {
        adapter
            .ConnectAsync(&network, kind)
            .ctx("connecting to Wi-Fi")?
            .join()
            .ctx("connecting to Wi-Fi")?
    } else {
        let credential = PasswordCredential::new().ctx("preparing the Wi-Fi password")?;
        credential
            .SetPassword(&HSTRING::from(credentials.passphrase.as_str()))
            .ctx("preparing the Wi-Fi password")?;
        adapter
            .ConnectWithPasswordCredentialAsync(&network, kind, &credential)
            .ctx("connecting to Wi-Fi")?
            .join()
            .ctx("connecting to Wi-Fi")?
    };
    let status = result
        .ConnectionStatus()
        .ctx("reading the connect result")?;
    if status != WiFiConnectionStatus::Success {
        return Err(Error::new(format!(
            "could not join `{}` (Windows status {}); check the password",
            credentials.ssid, status.0
        )));
    }
    Ok((Agile(adapter), true))
}

// ───────────────────────────── Wi-Fi Direct: legacy group ─────────────────────────────

fn start_legacy_group_blocking(
    ssid: &str,
    passphrase: &str,
    notifier: Notifier,
) -> Result<LegacyGroup, Error> {
    let publisher = WiFiDirectAdvertisementPublisher::new().ctx("starting Wi-Fi Direct")?;
    let advertisement = publisher.Advertisement().ctx("configuring Wi-Fi Direct")?;
    advertisement
        .SetIsAutonomousGroupOwnerEnabled(true)
        .ctx("configuring Wi-Fi Direct")?;
    advertisement
        .SetListenStateDiscoverability(WiFiDirectAdvertisementListenStateDiscoverability::Normal)
        .ctx("configuring Wi-Fi Direct")?;
    let legacy = advertisement
        .LegacySettings()
        .ctx("configuring the legacy access point")?;
    legacy
        .SetIsEnabled(true)
        .ctx("configuring the legacy access point")?;
    legacy
        .SetSsid(&HSTRING::from(ssid))
        .ctx("configuring the legacy access point")?;
    let credential = PasswordCredential::new().ctx("configuring the legacy access point")?;
    credential
        .SetPassword(&HSTRING::from(passphrase))
        .ctx("configuring the legacy access point")?;
    legacy
        .SetPassphrase(&credential)
        .ctx("configuring the legacy access point")?;

    // Group created / removed, as the status moves through Started and
    // Aborted/Stopped. The handler ignores its arguments and reads the
    // status from a clone of the publisher.
    let observed = Agile(publisher.clone());
    let token = publisher
        .StatusChanged(&TypedEventHandler::<
            WiFiDirectAdvertisementPublisher,
            WiFiDirectAdvertisementPublisherStatusChangedEventArgs,
        >::new(move |_, _| {
            if let Ok(status) = observed.get().Status() {
                if status == WiFiDirectAdvertisementPublisherStatus::Started {
                    notify(&notifier, NetworkChange::WifiDirectGroupCreated);
                } else if status == WiFiDirectAdvertisementPublisherStatus::Aborted
                    || status == WiFiDirectAdvertisementPublisherStatus::Stopped
                {
                    notify(&notifier, NetworkChange::WifiDirectGroupRemoved);
                }
            }
            Ok(())
        }))
        .ctx("watching the Wi-Fi Direct group")?;

    publisher.Start().ctx("starting the Wi-Fi Direct group")?;

    // Start is asynchronous: wait until Windows says the group is up.
    for _ in 0..50 {
        let status = publisher.Status().ctx("reading the group status")?;
        if status == WiFiDirectAdvertisementPublisherStatus::Started {
            return Ok(LegacyGroup {
                publisher: Agile(publisher),
                token,
            });
        }
        if status == WiFiDirectAdvertisementPublisherStatus::Aborted
            || status == WiFiDirectAdvertisementPublisherStatus::Stopped
        {
            let _ = publisher.RemoveStatusChanged(token);
            return Err(Error::new(
                "Windows refused to start the Wi-Fi Direct group; Wi-Fi may be off, or the adapter does not support Wi-Fi Direct",
            ));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = publisher.Stop();
    let _ = publisher.RemoveStatusChanged(token);
    Err(Error::new(
        "the Wi-Fi Direct group did not start within 5 seconds",
    ))
}

// ───────────────────────────── Wi-Fi Direct: real P2P ─────────────────────────────

/// Starts advertising this PC as a P2P device and listening for requests.
fn start_p2p_blocking(
    p2p: Arc<P2pShared>,
) -> Result<
    (
        Agile<WiFiDirectAdvertisementPublisher>,
        Agile<WiFiDirectConnectionListener>,
        i64,
    ),
    Error,
> {
    let publisher = WiFiDirectAdvertisementPublisher::new().ctx("starting Wi-Fi Direct")?;
    let advertisement = publisher.Advertisement().ctx("configuring Wi-Fi Direct")?;
    // A real P2P device: the group owner is negotiated, not autonomous.
    advertisement
        .SetIsAutonomousGroupOwnerEnabled(false)
        .ctx("configuring Wi-Fi Direct")?;
    advertisement
        .SetListenStateDiscoverability(WiFiDirectAdvertisementListenStateDiscoverability::Normal)
        .ctx("configuring Wi-Fi Direct")?;

    let listener =
        WiFiDirectConnectionListener::new().ctx("listening for Wi-Fi Direct requests")?;
    let shared = p2p.clone();
    let token = listener
        .ConnectionRequested(&TypedEventHandler::<
            WiFiDirectConnectionListener,
            WiFiDirectConnectionRequestedEventArgs,
        >::new(move |_, args| {
            // VERSION-SENSITIVE: with windows 0.62 delegate arguments are
            // `Ref<T>` and `.ok()?` yields the interface. If your version
            // passes `Option<&T>`, use `args.as_ref().ok_or_else(|| ::windows::core::Error::from(::windows::Win32::Foundation::E_POINTER))?`.
            let request = args.ok()?.GetConnectionRequest()?;
            let info = request.DeviceInformation()?;
            let id = info.Id()?.to_string();
            let from = P2pPeer {
                id: P2pPeerId(id.clone()),
                name: info.Name()?.to_string(),
            };
            {
                let mut state = lock(&p2p.state);
                // The same device may ask again; keep only the newest.
                state.requests.retain(|r| r.id.0 != id);
                state.requests.push(IncomingRequest {
                    id: P2pRequestId(id),
                    from,
                    request: Agile(request),
                });
            }
            p2p.signal();
            Ok(())
        }))
        .ctx("listening for Wi-Fi Direct requests")?;

    // Without the tag the search still works; it is only how peers tell
    // this PC apart.
    let mut nonce = [0; 8];
    OsRng.fill_bytes(&mut nonce);
    lock(&shared.state).nonce = nonce;
    if let Err(error) = add_clipx_tag(&publisher, nonce) {
        tracing::warn!(%error, "could not add the Clipx tag to the Wi-Fi Direct advertisement");
    }
    publisher.Start().ctx("starting Wi-Fi Direct discovery")?;
    Ok((Agile(publisher), Agile(listener), token))
}

/// Vendor tag that marks a P2P advertisement as Clipx's: `clipx` followed by
/// a nonce. The OUI is a locally administered placeholder, not an assigned one.
const CLIPX_OUI: [u8; 3] = [0x02, 0x63, 0x78];
const CLIPX_OUI_TYPE: u8 = 1;
const CLIPX_TAG: &[u8] = b"clipx";

fn buffer(bytes: &[u8]) -> ::windows::core::Result<IBuffer> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(bytes)?;
    writer.DetachBuffer()
}

fn add_clipx_tag(
    publisher: &WiFiDirectAdvertisementPublisher,
    nonce: [u8; 8],
) -> ::windows::core::Result<()> {
    let element = WiFiDirectInformationElement::new()?;
    element.SetOui(&buffer(&CLIPX_OUI)?)?;
    element.SetOuiType(CLIPX_OUI_TYPE)?;
    element.SetValue(&buffer(&[CLIPX_TAG, &nonce].concat())?)?;
    publisher
        .Advertisement()?
        .InformationElements()?
        .Append(&element)
}

/// One discovery scan. Takes several seconds.
fn read_bytes(buffer: &IBuffer) -> ::windows::core::Result<Vec<u8>> {
    let mut bytes = vec![0; buffer.Length()? as usize];
    DataReader::FromBuffer(buffer)?.ReadBytes(&mut bytes)?;
    Ok(bytes)
}

/// The nonce from a device's Clipx tag, if it carries one.
fn clipx_nonce(device: &DeviceInformation) -> ::windows::core::Result<Option<[u8; 8]>> {
    for element in WiFiDirectInformationElement::CreateFromDeviceInformation(device)? {
        if element.OuiType()? != CLIPX_OUI_TYPE || read_bytes(&element.Oui()?)? != CLIPX_OUI {
            continue;
        }
        let value = read_bytes(&element.Value()?)?;
        if let Some(rest) = value.strip_prefix(CLIPX_TAG)
            && let Ok(nonce) = <[u8; 8]>::try_from(rest)
        {
            return Ok(Some(nonce));
        }
    }
    Ok(None)
}

/// One scan. Remembers every Clipx device and returns those this PC should
/// connect to; the others are expected to connect to it.
fn find_peers_blocking(p2p: &P2pShared) -> Result<Vec<P2pPeer>, Error> {
    let selector =
        WiFiDirectDevice::GetDeviceSelector2(WiFiDirectDeviceSelectorType::AssociationEndpoint)
            .ctx("preparing Wi-Fi Direct discovery")?;
    let properties: IIterable<HSTRING> = vec![HSTRING::from(
        "System.Devices.WiFiDirect.InformationElements",
    )]
    .into();
    let devices =
        DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&selector, &properties)
            .ctx("scanning for Wi-Fi Direct devices")?
            .join()
            .ctx("scanning for Wi-Fi Direct devices")?;
    let own = lock(&p2p.state).nonce;
    let mut known = HashMap::new();
    let mut peers = Vec::new();
    for device in devices {
        // A device without a readable tag is not Clipx.
        let Ok(Some(nonce)) = clipx_nonce(&device) else {
            continue;
        };
        let id = device.Id().ctx("reading a nearby device")?.to_string();
        let name = device.Name().ctx("reading a nearby device")?.to_string();
        tracing::debug!(%name, "Wi-Fi Direct: found a Clipx device");
        if own < nonce {
            peers.push(P2pPeer {
                id: P2pPeerId(id.clone()),
                name,
            });
        }
        known.insert(id, Agile(device));
    }
    lock(&p2p.state).known = known;
    Ok(peers)
}

/// Pairs with a device that asked to connect (push button, no PIN).
fn pair_blocking(info: &DeviceInformation) -> Result<(), Error> {
    let pairing = info.Pairing().ctx("pairing over Wi-Fi Direct")?;
    if pairing.IsPaired().ctx("pairing over Wi-Fi Direct")? {
        tracing::info!("Wi-Fi Direct: already paired, skipping pairing");
        return Ok(());
    }
    // Wi-Fi Direct pairing has to be told which method to use.
    let parameters = WiFiDirectConnectionParameters::new().ctx("preparing Wi-Fi Direct pairing")?;
    parameters
        .PreferenceOrderedConfigurationMethods()
        .and_then(|methods| methods.Append(WiFiDirectConfigurationMethod::PushButton))
        .ctx("preparing Wi-Fi Direct pairing")?;
    parameters
        .SetPreferredPairingProcedure(WiFiDirectPairingProcedure::GroupOwnerNegotiation)
        .ctx("preparing Wi-Fi Direct pairing")?;

    let custom = pairing.Custom().ctx("pairing over Wi-Fi Direct")?;
    let token = custom
        .PairingRequested(&TypedEventHandler::<
            DeviceInformationCustomPairing,
            DevicePairingRequestedEventArgs,
        >::new(|_, args| {
            tracing::info!("Wi-Fi Direct: Windows asked to confirm pairing, accepting");
            args.ok()?.Accept()
        }))
        .ctx("pairing over Wi-Fi Direct")?;
    tracing::info!("Wi-Fi Direct: pairing started");
    let result = custom
        .PairWithProtectionLevelAndSettingsAsync(
            DevicePairingKinds::ConfirmOnly,
            DevicePairingProtectionLevel::Default,
            &parameters,
        )
        .ctx("pairing over Wi-Fi Direct")
        .and_then(|op| op.join().ctx("pairing over Wi-Fi Direct"));
    let _ = custom.RemovePairingRequested(token);
    let status = result?.Status().ctx("pairing over Wi-Fi Direct")?;
    tracing::info!(status = status.0, "Wi-Fi Direct: pairing finished");
    if status != DevicePairingResultStatus::Paired
        && status != DevicePairingResultStatus::AlreadyPaired
    {
        return Err(Error::new(format!(
            "Wi-Fi Direct pairing failed (status {})",
            status.0
        )));
    }
    Ok(())
}

/// Connects to a device and watches the connection. Windows negotiates the
/// group owner and, for a first connection, may show its own pairing
/// prompt.
fn connect_p2p_blocking(
    device_id: &str,
    notifier: Notifier,
    p2p: Arc<P2pShared>,
) -> Result<P2pLink, Error> {
    tracing::info!("Wi-Fi Direct: opening the connection");
    let device = WiFiDirectDevice::FromIdAsync(&HSTRING::from(device_id))
        .ctx("connecting over Wi-Fi Direct")?
        .join()
        .ctx("connecting over Wi-Fi Direct")?;
    let status = device
        .ConnectionStatus()
        .ctx("reading the Wi-Fi Direct connection")?;
    tracing::info!(status = status.0, "Wi-Fi Direct: connection opened");
    if status != WiFiDirectConnectionStatus::Connected {
        return Err(Error::new(
            "the Wi-Fi Direct device did not accept the connection",
        ));
    }

    let observed = Agile(device.clone());
    let watcher_notifier = notifier.clone();
    let token = device
        .ConnectionStatusChanged(&TypedEventHandler::<WiFiDirectDevice, IInspectable>::new(
            move |_, _| {
                let connected = observed
                    .get()
                    .ConnectionStatus()
                    .is_ok_and(|s| s == WiFiDirectConnectionStatus::Connected);
                notify(
                    &watcher_notifier,
                    if connected {
                        NetworkChange::WifiDirectGroupCreated
                    } else {
                        NetworkChange::WifiDirectGroupRemoved
                    },
                );
                p2p.signal();
                Ok(())
            },
        ))
        .ctx("watching the Wi-Fi Direct connection")?;
    notify(&notifier, NetworkChange::WifiDirectGroupCreated);
    Ok(P2pLink {
        device: Agile(device),
        token,
    })
}

// ───────────────────────────── deactivation ─────────────────────────────

fn teardown(activation: Activation, p2p: &P2pShared) -> Result<(), Error> {
    match activation {
        Activation::WifiRadios(radios) => {
            let mut first_error = None;
            for radio in radios {
                let outcome = radio
                    .get()
                    .SetStateAsync(RadioState::Off)
                    .ctx("turning Wi-Fi off")
                    .and_then(|op| op.join().ctx("turning Wi-Fi off"));
                if let Err(e) = outcome
                    && first_error.is_none()
                {
                    first_error = Some(e);
                }
            }
            first_error.map_or(Ok(()), Err)
        }
        Activation::Hotspot(hold) => {
            let outcome = stop_hotspot(hold.manager.get());
            // Put back the band Windows had saved, whether or not stopping
            // reported success: the choice was only meant for this session.
            if let Some(previous) = hold.restore_band {
                restore_hotspot_band(hold.manager.get(), previous);
            }
            outcome
        }
        Activation::LegacyGroup(group) => {
            let _ = group.publisher.get().RemoveStatusChanged(group.token);
            group
                .publisher
                .get()
                .Stop()
                .ctx("stopping the Wi-Fi Direct group")
        }
        Activation::Joined(adapter) => adapter.get().Disconnect().ctx("leaving the Wi-Fi network"),
        Activation::P2pDiscovery(session) => {
            session.cancel.cancel();
            let _ = session
                .listener
                .get()
                .RemoveConnectionRequested(session.token);
            let result = session.publisher.get().Stop();
            // Pending requests and found peers are meaningless once the
            // advertisement is gone. Dropping a request closes it.
            p2p.clear();
            result.ctx("stopping Wi-Fi Direct discovery")
        }
        Activation::P2pLink(link) => {
            let _ = link.device.get().RemoveConnectionStatusChanged(link.token);
            link.device
                .get()
                .cast::<IClosable>()
                .and_then(|closable| closable.Close())
                .ctx("closing the Wi-Fi Direct connection")
        }
    }
}

// ───────────────────────────── socket binding ─────────────────────────────

/// What binding a socket to one link needs, gathered from the adapter list.
struct BindTarget {
    v4: Option<Ipv4Addr>,
    v6: Option<Ipv6Addr>,
    if_index: u32,
    ipv6_if_index: u32,
}

fn find_bind_target(link_id: &str) -> Result<BindTarget, Error> {
    let adapter = read_adapters()?
        .into_iter()
        .find(|a| a.id == link_id)
        .ok_or_else(|| Error::new(format!("link `{link_id}` no longer exists")))?;
    let v4 = adapter.addresses.iter().find_map(|a| match a.address {
        IpAddr::V4(ip) => Some(ip),
        _ => None,
    });
    let v6 = adapter.addresses.iter().find_map(|a| match a.address {
        IpAddr::V6(ip) => Some(ip),
        _ => None,
    });
    if v4.is_none() && v6.is_none() {
        return Err(Error::new(format!(
            "link `{}` has no usable IP address to bind to",
            adapter.name
        )));
    }
    Ok(BindTarget {
        v4,
        v6,
        if_index: adapter.if_index,
        ipv6_if_index: adapter.ipv6_if_index,
    })
}

fn set_unicast_if(socket: &Socket, v6: bool, index: u32) -> Result<(), Error> {
    // IPv4 takes the index in network byte order, IPv6 in host order.
    let (level, option, value) = if v6 {
        (IPPROTO_IPV6, IPV6_UNICAST_IF, index)
    } else {
        (IPPROTO_IP, IP_UNICAST_IF, index.to_be())
    };
    // SAFETY: valid socket and a 4-byte option value that outlives the call.
    let rc = unsafe {
        setsockopt(
            socket.as_raw_socket() as usize,
            level,
            option,
            (&value as *const u32).cast::<u8>(),
            std::mem::size_of::<u32>() as i32,
        )
    };
    if rc == 0 {
        Ok(())
    } else {
        // SAFETY: reads the calling thread's last Winsock error.
        let code = unsafe { WSAGetLastError() };
        Err(Error::new(format!(
            "could not select the outgoing interface (Winsock error {code})"
        )))
    }
}

fn apply_binding(socket: &Socket, target: &BindTarget) -> Result<(), Error> {
    // The socket's family is not known from here, so try IPv4, then IPv6;
    // a wrong-family attempt fails without side effects worth keeping.
    let already_bound = socket.local_addr().is_ok();
    let mut last_error = None;

    if let Some(ip) = target.v4 {
        let attempt = set_unicast_if(socket, false, target.if_index).and_then(|()| {
            if already_bound {
                Ok(())
            } else {
                socket
                    .bind(&SocketAddr::new(IpAddr::V4(ip), 0).into())
                    .map_err(|e| Error::new(format!("could not bind to {ip}: {e}")))
            }
        });
        match attempt {
            Ok(()) => return Ok(()),
            Err(e) => last_error = Some(e),
        }
    }
    if let Some(ip) = target.v6 {
        let attempt = set_unicast_if(socket, true, target.ipv6_if_index).and_then(|()| {
            if already_bound {
                Ok(())
            } else {
                socket
                    .bind(&SocketAddr::new(IpAddr::V6(ip), 0).into())
                    .map_err(|e| Error::new(format!("could not bind to {ip}: {e}")))
            }
        });
        match attempt {
            Ok(()) => return Ok(()),
            Err(e) => last_error = Some(e),
        }
    }
    Err(last_error.unwrap_or_else(|| Error::new("nothing to bind the socket to")))
}

// ───────────────────────────── the provider ─────────────────────────────

/// Windows network link provider.
///
/// Reports adapters, watches for network changes through OS callbacks, and
/// creates or joins networks on request. See the [module docs](self) for
/// what is reported and how.
///
/// Dropping the provider cancels every OS callback. Activations that are
/// still running are **not** undone by the drop. The
/// [`NetworkLinkManager`](super::NetworkLinkManager) undoes the ones it
/// created on shutdown. If you use the provider without the manager, call
/// [`deactivate`](NetworkLinkProvider::deactivate) yourself.
///
/// Creating it does not need a Tokio runtime. Its async methods do.
pub struct WindowsLinkProvider {
    inner: Arc<Inner>,
    /// Dropped after `inner`, but safe in either order: the callbacks only
    /// touch the notifier, which `Subscriptions` holds its own `Arc` of.
    _subscriptions: Subscriptions,
}

impl WindowsLinkProvider {
    /// Creates a provider with [`WindowsOptions::default`].
    ///
    /// Reads the adapter list once to learn what the hardware supports
    /// (Wi-Fi, Wi-Fi Direct) and registers the OS change callbacks. If the
    /// read fails, capabilities stay `false` until the first successful
    /// [`get_links`](NetworkLinkProvider::get_links). A callback that cannot
    /// be registered is logged and skipped, so some change events may be
    /// missing but creation never fails.
    pub fn new() -> Self {
        Self::with_options(WindowsOptions::default())
    }

    /// Creates a provider with custom [`WindowsOptions`].
    ///
    /// Behaves like [`new`](Self::new) otherwise.
    pub fn with_options(options: WindowsOptions) -> Self {
        let (notifier_tx, _) = watch::channel(NetworkChange::Initial);
        let notifier: Notifier = Arc::new(notifier_tx);
        let (p2p_tx, _) = watch::channel(());

        let inner = Arc::new(Inner {
            notifier: notifier.clone(),
            options,
            hardware: Hardware::default(),
            active: Mutex::new(HashMap::new()),
            next_handle: AtomicU64::new(1),
            p2p: Arc::new(P2pShared {
                tx: p2p_tx,
                state: Mutex::new(P2pState::default()),
            }),
        });

        // Capabilities depend on the hardware, so learn it up front. A
        // failure here only means the flags stay false until `get_links`.
        match read_adapters() {
            Ok(adapters) => inner.hardware.update(&adapters),
            Err(error) => tracing::debug!(%error, "initial adapter read failed"),
        }

        let subscriptions = Subscriptions::register(&notifier);
        Self {
            inner,
            _subscriptions: subscriptions,
        }
    }

    // ── Windows-specific extras ──
    //
    // These operations have no equivalent in `NetworkLinkProvider` (there is no
    // "turn off" or "decline" request), so they are inherent methods. They are
    // reachable only through a concrete `WindowsLinkProvider`, not through the
    // manager. To expose one there, add an `ActivationRequest` variant and a
    // capability flag, then forward the new arm to the method.
    // According to activation (policy section 13, and the NoReadyLink startup case)
    // is to get a link when there is none. Turning something off/on does the opposite,
    // and it conflicts with the rules:
    // Clipx should never disturb the user's normal connectivity. Turning off Wi-Fi or
    // disconnecting would cut the user's Internet, and possibly the connection Clipx is using.
    // The one legitimate "off" is undoing something Clipx turned on, and deactivate already
    // does that, including for EnableWifi radios.
    // By those above this makes these methods more off the rule so they are not to be added to
    // ActivationRequest

    /// Turns every Wi-Fi radio on or off.
    ///
    /// Returns `true` if at least one radio changed state, and `false` if
    /// all were already in the requested state.
    ///
    /// Unlike [`activate`](NetworkLinkProvider::activate) with
    /// `EnableWifi`, this keeps no record, so nothing is undone
    /// automatically.
    ///
    /// # Errors
    ///
    /// Fails if the PC has no Wi-Fi radio, if Windows denies radio control
    /// (Settings > Privacy > Radios), or if a radio is disabled by airplane
    /// mode, a hardware switch or policy.
    pub async fn set_wifi_enabled(&self, enabled: bool) -> Result<bool, Error> {
        self.set_wifi_radio(None, enabled).await
    }

    /// Turns one Wi-Fi radio on or off, or all of them when `name` is
    /// `None`. Names come from [`wifi_radios`](Self::wifi_radios).
    ///
    /// Returns `true` if anything changed.
    ///
    /// # Errors
    ///
    /// Same as [`set_wifi_enabled`](Self::set_wifi_enabled), and also fails
    /// if no radio has the given name.
    pub async fn set_wifi_radio(&self, name: Option<&str>, enabled: bool) -> Result<bool, Error> {
        let name = name.map(str::to_string);
        let target = if enabled {
            RadioState::On
        } else {
            RadioState::Off
        };
        let changed = blocking(move || set_wifi_radios(name.as_deref(), target)).await?;
        Ok(!changed.is_empty())
    }

    /// Lists the Wi-Fi radios as `(name, is_on)`.
    ///
    /// Radios in any state other than on are reported as off, including
    /// ones disabled by the system.
    ///
    /// # Errors
    ///
    /// Fails if Windows cannot list radios.
    pub async fn wifi_radios(&self) -> Result<Vec<(String, bool)>, Error> {
        blocking(|| {
            let radios = Radio::GetRadiosAsync()
                .ctx("listing radios")?
                .join()
                .ctx("listing radios")?;
            let mut out = Vec::new();
            for radio in radios {
                if radio.Kind().ctx("reading radio kind")? == RadioKind::WiFi {
                    out.push((
                        radio.Name().ctx("reading radio name")?.to_string(),
                        radio.State().ctx("reading radio state")? == RadioState::On,
                    ));
                }
            }
            Ok(out)
        })
        .await
    }

    /// Disconnects the first Wi-Fi adapter from its current network without
    /// turning the radio off.
    pub async fn disconnect_wifi(&self) -> Result<(), Error> {
        blocking(|| {
            first_wifi_adapter()?
                .Disconnect()
                .ctx("disconnecting from Wi-Fi")
        })
        .await
    }

    /// Enables or disables one adapter, like the Network Connections
    /// control panel.
    ///
    /// This runs `netsh`, which **requires administrator rights**. A normal
    /// Clipx process gets an error that says so. Disabling an adapter
    /// removes it from use entirely, so only call this from an explicit
    /// user action.
    ///
    /// # Errors
    ///
    /// Fails if the link no longer exists, if `netsh` cannot run, or if it
    /// reports failure (usually missing administrator rights).
    pub async fn set_link_enabled(&self, link: &LinkId, enabled: bool) -> Result<(), Error> {
        let id = link.0.clone();
        blocking(move || {
            let name = read_adapters()?
                .into_iter()
                .find(|a| a.id == id)
                .map(|a| a.name)
                .ok_or_else(|| Error::new(format!("link `{id}` no longer exists")))?;
            let output = std::process::Command::new("netsh")
                .args(["interface", "set", "interface"])
                .arg(format!("name={name}"))
                .arg(if enabled { "admin=enabled" } else { "admin=disabled" })
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .map_err(|e| Error::new(format!("could not run netsh: {e}")))?;
            if output.status.success() {
                return Ok(());
            }
            let text = format!(
                "{} {}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            Err(Error::new(format!(
                "could not {} `{name}`: {}. Changing an adapter's state normally requires running Clipx as administrator",
                if enabled { "enable" } else { "disable" },
                text.trim()
            )))
        })
        .await
    }

    /// Declines a pending Wi-Fi Direct connection request, closing it so
    /// the other device is told.
    ///
    /// Pending requests are listed by
    /// [`p2p_snapshot`](NetworkLinkProvider::p2p_snapshot).
    ///
    /// # Errors
    ///
    /// Fails if the request is no longer pending (already accepted,
    /// declined, or discovery was stopped) or if Windows cannot close it.
    pub async fn decline_wifi_direct_request(&self, id: &P2pRequestId) -> Result<(), Error> {
        let removed = {
            let mut state = lock(&self.inner.p2p.state);
            let position = state.requests.iter().position(|r| &r.id == id);
            position.map(|i| state.requests.remove(i))
        };
        let Some(request) = removed else {
            return Err(Error::new("that Wi-Fi Direct request is no longer pending"));
        };
        self.inner.p2p.signal();
        blocking(move || {
            request
                .request
                .get()
                .cast::<IClosable>()
                .and_then(|closable| closable.Close())
                .ctx("declining the request")
        })
        .await
    }

    // ── Activation implementations ──

    async fn enable_wifi(&self) -> Result<ActivationOutcome, Error> {
        let turned_on = blocking(|| set_wifi_radios(None, RadioState::On)).await?;
        let changed = !turned_on.is_empty();
        let handle = self.inner.new_handle("wifi-radio");
        if changed {
            self.inner
                .insert(&handle, Activation::WifiRadios(turned_on));
        }
        Ok(ActivationOutcome {
            handle,
            credentials: None,
            changed_system: changed,
        })
    }

    async fn start_hotspot(&self, band: HotspotBand) -> Result<ActivationOutcome, Error> {
        let require_wlan = self.inner.options.hotspot_requires_wlan_upstream;
        let start = blocking(move || start_hotspot_blocking(require_wlan, band)).await?;
        let handle = self.inner.new_handle("hotspot");
        if start.started {
            self.inner.insert(
                &handle,
                Activation::Hotspot(HotspotHold {
                    manager: start.manager,
                    restore_band: start.restore_band,
                }),
            );
        }
        Ok(ActivationOutcome {
            handle,
            credentials: start.credentials,
            changed_system: start.started,
        })
    }

    async fn start_legacy_group(&self) -> Result<ActivationOutcome, Error> {
        self.inner.ensure_wifi_direct_free()?;
        let ssid = random_ssid(&self.inner.options.wifi_direct_ssid_prefix);
        let passphrase = random_passphrase();
        let notifier = self.inner.notifier.clone();
        let (s, p) = (ssid.clone(), passphrase.clone());
        let group = blocking(move || start_legacy_group_blocking(&s, &p, notifier)).await?;
        let handle = self.inner.new_handle("wifi-direct-group");
        self.inner.insert(&handle, Activation::LegacyGroup(group));
        Ok(ActivationOutcome {
            handle,
            credentials: Some(JoinCredentials {
                ssid,
                passphrase,
                band: None,
            }),
            changed_system: true,
        })
    }

    async fn join_network(&self, credentials: JoinCredentials) -> Result<ActivationOutcome, Error> {
        let (adapter, changed) = blocking(move || join_network_blocking(&credentials)).await?;
        let handle = self.inner.new_handle("join");
        if changed {
            self.inner.insert(&handle, Activation::Joined(adapter));
        }
        Ok(ActivationOutcome {
            handle,
            credentials: None,
            changed_system: changed,
        })
    }

    async fn start_p2p_discovery(&self) -> Result<ActivationOutcome, Error> {
        self.inner.ensure_wifi_direct_free()?;
        let p2p = self.inner.p2p.clone();
        let (publisher, listener, token) = blocking({
            let p2p = p2p.clone();
            move || start_p2p_blocking(p2p)
        })
        .await?;

        let cancel = CancellationToken::new();
        let every = self.inner.options.p2p_scan_interval;
        let scan_cancel = cancel.clone();
        tokio::spawn(async move {
            while !scan_cancel.is_cancelled() {
                let scan = p2p.clone();
                match blocking(move || find_peers_blocking(&scan)).await {
                    Ok(peers) => p2p.set_peers(peers),
                    Err(error) => tracing::debug!(%error, "Wi-Fi Direct scan failed"),
                }
                tokio::select! {
                    () = scan_cancel.cancelled() => break,
                    () = tokio::time::sleep(every) => {}
                }
            }
        });

        let handle = self.inner.new_handle("wifi-direct-p2p");
        self.inner.insert(
            &handle,
            Activation::P2pDiscovery(P2pSession {
                publisher,
                listener,
                token,
                cancel,
            }),
        );
        Ok(ActivationOutcome {
            handle,
            credentials: None,
            changed_system: true,
        })
    }

    async fn connect_p2p(&self, device_id: String) -> Result<ActivationOutcome, Error> {
        let notifier = self.inner.notifier.clone();
        let p2p = self.inner.p2p.clone();
        let link = blocking(move || connect_p2p_blocking(&device_id, notifier, p2p)).await?;
        let handle = self.inner.new_handle("wifi-direct-link");
        self.inner.insert(&handle, Activation::P2pLink(link));
        Ok(ActivationOutcome {
            handle,
            credentials: None,
            changed_system: true,
        })
    }

    async fn accept_p2p(&self, id: P2pRequestId) -> Result<ActivationOutcome, Error> {
        let removed = {
            let mut state = lock(&self.inner.p2p.state);
            let position = state.requests.iter().position(|r| r.id == id);
            position.map(|i| state.requests.remove(i))
        };
        let Some(request) = removed else {
            return Err(Error::new(
                "that Wi-Fi Direct request expired or was already handled",
            ));
        };
        self.inner.p2p.signal();
        // The request's id is the requesting device's id. Windows will not
        // open a connection to a device it has not paired with.
        // The request object stays alive until the connection is made.
        let request = blocking(move || {
            // Pair through the request's own device object: one looked up by
            // id is not the same kind of object.
            let info = request
                .request
                .get()
                .DeviceInformation()
                .ctx("reading the Wi-Fi Direct request")?;
            pair_blocking(&info)?;
            Ok(request)
        })
        .await?;
        self.connect_p2p(request.id.0.clone()).await
    }
}

impl Default for WindowsLinkProvider {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait]
impl NetworkLinkProvider for WindowsLinkProvider {
    /// Lists every adapter Windows reports, except loopback, including
    /// adapters that are down or have no address.
    ///
    /// Addresses still being checked for duplicates (tentative IPv6) are
    /// left out. Kind and role are derived from the adapter type and
    /// description, and are `Unknown` or `Other` when they cannot be
    /// determined. Also refreshes what the capabilities depend on.
    ///
    /// # Errors
    ///
    /// Fails if Windows cannot list adapters, or if the list kept changing
    /// while it was read.
    async fn get_links(&self) -> Result<Vec<PlatformLink>, PlatformNetworkError> {
        let inner = self.inner.clone();
        blocking(move || {
            let adapters = read_adapters()?;
            inner.hardware.update(&adapters);
            inner.hardware.hotspot_band.store(
                probe_hotspot_5ghz(inner.options.hotspot_requires_wlan_upstream),
                Ordering::Relaxed,
            );
            let activity = inner.activity();
            let extras = read_profile_info();
            Ok(adapters
                .into_iter()
                .map(|raw| to_link(raw, activity, &extras))
                .collect())
        })
        .await
    }

    /// Subscribes to changes. Driven by OS callbacks, so it fires
    /// immediately, not on a timer.
    ///
    /// The variant is the most specific one the OS callback can tell
    /// (`AddressChanged`, `WifiConnected`, `NetworkLost`, and so on).
    /// Route changes and anything unclassifiable arrive as `Other`. Treat
    /// it as a signal to call [`get_links`](Self::get_links).
    fn watch(&self) -> watch::Receiver<NetworkChange> {
        self.inner.notifier.subscribe()
    }

    /// Selects the link as the outgoing interface (`IP_UNICAST_IF`) and
    /// binds the socket to the link's address, so traffic really uses that
    /// link even when the routing table prefers another.
    ///
    /// The socket's address family is not known here, so IPv4 is tried
    /// first, then IPv6. If the socket is already bound, only the outgoing
    /// interface is set.
    ///
    /// # Errors
    ///
    /// Fails if the link no longer exists, has no IP address, or neither
    /// family could be applied.
    async fn bind_socket(
        &self,
        socket: &Socket,
        link_id: &LinkId,
    ) -> Result<(), PlatformNetworkError> {
        let id = link_id.0.clone();
        let target = blocking(move || find_bind_target(&id)).await?;
        apply_binding(socket, &target)
    }

    /// Reports what this PC can do, based on its hardware.
    ///
    /// - `reports_metrics` is always `true`.
    /// - Enabling Wi-Fi, hosting a hotspot, and joining a network need a
    ///   physical Wi-Fi adapter. Whether an Internet connection to share
    ///   exists is checked when the hotspot is requested, not here.
    /// - Wi-Fi Direct (legacy group and real P2P) needs Windows to have
    ///   created Wi-Fi Direct virtual adapters, which it only does when the
    ///   Wi-Fi driver supports it.
    ///
    /// The flags are updated by every [`get_links`](Self::get_links) call.
    async fn wifi_radio_state(&self) -> WifiRadioState {
        match self.wifi_radios().await {
            Ok(radios) if radios.is_empty() => WifiRadioState::Unavailable,
            Ok(radios) if radios.iter().any(|(_, on)| *on) => WifiRadioState::On,
            Ok(_) => WifiRadioState::Off,
            Err(error) => {
                tracing::debug!(%error, "could not read the Wi-Fi radio state");
                WifiRadioState::Unknown
            }
        }
    }

    fn capabilities(&self) -> ProviderCapabilities {
        let wifi = self.inner.hardware.wifi.load(Ordering::Relaxed);
        let wifi_direct = self.inner.hardware.wifi_direct.load(Ordering::Relaxed);
        ProviderCapabilities {
            reports_metrics: true,
            can_enable_wifi: wifi,
            // Whether an upstream connection exists is checked when the
            // hotspot is requested, with a clear error.
            can_host_hotspot: wifi,
            can_choose_hotspot_band: wifi
                && self.inner.hardware.hotspot_band.load(Ordering::Relaxed),
            can_host_wifi_direct_group: wifi_direct,
            can_join_network: wifi,
            can_wifi_direct_p2p: wifi_direct,
        }
    }

    /// Performs an activation. Check
    /// [`capabilities`](Self::capabilities) first; the manager does.
    ///
    /// Every request is user-initiated. The handle in the outcome is
    /// opaque. Only activations with `changed_system == true` are recorded
    /// and can be passed to [`deactivate`](Self::deactivate).
    ///
    /// | Request | Behavior | `credentials` | `changed_system` is `false` when |
    /// |---|---|---|---|
    /// | `EnableWifi` | Turns on every Wi-Fi radio that is off | `None` | all radios were already on |
    /// | `StartHotspot` | Starts Windows' mobile hotspot on the current default connection. With `HotspotBand::FiveGhz` it first saves 5 GHz as the hotspot band (put back when Clipx stops it), and fails rather than use another band | the hotspot's SSID and password, `None` if unreadable | the hotspot was already on |
    /// | `StartWifiDirectGroup` | Starts a legacy access point with a random SSID (`DIRECT-cw-xxxxxxxx`) and a random 20-character password. Waits up to 5 seconds for it to start | the generated pair | never |
    /// | `JoinNetwork` | Connects the first Wi-Fi adapter to the given network, with manual reconnection so it does not rejoin on every start | `None` | already connected to that SSID |
    /// | `StartWifiDirectDiscovery` | Advertises this PC, listens for requests, and rescans nearby devices every `p2p_scan_interval` | `None` | never |
    /// | `ConnectWifiDirectPeer` | Connects to a discovered device. Blocks until Windows finishes, and may show a pairing prompt | `None` | never |
    /// | `AcceptWifiDirectRequest` | Removes the pending request and connects to the device that sent it | `None` | never |
    ///
    /// More activation request might be added on the future so check [`ActivationRequest`]
    ///
    /// # Errors
    ///
    /// Messages are written for users. Typical causes: no Wi-Fi radio or
    /// adapter, access denied in Windows privacy settings, no Internet to
    /// share (hotspot), network not in range or wrong password (join), or
    /// a Wi-Fi Direct group and discovery trying to run together.
    async fn activate(
        &self,
        request: ActivationRequest,
    ) -> Result<ActivationOutcome, PlatformNetworkError> {
        match request {
            ActivationRequest::EnableWifi => self.enable_wifi().await,
            ActivationRequest::StartHotspot { band } => self.start_hotspot(band).await,
            ActivationRequest::StartWifiDirectGroup => self.start_legacy_group().await,
            ActivationRequest::JoinNetwork(credentials) => self.join_network(credentials).await,
            ActivationRequest::StartWifiDirectDiscovery => self.start_p2p_discovery().await,
            ActivationRequest::ConnectWifiDirectPeer(peer) => {
                // The side that starts the connection pairs first.
                let info = lock(&self.inner.p2p.state).known.get(&peer.0).cloned();
                if let Some(info) = info {
                    blocking(move || pair_blocking(info.get())).await?;
                }
                self.connect_p2p(peer.0).await
            }
            ActivationRequest::AcceptWifiDirectRequest(id) => self.accept_p2p(id).await,
        }
    }

    /// Undoes an activation: turns the radios it enabled off, stops the
    /// hotspot, group or discovery, leaves the joined network, or closes
    /// the Wi-Fi Direct connection.
    ///
    /// The handle is consumed even if undoing fails, so a failed call
    /// cannot be retried with the same handle.
    ///
    /// # Errors
    ///
    /// Fails if the handle is unknown (including handles from activations
    /// that changed nothing) or if Windows refuses to undo the change.
    async fn deactivate(&self, handle: &str) -> Result<(), PlatformNetworkError> {
        let activation = lock(&self.inner.active)
            .remove(handle)
            .ok_or_else(|| Error::new(format!("unknown activation handle `{handle}`")))?;
        let p2p = self.inner.p2p.clone();
        blocking(move || teardown(activation, &p2p)).await
    }

    /// Checks whether the hosted network associated with the given activation handle
    /// is still active.
    ///
    /// Returns:
    /// - `Some(true)` if the hotspot or Wi-Fi Direct group is active.
    /// - `Some(false)` if the hosted network is no longer active.
    /// - `None` if the handle is not tracked, does not represent a hosted network,
    ///   or its operational status cannot be determined.
    ///
    /// Hotspots that were already active before the application started tracking
    /// them are not recorded and therefore return `None`.
    async fn activation_alive(&self, handle: &str) -> Option<bool> {
        let inner = self.inner.clone();
        let handle = handle.to_string();
        blocking(move || {
            let active = lock(&inner.active);
            let alive = match active.get(&handle) {
                Some(Activation::Hotspot(hold)) => hold
                    .manager
                    .get()
                    .TetheringOperationalState()
                    .ok()
                    .map(|s| s != TetheringOperationalState::Off),
                Some(Activation::LegacyGroup(group)) => {
                    group.publisher.get().Status().ok().map(|s| {
                        s != WiFiDirectAdvertisementPublisherStatus::Aborted
                            && s != WiFiDirectAdvertisementPublisherStatus::Stopped
                    })
                }
                // Not recorded (a hotspot that was already on) or not hosting.
                _ => None,
            };
            tracing::trace!(handle = %handle, ?alive, "checked a hosted network");
            Ok(alive)
        })
        .await
        .ok()
        .flatten()
    }

    /// Closes every Wi-Fi Direct P2P connection Clipx holds. Hotspots and
    /// legacy groups are left alone.
    async fn disconnect_wifi_direct(&self) -> Result<(), PlatformNetworkError> {
        let links: Vec<Activation> = {
            let mut active = lock(&self.inner.active);
            let handles: Vec<String> = active
                .iter()
                .filter(|(_, a)| matches!(a, Activation::P2pLink(_)))
                .map(|(handle, _)| handle.clone())
                .collect();
            handles.iter().filter_map(|h| active.remove(h)).collect()
        };
        let p2p = self.inner.p2p.clone();
        let notifier = self.inner.notifier.clone();
        blocking(move || {
            let mut result = Ok(());
            for link in links {
                result = result.and(teardown(link, &p2p));
                notify(&notifier, NetworkChange::WifiDirectGroupRemoved);
            }
            result
        })
        .await
    }

    /// Subscribes to Wi-Fi Direct discovery changes (devices found or
    /// lost, requests arriving or leaving). Returns `None` if this PC has
    /// no Wi-Fi Direct support.
    ///
    /// A bare "something changed" signal; call
    /// [`p2p_snapshot`](Self::p2p_snapshot) for the state.
    fn watch_p2p(&self) -> Option<watch::Receiver<()>> {
        self.inner
            .hardware
            .wifi_direct
            .load(Ordering::Relaxed)
            .then(|| self.inner.p2p.tx.subscribe())
    }

    /// Returns nearby Wi-Fi Direct devices and pending incoming requests.
    ///
    /// Both lists are empty unless `StartWifiDirectDiscovery` is active.
    /// Stopping discovery clears them.
    async fn p2p_snapshot(&self) -> Result<P2pSnapshot, PlatformNetworkError> {
        // One connection at a time: nothing to do while one is up.
        let linked = lock(&self.inner.active).values().any(|a| {
            matches!(a, Activation::P2pLink(link) if link
                .device
                .get()
                .ConnectionStatus()
                .is_ok_and(|s| s == WiFiDirectConnectionStatus::Connected))
        });
        if linked {
            return Ok(P2pSnapshot {
                peers: Vec::new(),
                incoming_requests: Vec::new(),
            });
        }
        let state = lock(&self.inner.p2p.state);
        Ok(P2pSnapshot {
            peers: state.peers.clone(),
            incoming_requests: state
                .requests
                .iter()
                // Only a device seen with the Clipx tag may be accepted.
                .filter(|r| state.known.contains_key(&r.id.0))
                .map(|r| P2pIncomingRequest {
                    id: r.id.clone(),
                    from: r.from.clone(),
                })
                .collect(),
        })
    }
}

// ───────────────────────────── tests ─────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(description: &str, if_type: u32) -> RawAdapter {
        RawAdapter {
            id: "{00000000-0000-0000-0000-000000000001}".into(),
            name: "test".into(),
            description: description.into(),
            if_type,
            oper_status: OPER_UP,
            addresses: vec![LinkAddress {
                address: IpAddr::V4(Ipv4Addr::new(192, 168, 137, 1)),
                prefix_len: 24,
            }],
            link_speed_bps: None,
            has_gateway: false,
            dhcp_client: false,
            if_index: 1,
            ipv6_if_index: 0,
        }
    }

    #[test]
    fn decodes_ipv4_and_ipv6_sockaddrs() {
        let mut v4 = [0u8; 16];
        v4[0..2].copy_from_slice(&2u16.to_ne_bytes());
        v4[4..8].copy_from_slice(&[10, 0, 0, 7]);
        assert_eq!(
            parse_sockaddr_bytes(&v4),
            Some(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 7)))
        );

        let mut v6 = [0u8; 28];
        v6[0..2].copy_from_slice(&23u16.to_ne_bytes());
        v6[8..24].copy_from_slice(&Ipv6Addr::LOCALHOST.octets());
        assert_eq!(
            parse_sockaddr_bytes(&v6),
            Some(IpAddr::V6(Ipv6Addr::LOCALHOST))
        );

        assert_eq!(parse_sockaddr_bytes(&[0u8; 1]), None);
        assert_eq!(parse_sockaddr_bytes(&[0u8; 32]), None);
    }

    #[test]
    fn parses_adapter_guids() {
        assert_eq!(
            parse_guid("{00000000-0000-0000-0000-0000000000FF}"),
            Some(0xFF)
        );
        assert_eq!(parse_guid("not a guid"), None);
    }

    #[test]
    fn classifies_by_type_and_description() {
        assert_eq!(
            classify_kind(IF_TYPE_ETHERNET, "intel(r) ethernet"),
            LinkKind::Ethernet
        );
        assert_eq!(
            classify_kind(IF_TYPE_WIFI, "intel(r) wi-fi 6"),
            LinkKind::Wifi
        );
        assert_eq!(
            classify_kind(IF_TYPE_ETHERNET, "hyper-v virtual ethernet adapter"),
            LinkKind::Other
        );
        assert_eq!(
            classify_kind(IF_TYPE_ETHERNET, "wireguard tunnel"),
            LinkKind::Tunnel
        );
        assert_eq!(
            classify_kind(IF_TYPE_WIFI, "microsoft wi-fi direct virtual adapter #2"),
            LinkKind::WifiDirect
        );
        assert_eq!(
            classify_kind(IF_TYPE_WWAN, "mobile broadband"),
            LinkKind::Cellular
        );
    }

    #[test]
    fn gateway_makes_infrastructure_only_when_live() {
        let mut a = adapter("intel(r) wi-fi 6", IF_TYPE_WIFI);
        a.has_gateway = true;
        assert_eq!(
            assign_kind_role(&a, Activity::default()),
            (LinkKind::Wifi, NetworkRole::Infrastructure)
        );
        a.oper_status = 2;
        assert_eq!(
            assign_kind_role(&a, Activity::default()),
            (LinkKind::Wifi, NetworkRole::Unknown)
        );
    }

    #[test]
    fn virtual_adapter_role_follows_what_we_host() {
        let a = adapter("microsoft wi-fi direct virtual adapter", IF_TYPE_WIFI);
        let none = Activity::default();
        let hotspot = Activity {
            hotspot: true,
            ..none
        };
        let group = Activity {
            legacy_group: true,
            ..none
        };
        let both = Activity {
            hotspot: true,
            legacy_group: true,
            p2p_links: 0,
        };
        let p2p = Activity {
            p2p_links: 1,
            ..none
        };

        assert_eq!(
            assign_kind_role(&a, none),
            (LinkKind::WifiDirect, NetworkRole::Unknown)
        );
        assert_eq!(
            assign_kind_role(&a, hotspot),
            (LinkKind::Wifi, NetworkRole::Hotspot)
        );
        assert_eq!(
            assign_kind_role(&a, group),
            (LinkKind::WifiDirect, NetworkRole::WifiDirectGroupOwner)
        );
        assert_eq!(
            assign_kind_role(&a, both),
            (LinkKind::WifiDirect, NetworkRole::Unknown)
        );
        assert_eq!(
            assign_kind_role(&a, p2p),
            (LinkKind::WifiDirect, NetworkRole::WifiDirectGroupOwner)
        );

        let mut client = a.clone();
        client.dhcp_client = true;
        assert_eq!(
            assign_kind_role(&client, hotspot),
            (LinkKind::WifiDirect, NetworkRole::WifiDirectClient)
        );
    }

    #[test]
    fn generated_credentials_are_valid_for_wpa2() {
        let pass = random_passphrase();
        assert!((8..=63).contains(&pass.len()));
        let ssid = random_ssid("DIRECT-cw-");
        assert!(ssid.len() <= 32 && ssid.starts_with("DIRECT-cw-"));
    }
}
