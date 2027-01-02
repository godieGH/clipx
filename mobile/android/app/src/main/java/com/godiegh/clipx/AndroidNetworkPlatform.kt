package com.godiegh.clipx

import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.location.LocationManager
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.wifi.WifiManager
import android.net.wifi.WifiNetworkSpecifier
import android.net.wifi.p2p.WifiP2pConfig
import android.net.wifi.p2p.WifiP2pGroup
import android.net.wifi.p2p.WifiP2pManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import com.godiegh.clipx.ffi.ActivationCompletion
import com.godiegh.clipx.ffi.DisconnectCompletion
import com.godiegh.clipx.ffi.MobileActivationFailure
import com.godiegh.clipx.ffi.MobileActivationRequest
import com.godiegh.clipx.ffi.MobileActivationResult
import com.godiegh.clipx.ffi.MobileActivationSupport
import com.godiegh.clipx.ffi.MobileJoinCredentials
import com.godiegh.clipx.ffi.MobileLinkAddress
import com.godiegh.clipx.ffi.MobileLinkKind
import com.godiegh.clipx.ffi.MobileLinkMetrics
import com.godiegh.clipx.ffi.MobileLinkState
import com.godiegh.clipx.ffi.MobileLinksResult
import com.godiegh.clipx.ffi.MobileNetworkChange
import com.godiegh.clipx.ffi.MobileNetworkLink
import com.godiegh.clipx.ffi.MobileNetworkRole
import com.godiegh.clipx.ffi.MobileOperationResult
import com.godiegh.clipx.ffi.MobileProviderCapabilities
import com.godiegh.clipx.ffi.MobileSupportStatus
import com.godiegh.clipx.ffi.MobileWifiBand
import com.godiegh.clipx.ffi.MobileWifiRadio
import com.godiegh.clipx.ffi.NetworkChangeSink
import com.godiegh.clipx.ffi.NetworkPlatform
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineExceptionHandler
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.TimeoutCancellationException
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.withTimeout
import java.net.NetworkInterface
import java.security.SecureRandom
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlin.time.Duration.Companion.milliseconds

/**
 * Android implementation of the core's network provider, reached through the
 * UniFFI [NetworkPlatform] contract. The core never sees Android types: this
 * class reports links, support and results in the shared vocabulary.
 *
 * Support is reported separately from authorization:
 *  - EnableWifi: supported, user-mediated (system Wi-Fi panel). Android apps
 *    cannot switch Wi-Fi on or off themselves on API 29+.
 *  - StartHotspot: supported as a local-only hotspot. Needs a runtime
 *    permission, and Android picks the SSID and password.
 *  - JoinNetwork: supported, user-mediated (system approval dialog), via
 *    WifiNetworkSpecifier. The connection is private to Clipx.
 *  - StartWifiDirectGroup: the fast network. A Wi-Fi Direct group on the
 *    5 GHz band, with a name and password Clipx chooses, joined like any
 *    Wi-Fi network. Offered only if this phone supports 5 GHz Wi-Fi Direct.
 *  - StartWifiDirectDiscovery: real Wi-Fi Direct through [WifiDirectP2p],
 *    which also connects to the Clipx devices it finds. Separate connect and
 *    accept requests are therefore not offered.
 *
 * Every method is total: failures are returned as values, never thrown.
 */
@SuppressLint("MissingPermission")
class AndroidNetworkPlatform(context: Context) : NetworkPlatform {
    private val appContext = context.applicationContext
    private val connectivity = appContext.getSystemService(ConnectivityManager::class.java)
    private val wifi = appContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
    private val p2p = appContext.getSystemService(Context.WIFI_P2P_SERVICE) as? WifiP2pManager
    private val mainHandler = Handler(Looper.getMainLooper())
    private val scope = CoroutineScope(
        SupervisorJob() + Dispatchers.Default +
                CoroutineExceptionHandler { _, e ->
                    ClipxLog.e(
                        TAG,
                        "unhandled error in network provider",
                        e
                    )
                },
    )

    @Volatile
    private var sink: NetworkChangeSink? = null

    /** This device's fingerprint, known once the core has started. */
    @Volatile
    var p2pFingerprint: String? = null

    @Volatile
    private var direct: WifiDirectP2p? = null
    private var pollJob: Job? = null
    private var defaultCallback: ConnectivityManager.NetworkCallback? = null

    /** Networks known through callbacks, mapped to a signature of their metrics. */
    private val networks = ConcurrentHashMap<Network, Int>()

    /** What this instance has activated and not yet undone, by handle. */
    private val active = ConcurrentHashMap<String, Active>()
    private val handleCounter = AtomicInteger()

    /** One activation that creates or joins a network at a time. */
    private val establishLock = Mutex()

    private sealed interface Active {
        data object WifiEnabled : Active
        class Hotspot(
            val reservation: WifiManager.LocalOnlyHotspotReservation,
            val credentials: MobileJoinCredentials
        ) : Active

        class Join(val callback: ConnectivityManager.NetworkCallback) : Active

        /** A 5 GHz Wi-Fi Direct group this device owns. */
        class FastGroup(
            val channel: WifiP2pManager.Channel,
            val credentials: MobileJoinCredentials
        ) : Active
    }

    // ---- lifecycle -------------------------------------------------------

    override fun attach(sink: NetworkChangeSink) {
        ClipxLog.d("Network", "step attach")
        this.sink = sink
        if (supportsP2p) {
            direct = p2p?.let { WifiDirectP2p(appContext, it) { announceInterfaceChange() } }
        }
        val callback = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                networks.putIfAbsent(network, 0)
                notify(MobileNetworkChange.APPEAR)
            }

            override fun onLost(network: Network) {
                networks.remove(network)
                notify(MobileNetworkChange.DISAPPEAR)
            }

            override fun onLinkPropertiesChanged(network: Network, linkProperties: LinkProperties) {
                notify(MobileNetworkChange.ADDRESS_CHANGED)
            }

            override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
                // Signal strength changes constantly; only report real changes.
                val signature = metricsSignature(caps)
                if (networks.put(network, signature) != signature) {
                    notify(MobileNetworkChange.METRICS_CHANGED)
                }
            }
        }
        try {
            connectivity.registerNetworkCallback(NetworkRequest.Builder().build(), callback)
            defaultCallback = callback
        } catch (e: Exception) {
            ClipxLog.w(TAG, "network callback not registered; relying on polling", e)
        }
        // Wi-Fi Direct groups and soft-AP interfaces are not Android
        // networks and produce no callback, so also poll for differences.
        pollJob = scope.launch {
            var last = runCatching { snapshot() }.getOrNull()
            while (isActive) {
                delay(POLL_MS.milliseconds)
                val now = runCatching { snapshot() }.getOrNull() ?: continue
                if (now != last) {
                    last = now
                    notify(MobileNetworkChange.OTHER)
                }
            }
        }
    }

    override fun detach() {
        ClipxLog.d("Network", "step detach")
        pollJob?.cancel()
        pollJob = null
        defaultCallback?.let { runCatching { connectivity.unregisterNetworkCallback(it) } }
        defaultCallback = null
        // The core normally undid these already; release leftovers anyway.
        for (handle in active.keys.toList()) release(handle)
        direct?.release()
        direct = null
        networks.clear()
        sink = null
        scope.cancel()
    }

    private fun notify(change: MobileNetworkChange) {
        sink?.notify(change)
    }

    // ---- links -----------------------------------------------------------

    override fun getLinks(): MobileLinksResult = try {
        MobileLinksResult(links = snapshot(), error = null)
    } catch (e: Exception) {
        MobileLinksResult(
            links = emptyList(),
            error = "Could not read network interfaces: ${e.message}"
        )
    }

    private fun networkByInterface(): Map<String, Network> {
        val map = HashMap<String, Network>()
        for (network in networks.keys) {
            val name = connectivity.getLinkProperties(network)?.interfaceName ?: continue
            map[name] = network
        }
        return map
    }

    private fun snapshot(): List<MobileNetworkLink> {
        val backed = networkByInterface()
        val links = ArrayList<MobileNetworkLink>()
        val seen = HashSet<String>()

        // Interface enumeration is the base: it also lists interfaces that
        // have no Android Network (Wi-Fi Direct, soft AP).
        val interfaces = try {
            NetworkInterface.getNetworkInterfaces()?.toList().orEmpty()
        } catch (_: Exception) {
            emptyList()
        }
        for (ni in interfaces) {
            val link = runCatching {
                if (ni.isLoopback || ni.name.isEmpty() || !seen.add(ni.name)) {
                    return@runCatching null
                }
                val addresses = ni.interfaceAddresses.mapNotNull { ia ->
                    val host = ia.address?.hostAddress ?: return@mapNotNull null
                    MobileLinkAddress(stripScope(host), ia.networkPrefixLength.toInt())
                }
                val state = try {
                    if (ni.isUp) MobileLinkState.UP else MobileLinkState.DOWN
                } catch (_: Exception) {
                    MobileLinkState.UNKNOWN
                }
                buildLink(ni.name, state, addresses, backed[ni.name])
            }.getOrNull()
            if (link != null) links += link
        }

        // If enumeration was restricted, fall back to what Android Networks tell us.
        for ((name, network) in backed) {
            if (!seen.add(name)) continue
            val addresses =
                connectivity.getLinkProperties(network)?.linkAddresses.orEmpty().mapNotNull { la ->
                    val host = la.address?.hostAddress ?: return@mapNotNull null
                    MobileLinkAddress(stripScope(host), la.prefixLength)
                }
            links += buildLink(name, MobileLinkState.UP, addresses, network)
        }
        return links
    }

    private fun buildLink(
        name: String,
        state: MobileLinkState,
        addresses: List<MobileLinkAddress>,
        network: Network?,
    ): MobileNetworkLink {
        val caps = network?.let { connectivity.getNetworkCapabilities(it) }
        val byName = classifyInterfaceName(name)
        val isP2pName = byName.kind == InterfaceKind.WIFI_DIRECT
        // The interface name wins for Wi-Fi Direct, which Android may also
        // label as a Wi-Fi transport. Otherwise, the transport is authoritative.
        val kind = when {
            isP2pName -> MobileLinkKind.WIFI_DIRECT
            caps == null -> byName.kind.toFfi()
            caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> MobileLinkKind.WIFI
            caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> MobileLinkKind.ETHERNET
            caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> MobileLinkKind.CELLULAR
            caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN) -> MobileLinkKind.TUNNEL
            else -> byName.kind.toFfi()
        }
        val role = when {
            kind == MobileLinkKind.WIFI && caps?.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) == true ->
                MobileNetworkRole.INFRASTRUCTURE

            byName.role == InterfaceRole.HOTSPOT -> MobileNetworkRole.HOTSPOT
            else -> MobileNetworkRole.UNKNOWN
        }
        val metrics = if (caps == null) {
            MobileLinkMetrics(null, null, null)
        } else {
            val signal = caps.signalStrength
            MobileLinkMetrics(
                linkSpeedBps = caps.linkDownstreamBandwidthKbps.takeIf { it > 0 }
                    ?.let { it * 1000L },
                signalPercent = if (caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) &&
                    signal != NetworkCapabilities.SIGNAL_STRENGTH_UNSPECIFIED
                ) rssiToPercent(signal) else null,
                metered = !caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED),
            )
        }
        if (kind != MobileLinkKind.WIFI_DIRECT) {
            return MobileNetworkLink(name, name, kind, role, state, addresses, metrics)
        }
        // A p2p interface can be up before a group exists. It is usable only
        // with a confirmed group and an IPv4 address.
        val usable = addresses.any { '.' in it.address } && direct?.hasGroup(name) != false
        return MobileNetworkLink(
            name,
            name,
            kind,
            direct?.roleOf(name) ?: role,
            if (usable) state else MobileLinkState.DOWN,
            addresses,
            metrics,
        )
    }

    private fun InterfaceKind.toFfi() = when (this) {
        InterfaceKind.ETHERNET -> MobileLinkKind.ETHERNET
        InterfaceKind.WIFI -> MobileLinkKind.WIFI
        InterfaceKind.WIFI_DIRECT -> MobileLinkKind.WIFI_DIRECT
        InterfaceKind.CELLULAR -> MobileLinkKind.CELLULAR
        InterfaceKind.TUNNEL -> MobileLinkKind.TUNNEL
        InterfaceKind.OTHER -> MobileLinkKind.OTHER
    }

    private fun metricsSignature(caps: NetworkCapabilities): Int =
        listOf(
            caps.linkDownstreamBandwidthKbps,
            caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED),
            caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI),
            caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR),
        ).hashCode()

    // ---- socket binding --------------------------------------------------

    override fun bindSocket(fd: Int, linkId: String): MobileOperationResult {
        val network = networkByInterface()[linkId]
            ?: return MobileOperationResult(
                "Link $linkId is not an Android network, so a socket cannot be bound to it. " +
                        "Use the link's local address instead.",
            )
        return try {
            // fromFd duplicates the descriptor; the core keeps ownership of its own.
            ParcelFileDescriptor.fromFd(fd).use { network.bindSocket(it.fileDescriptor) }
            MobileOperationResult(null)
        } catch (e: Exception) {
            MobileOperationResult("Could not bind the socket to $linkId: ${e.message}")
        }
    }

    // ---- capabilities and support ----------------------------------------

    private val hasWifiHardware: Boolean
        get() = wifi != null && appContext.packageManager.hasSystemFeature(PackageManager.FEATURE_WIFI)

    private val supportsP2p: Boolean
        get() = isWifiDirectP2pSupported(appContext)

    /**
     * Whether this phone can host a Wi-Fi Direct group on the 5 GHz band.
     * Needs Wi-Fi Direct and a 5 GHz radio; whether the band can actually be
     * used right now is only known when the group is created.
     */
    private val supportsFastNetwork: Boolean
        get() = hasWifiHardware && p2p != null &&
                appContext.packageManager.hasSystemFeature(PackageManager.FEATURE_WIFI_DIRECT) &&
                wifi?.is5GHzBandSupported() == true

    override fun capabilities(): MobileProviderCapabilities = MobileProviderCapabilities(
        reportsMetrics = true,
        canEnableWifi = hasWifiHardware,
        canHostHotspot = hasWifiHardware,
        canHostWifiDirectGroup = supportsFastNetwork,
        canJoinNetwork = hasWifiHardware,
        canWifiDirectP2p = supportsP2p,
    )

    /** Whether the Wi-Fi radio is on. Cheap: the core asks every second. */
    override fun wifiRadioState(): MobileWifiRadio = when {
        !hasWifiHardware -> MobileWifiRadio.UNAVAILABLE
        wifi?.isWifiEnabled == true -> MobileWifiRadio.ON
        else -> MobileWifiRadio.OFF
    }

    private fun missingHotspotPermissions(): List<String> =
        ClipxPermissions.missingNearby(appContext)

    private fun support(
        status: MobileSupportStatus,
        permission: Boolean = false,
        interaction: Boolean = false,
        limited: Boolean = false,
        detail: String? = null,
    ) = MobileActivationSupport(status, permission, interaction, limited, detail)

    override fun activationSupport(request: MobileActivationRequest): MobileActivationSupport {
        val wm = wifi
        return when (request) {
            is MobileActivationRequest.EnableWifi -> when {
                !hasWifiHardware -> support(
                    MobileSupportStatus.UNSUPPORTED,
                    detail = "This device has no Wi-Fi."
                )

                wm != null && wm.isWifiEnabled ->
                    support(MobileSupportStatus.SUPPORTED, limited = true, detail = WIFI_LIMIT)

                else -> support(
                    MobileSupportStatus.SUPPORTED,
                    interaction = true,
                    limited = true,
                    detail = "Android asks you to turn Wi-Fi on. $WIFI_LIMIT",
                )
            }

            is MobileActivationRequest.StartHotspot -> when {
                !hasWifiHardware -> support(
                    MobileSupportStatus.UNSUPPORTED,
                    detail = "This device has no Wi-Fi."
                )

                Build.VERSION.SDK_INT < 33 && !locationEnabled() -> support(
                    MobileSupportStatus.TEMPORARILY_UNAVAILABLE,
                    detail = "Turn on Location in Android settings. Android 12 and older need it to start a hotspot.",
                )

                else -> support(
                    MobileSupportStatus.SUPPORTED,
                    permission = missingHotspotPermissions().isNotEmpty(),
                    limited = true,
                    detail = "Local-only hotspot: it has no Internet sharing, and Android chooses the name and " +
                            "password. It may be refused while this device is connected to some Wi-Fi networks.",
                )
            }

            is MobileActivationRequest.StartWifiDirectGroup -> when {
                !supportsFastNetwork -> support(
                    MobileSupportStatus.UNSUPPORTED,
                    detail = "This phone cannot create a 5 GHz network."
                )

                wm == null || !wm.isWifiEnabled -> support(
                    MobileSupportStatus.TEMPORARILY_UNAVAILABLE,
                    detail = "Wi-Fi is off. Turn it on first.",
                )

                Build.VERSION.SDK_INT < 33 && !locationEnabled() -> support(
                    MobileSupportStatus.TEMPORARILY_UNAVAILABLE,
                    detail = "Turn on Location in Android settings. Android 12 and older need it to create a network.",
                )

                else -> support(
                    MobileSupportStatus.SUPPORTED,
                    permission = missingHotspotPermissions().isNotEmpty(),
                    limited = true,
                    detail = FAST_NETWORK_LIMIT,
                )
            }

            is MobileActivationRequest.JoinNetwork -> when {
                !hasWifiHardware -> support(
                    MobileSupportStatus.UNSUPPORTED,
                    detail = "This device has no Wi-Fi."
                )

                wm == null || !wm.isWifiEnabled -> support(
                    MobileSupportStatus.TEMPORARILY_UNAVAILABLE,
                    detail = "Wi-Fi is off. Turn it on first.",
                )

                else -> support(
                    MobileSupportStatus.SUPPORTED,
                    interaction = true,
                    limited = true,
                    detail = joinNotice(),
                )
            }

            is MobileActivationRequest.StartWifiDirectDiscovery -> when {
                !supportsP2p -> support(
                    MobileSupportStatus.UNSUPPORTED,
                    detail = "This phone has no Wi-Fi Direct."
                )

                !P2pPrefs.isEnabled(appContext) -> support(
                    MobileSupportStatus.TEMPORARILY_UNAVAILABLE,
                    detail = "Wi-Fi Direct P2P is turned off in Clipx settings.",
                )

                wm == null || !wm.isWifiEnabled -> support(
                    MobileSupportStatus.TEMPORARILY_UNAVAILABLE,
                    detail = "Wi-Fi is off. Turn it on first.",
                )

                Build.VERSION.SDK_INT < 33 && !locationEnabled() -> support(
                    MobileSupportStatus.TEMPORARILY_UNAVAILABLE,
                    detail = "Turn on Location in Android settings. Android 12 and older need it to find devices.",
                )

                p2pFingerprint == null -> support(
                    MobileSupportStatus.TEMPORARILY_UNAVAILABLE,
                    detail = "Clipx is still starting.",
                )

                active.values.any { it is Active.FastGroup || it is Active.Hotspot } -> support(
                    MobileSupportStatus.TEMPORARILY_UNAVAILABLE,
                    detail = "Stop sharing your network to use Wi-Fi Direct P2P.",
                )

                else -> support(
                    MobileSupportStatus.SUPPORTED,
                    permission = missingHotspotPermissions().isNotEmpty(),
                )
            }

            else -> support(
                MobileSupportStatus.UNSUPPORTED,
                detail = "Clipx connects to the devices it finds by itself.",
            )
        }
    }

    private fun locationEnabled(): Boolean =
        appContext.getSystemService(LocationManager::class.java)?.isLocationEnabled == true

    // ---- activation ------------------------------------------------------

    override fun activate(request: MobileActivationRequest, completion: ActivationCompletion) {
        ClipxLog.d("Network", "step activate")
        scope.launch {
            val result = try {
                withTimeout(ACTIVATION_TIMEOUT_MS.milliseconds) {
                    val support = activationSupport(request)
                    when (support.status) {
                        MobileSupportStatus.UNSUPPORTED ->
                            failure(MobileActivationFailure.UNSUPPORTED, support.detail)

                        MobileSupportStatus.TEMPORARILY_UNAVAILABLE ->
                            failure(MobileActivationFailure.UNAVAILABLE, support.detail)

                        MobileSupportStatus.SUPPORTED -> when (request) {
                            is MobileActivationRequest.EnableWifi -> exclusive { enableWifi() }
                            is MobileActivationRequest.StartHotspot -> exclusive { startHotspot() }
                            is MobileActivationRequest.StartWifiDirectGroup ->
                                exclusive { startFastGroup() }

                            is MobileActivationRequest.JoinNetwork ->
                                exclusive {
                                    joinNetwork(
                                        request.ssid,
                                        request.passphrase,
                                        request.band
                                    )
                                }

                            is MobileActivationRequest.StartWifiDirectDiscovery ->
                                startP2p()

                            else -> failure(
                                MobileActivationFailure.UNSUPPORTED,
                                "Not supported on Android."
                            )
                        }
                    }
                }
            } catch (_: TimeoutCancellationException) {
                failure(MobileActivationFailure.TIMED_OUT, "Nothing happened in time.")
            } catch (e: CancellationException) {
                completion.complete(
                    failure(
                        MobileActivationFailure.UNAVAILABLE,
                        "Clipx is shutting down."
                    )
                )
                throw e
            } catch (e: Exception) {
                failure(MobileActivationFailure.FAILED, e.message)
            }
            completion.complete(result)
        }
    }

    private suspend fun exclusive(
        block: suspend () -> MobileActivationResult,
    ): MobileActivationResult {
        if (!establishLock.tryLock()) {
            return failure(
                MobileActivationFailure.UNAVAILABLE,
                "Another network request is still waiting for you.",
            )
        }
        try {
            return block()
        } finally {
            establishLock.unlock()
        }
    }

    private fun failure(reason: MobileActivationFailure, message: String?) =
        MobileActivationResult.Failure(reason, message.orEmpty())
            .also { ClipxLog.w("Network", "activation failed: $reason $message") }

    private fun newHandle(kind: String) = "$kind:${handleCounter.incrementAndGet()}"

    /** Asks the user to turn Wi-Fi on through the system panel, then checks what really happened. */
    private suspend fun enableWifi(): MobileActivationResult {
        ClipxLog.d("Network", "step enableWifi")
        val wm =
            wifi ?: return failure(MobileActivationFailure.UNSUPPORTED, "This device has no Wi-Fi.")
        if (wm.isWifiEnabled) {
            return MobileActivationResult.Success(
                "wifi-already-on",
                changedSystem = false,
                credentials = null
            )
        }
        when (val r = NetworkUserActionBroker.request(appContext, UserAction.EnableWifi)) {
            is UserActionResult.Unavailable -> return failure(
                MobileActivationFailure.UNAVAILABLE,
                r.message
            )

            is UserActionResult.Denied -> return failure(
                MobileActivationFailure.USER_DECLINED,
                r.message
            )

            UserActionResult.Completed -> Unit
        }
        // The radio can take a moment to switch after the panel closes.
        repeat(20) {
            if (wm.isWifiEnabled) {
                val handle = newHandle("wifi")
                active[handle] = Active.WifiEnabled
                notify(MobileNetworkChange.STATE_CHANGED)
                return MobileActivationResult.Success(
                    handle,
                    changedSystem = true,
                    credentials = null
                )
            }
            delay(250.milliseconds)
        }
        return failure(MobileActivationFailure.USER_DECLINED, "Wi-Fi is still off.")
    }

    private suspend fun startHotspot(): MobileActivationResult {
        ClipxLog.d("Network", "step startHotspot")
        val wm =
            wifi ?: return failure(MobileActivationFailure.UNSUPPORTED, "This device has no Wi-Fi.")
        // Already running from an earlier request: hand back its credentials.
        active.entries.firstOrNull { it.value is Active.Hotspot }?.let { (handle, a) ->
            return MobileActivationResult.Success(
                handle,
                changedSystem = false,
                credentials = (a as Active.Hotspot).credentials
            )
        }
        ensureNetworkPermission("start a hotspot")?.let { return it }
        val reservation = try {
            startLocalOnlyHotspot(wm)
        } catch (e: HotspotStartException) {
            return failure(MobileActivationFailure.FAILED, describeHotspotFailure(e.reason))
        } catch (e: SecurityException) {
            return failure(MobileActivationFailure.PERMISSION_DENIED, e.message)
        }
        val credentials = credentialsOf(reservation)
        if (credentials == null) {
            reservation.close()
            return failure(
                MobileActivationFailure.FAILED,
                "Android did not report the hotspot's name and password."
            )
        }
        val handle = newHandle("hotspot")
        active[handle] = Active.Hotspot(reservation, credentials)
        announceInterfaceChange()
        return MobileActivationResult.Success(
            handle,
            changedSystem = true,
            credentials = credentials
        )
    }

    /**
     * Asks for the permission that creating a network needs, if it is not
     * granted yet. Returns the failure to report, or null once it is granted.
     */
    private suspend fun ensureNetworkPermission(what: String): MobileActivationResult.Failure? {
        ClipxLog.d("Network", "step ensureNetworkPermission")
        val missing = missingHotspotPermissions()
        if (missing.isEmpty()) return null
        when (val r =
            NetworkUserActionBroker.request(appContext, UserAction.Permissions(missing))) {
            is UserActionResult.Unavailable ->
                return MobileActivationResult.Failure(
                    MobileActivationFailure.UNAVAILABLE,
                    r.message
                )

            is UserActionResult.Denied ->
                return MobileActivationResult.Failure(
                    MobileActivationFailure.PERMISSION_DENIED,
                    r.message
                )

            UserActionResult.Completed -> Unit
        }
        if (missingHotspotPermissions().isNotEmpty()) {
            return MobileActivationResult.Failure(
                MobileActivationFailure.PERMISSION_DENIED,
                "The permission is needed to $what."
            )
        }
        return null
    }

    private suspend fun startP2p(): MobileActivationResult {
        ClipxLog.d("Network", "step startP2p")
        ensureNetworkPermission("find nearby devices")?.let { return it }
        val handle = p2pFingerprint?.let { direct?.start(it) }
            ?: return failure(
                MobileActivationFailure.FAILED,
                "Android could not start looking for devices. Try again."
            )
        return MobileActivationResult.Success(handle, changedSystem = true, credentials = null)
    }

    override fun activationAlive(handle: String): Boolean? =
        if (handle.startsWith(WifiDirectP2p.HANDLE_PREFIX)) direct?.isAlive(handle) == true
        else null

    override fun disconnectWifiDirect(completion: DisconnectCompletion) {
        ClipxLog.d("Network", "step disconnectWifiDirect")
        val p2pDirect = direct
        if (p2pDirect == null) {
            completion.complete(MobileOperationResult(null))
            return
        }
        p2pDirect.disconnect { error -> completion.complete(MobileOperationResult(error)) }
    }

    private class HotspotStartException(val reason: Int) : Exception()

    // ---- the fast (5 GHz) network ---------------------------------------

    /**
     * Creates a Wi-Fi Direct group on the 5 GHz band. To other devices it is
     * an ordinary password-protected Wi-Fi network, so the same QR code flow
     * joins it. Unlike the local-only hotspot, the band is ours to choose,
     * which is what makes it faster than a hotspot stuck on the router's
     * 2.4 GHz channel.
     */
    private suspend fun startFastGroup(): MobileActivationResult {
        ClipxLog.d("Network", "step startFastGroup")
        val manager = p2p
            ?: return failure(
                MobileActivationFailure.UNSUPPORTED,
                "This phone has no Wi-Fi Direct."
            )
        active.entries.firstOrNull { it.value is Active.FastGroup }?.let { (handle, a) ->
            return MobileActivationResult.Success(
                handle,
                changedSystem = false,
                credentials = (a as Active.FastGroup).credentials
            )
        }
        ensureNetworkPermission("create a network")?.let { return it }

        val channel = manager.initialize(appContext, Looper.getMainLooper(), null)
            ?: return failure(
                MobileActivationFailure.UNAVAILABLE,
                "Wi-Fi Direct is not available right now."
            )
        val passphrase = randomToken(FAST_PASSPHRASE_LENGTH)
        val config = try {
            WifiP2pConfig.Builder()
                .setNetworkName(FAST_NETWORK_PREFIX + randomToken(4).lowercase())
                .setPassphrase(passphrase)
                .enablePersistentMode(false)
                .setGroupOperatingBand(WifiP2pConfig.GROUP_OWNER_BAND_5GHZ)
                .build()
        } catch (_: IllegalArgumentException) {
            runCatching { channel.close() }
            return failure(MobileActivationFailure.FAILED, "Android rejected the network settings.")
        }

        var reason = p2pCreateGroup(manager, channel, config)
        if (reason == WifiP2pManager.BUSY) {
            // Only a group Clipx made may be removed to make room.
            val existing = p2pGroupInfo(manager, channel)?.networkName
            if (existing != null) {
                if (!existing.startsWith(FAST_NETWORK_PREFIX) &&
                    existing != P2pPrefs.ownedGroup(appContext)
                ) {
                    runCatching { channel.close() }
                    return failure(
                        MobileActivationFailure.UNAVAILABLE,
                        "Another Wi-Fi Direct connection is active. Disconnect it in Android settings, then try again.",
                    )
                }
                p2pRemoveGroup(manager, channel)
            } else {
                delay(GROUP_SETTLE_MS.milliseconds)
            }
            reason = p2pCreateGroup(manager, channel, config)
        }
        if (reason != null) {
            runCatching { channel.close() }
            return failure(MobileActivationFailure.FAILED, describeFastGroupFailure(reason))
        }

        val group = awaitGroupOwner(manager, channel)
        if (group == null) {
            p2pRemoveGroup(manager, channel)
            runCatching { channel.close() }
            return failure(
                MobileActivationFailure.TIMED_OUT,
                "The 5 GHz network did not start in time. Try again, or use the regular network."
            )
        }
        // The group was created on the 5 GHz band, so that is what joiners get.
        val credentials = MobileJoinCredentials(
            group.networkName.orEmpty(),
            group.passphrase ?: passphrase,
            MobileWifiBand.GHZ5,
        )
        val handle = newHandle("fast")
        active[handle] = Active.FastGroup(channel, credentials)
        announceInterfaceChange()
        return MobileActivationResult.Success(
            handle,
            changedSystem = true,
            credentials = credentials
        )
    }

    /** Null when Android accepted the request, otherwise its failure reason. */
    private suspend fun p2pCreateGroup(
        manager: WifiP2pManager,
        channel: WifiP2pManager.Channel,
        config: WifiP2pConfig,
    ): Int? = suspendCancellableCoroutine { cont ->
        val listener = object : WifiP2pManager.ActionListener {
            override fun onSuccess() {
                ClipxLog.d("Network", "p2pCreateGroup accepted")
                if (cont.isActive) cont.resume(null)
            }

            override fun onFailure(reason: Int) {
                ClipxLog.w("Network", "p2pCreateGroup failed: reason=$reason")
                if (cont.isActive) cont.resume(reason)
            }
        }
        try {
            manager.createGroup(channel, config, listener)
        } catch (e: SecurityException) {
            ClipxLog.w(TAG, "creating the 5 GHz group was refused", e)
            if (cont.isActive) cont.resume(WifiP2pManager.ERROR)
        }
    }

    private suspend fun p2pRemoveGroup(
        manager: WifiP2pManager,
        channel: WifiP2pManager.Channel,
    ) {
        ClipxLog.d("Network", "step p2pRemoveGroup")
        suspendCancellableCoroutine<Unit> { cont ->
            val listener = object : WifiP2pManager.ActionListener {
                override fun onSuccess() {
                    if (cont.isActive) cont.resume(Unit)
                }

                override fun onFailure(reason: Int) {
                    if (cont.isActive) cont.resume(Unit)
                }
            }
            try {
                manager.removeGroup(channel, listener)
            } catch (_: SecurityException) {
                if (cont.isActive) cont.resume(Unit)
            }
        }
        delay(GROUP_SETTLE_MS.milliseconds)
    }

    /** Waits until Android reports the group with this phone as its owner. */
    private suspend fun awaitGroupOwner(
        manager: WifiP2pManager,
        channel: WifiP2pManager.Channel,
    ): WifiP2pGroup? {
        repeat(GROUP_INFO_ATTEMPTS) {
            val group = p2pGroupInfo(manager, channel)
            if (group != null && group.isGroupOwner && !group.networkName.isNullOrEmpty()) {
                return group
            }
            delay(GROUP_INFO_INTERVAL_MS.milliseconds)
        }
        return null
    }

    private suspend fun p2pGroupInfo(
        manager: WifiP2pManager,
        channel: WifiP2pManager.Channel,
    ): WifiP2pGroup? = suspendCancellableCoroutine { cont ->
        try {
            manager.requestGroupInfo(channel) { g -> if (cont.isActive) cont.resume(g) }
        } catch (_: SecurityException) {
            if (cont.isActive) cont.resume(null)
        }
    }

    private fun randomToken(length: Int): String {
        val random = SecureRandom()
        return buildString {
            repeat(length) { append(TOKEN_ALPHABET[random.nextInt(TOKEN_ALPHABET.length)]) }
        }
    }

    private suspend fun startLocalOnlyHotspot(wm: WifiManager): WifiManager.LocalOnlyHotspotReservation =
        suspendCancellableCoroutine { cont ->
            try {
                wm.startLocalOnlyHotspot(
                    object : WifiManager.LocalOnlyHotspotCallback() {
                        override fun onStarted(reservation: WifiManager.LocalOnlyHotspotReservation) {
                            // If the request was already abandoned, do not leak the hotspot.
                            if (cont.isActive) cont.resume(reservation) else reservation.close()
                        }

                        override fun onFailed(reason: Int) {
                            if (cont.isActive) cont.resumeWithException(HotspotStartException(reason))
                        }

                        override fun onStopped() {
                            announceInterfaceChange()
                        }
                    },
                    mainHandler,
                )
            } catch (e: Exception) {
                if (cont.isActive) cont.resumeWithException(e)
            }
        }

    @Suppress("DEPRECATION")
    private fun credentialsOf(r: WifiManager.LocalOnlyHotspotReservation): MobileJoinCredentials? {
        val ssid: String?
        val pass: String?
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val config = r.softApConfiguration
            ssid = config.ssid
            pass = config.passphrase
        } else {
            val config = r.wifiConfiguration
            ssid = config?.SSID
            pass = config?.preSharedKey
        }
        if (ssid.isNullOrBlank() || pass.isNullOrBlank()) return null
        // A local-only hotspot does not report its band, so none is claimed.
        return MobileJoinCredentials(unquote(ssid), unquote(pass), null)
    }

    private suspend fun joinNetwork(
        ssid: String,
        passphrase: String,
        band: MobileWifiBand?,
    ): MobileActivationResult {
        ClipxLog.d("Network", "step joinNetwork")
        // The band is carried for diagnosis only. Android's Wi-Fi service
        // refuses any join request that names a band ("Requesting specific
        // frequency bands is not yet supported"), so it must not be set here.
        val specifier = try {
            WifiNetworkSpecifier.Builder()
                .setSsid(ssid)
                .setWpa2Passphrase(passphrase)
                .build()
        } catch (_: IllegalArgumentException) {
            return failure(
                MobileActivationFailure.FAILED,
                "The network name or password is not valid for WPA2."
            )
        }
        // Local-only: no Internet capability, so Android does not treat it as the default network.
        val request = NetworkRequest.Builder()
            .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
            .removeCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
            .setNetworkSpecifier(specifier)
            .build()

        // A join we made earlier may still be holding its request. Android
        // allows one at a time, and a stale one can make the next fail at once.
        releaseStaleJoins()

        var started = SystemClock.elapsedRealtime()
        var (joined, callback) = requestJoin(request)
        var elapsed = SystemClock.elapsedRealtime() - started
        if (joined == null && elapsed < QUICK_REFUSAL_MS) {
            // Failing this fast means Android refused to start the join: no
            // prompt was shown, so the user declined nothing. Try once more
            // after letting go of the failed request.
            runCatching { connectivity.unregisterNetworkCallback(callback) }
            delay(500.milliseconds)
            started = SystemClock.elapsedRealtime()
            val retry = requestJoin(request)
            joined = retry.first
            callback = retry.second
            elapsed = SystemClock.elapsedRealtime() - started
        }
        if (joined == null) {
            runCatching { connectivity.unregisterNetworkCallback(callback) }
            ClipxLog.w(TAG, "join: no network after $elapsed ms (host band=$band)")
            return if (elapsed < QUICK_REFUSAL_MS) {
                failure(
                    MobileActivationFailure.FAILED,
                    "Android refused to start joining. Keep Clipx open on the screen and try again."
                )
            } else {
                failure(MobileActivationFailure.USER_DECLINED, joinFailureMessage())
            }
        }
        val handle = newHandle("join")
        active[handle] = Active.Join(callback)
        return MobileActivationResult.Success(handle, changedSystem = true, credentials = null)
    }

    /** Asks Android for the network. Returns the network (null if none) and the callback to release. */
    private suspend fun requestJoin(
        request: NetworkRequest,
    ): Pair<Network?, ConnectivityManager.NetworkCallback> {
        ClipxLog.d("Network", "step requestJoin")
        var callbackRef: ConnectivityManager.NetworkCallback? = null
        val network: Network? = suspendCancellableCoroutine { cont ->
            val callback = object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) {
                    networks.putIfAbsent(network, 0)
                    notify(MobileNetworkChange.WIFI_CONNECTED)
                    if (cont.isActive) cont.resume(network)
                }

                override fun onUnavailable() {
                    if (cont.isActive) cont.resume(null)
                }

                override fun onLost(network: Network) {
                    networks.remove(network)
                    notify(MobileNetworkChange.WIFI_DISCONNECTED)
                }
            }
            callbackRef = callback
            cont.invokeOnCancellation {
                runCatching { connectivity.unregisterNetworkCallback(callback) }
            }
            try {
                connectivity.requestNetwork(request, callback, mainHandler, JOIN_TIMEOUT_MS)
            } catch (e: Exception) {
                if (cont.isActive) cont.resumeWithException(e)
            }
        }
        return network to callbackRef!!
    }

    /** Lets go of earlier join requests. Their handles stay valid and release safely later. */
    private fun releaseStaleJoins() {
        ClipxLog.d("Network", "step releaseStaleJoins")
        active.values.filterIsInstance<Active.Join>().forEach {
            runCatching { connectivity.unregisterNetworkCallback(it.callback) }
        }
    }

    private fun announceInterfaceChange() {
        notify(MobileNetworkChange.OTHER)
        // The interface gets its address a moment after Android reports the change.
        mainHandler.postDelayed({ notify(MobileNetworkChange.OTHER) }, 1500)
    }

    // ---- deactivation ----------------------------------------------------

    override fun deactivate(handle: String): MobileOperationResult =
        if (handle.startsWith(WifiDirectP2p.HANDLE_PREFIX)) {
            direct?.stop(handle)
            MobileOperationResult(null)
        } else if (release(handle)) MobileOperationResult(null)
        else MobileOperationResult("Unknown activation $handle.")

    /** Returns false if the handle is unknown. */
    private fun release(handle: String): Boolean {
        ClipxLog.d("Network", "step release")
        val entry = active.remove(handle) ?: return false
        when (entry) {
            // Android does not let apps turn Wi-Fi off, and it is a setting
            // the user now owns, so it is deliberately left on.
            Active.WifiEnabled -> ClipxLog.d(TAG, "Wi-Fi was enabled by the user; leaving it on")
            is Active.Hotspot -> {
                runCatching { entry.reservation.close() }
                announceInterfaceChange()
            }

            is Active.Join -> runCatching { connectivity.unregisterNetworkCallback(entry.callback) }
            is Active.FastGroup -> {
                // The channel is closed only once Android has taken the group down.
                val manager = p2p
                if (manager == null) {
                    runCatching { entry.channel.close() }
                } else {
                    val closeChannel = object : WifiP2pManager.ActionListener {
                        override fun onSuccess() {
                            runCatching { entry.channel.close() }
                        }

                        override fun onFailure(reason: Int) {
                            runCatching { entry.channel.close() }
                        }
                    }
                    runCatching {
                        // Ours may already be gone and another group in its place.
                        manager.requestGroupInfo(entry.channel) { current ->
                            if (current?.networkName == entry.credentials.ssid) {
                                runCatching { manager.removeGroup(entry.channel, closeChannel) }
                                    .onFailure { runCatching { entry.channel.close() } }
                            } else {
                                runCatching { entry.channel.close() }
                            }
                        }
                    }.onFailure { runCatching { entry.channel.close() } }
                }
                announceInterfaceChange()
            }
        }
        return true
    }

    private companion object {
        const val TAG = "ClipxNetwork"
        const val POLL_MS = 3_000L
        const val ACTIVATION_TIMEOUT_MS = 90_000L
        const val JOIN_TIMEOUT_MS = 60_000
        const val QUICK_REFUSAL_MS = 2_000L
        const val FAST_NETWORK_PREFIX = "DIRECT-cx-"
        const val FAST_PASSPHRASE_LENGTH = 12
        const val TOKEN_ALPHABET = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghjkmnpqrstuvwxyz23456789"
        const val GROUP_INFO_ATTEMPTS = 40
        const val GROUP_INFO_INTERVAL_MS = 250L
        const val GROUP_SETTLE_MS = 400L
        const val FAST_NETWORK_LIMIT =
            "5 GHz network: much faster than a hotspot, but the other device needs 5 GHz Wi-Fi. " +
                    "Some phones turn off their router Wi-Fi while it runs."
        const val WIFI_LIMIT =
            "Clipx can turn Wi-Fi on only with your approval and cannot turn it off again."
    }
}
