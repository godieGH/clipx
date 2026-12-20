package com.godiegh.clipx

import android.Manifest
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
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.ParcelFileDescriptor
import android.util.Log
import com.godiegh.clipx.ffi.ActivationCompletion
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
 *    WifiNetworkSpecifier. The connection is private to ClipX.
 *  - Wi-Fi Direct (group, discovery, connect, accept): not exposed here.
 *    It is still handled by the legacy [WifiDirectLink], which this class
 *    neither drives nor replaces.
 *
 * Every method is total: failures are returned as values, never thrown.
 */
@SuppressLint("MissingPermission")
class AndroidNetworkPlatform(context: Context) : NetworkPlatform {
    private val appContext = context.applicationContext
    private val connectivity = appContext.getSystemService(ConnectivityManager::class.java)
    private val wifi = appContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
    private val mainHandler = Handler(Looper.getMainLooper())
    private val scope = CoroutineScope(
        SupervisorJob() + Dispatchers.Default +
                CoroutineExceptionHandler { _, e ->
                    Log.e(
                        TAG,
                        "unhandled error in network provider",
                        e
                    )
                },
    )

    @Volatile
    private var sink: NetworkChangeSink? = null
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
    }

    // ---- lifecycle -------------------------------------------------------

    override fun attach(sink: NetworkChangeSink) {
        this.sink = sink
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
            Log.w(TAG, "network callback not registered; relying on polling", e)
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
        pollJob?.cancel()
        pollJob = null
        defaultCallback?.let { runCatching { connectivity.unregisterNetworkCallback(it) } }
        defaultCallback = null
        // The core normally undid these already; release leftovers anyway.
        for (handle in active.keys.toList()) release(handle)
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
        return MobileNetworkLink(name, name, kind, role, state, addresses, metrics)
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

    override fun capabilities(): MobileProviderCapabilities = MobileProviderCapabilities(
        reportsMetrics = true,
        canEnableWifi = hasWifiHardware,
        canHostHotspot = hasWifiHardware,
        canHostWifiDirectGroup = false,
        canJoinNetwork = hasWifiHardware,
        canWifiDirectP2p = false,
    )

    /** Whether the Wi-Fi radio is on. Cheap: the core asks every second. */
    override fun wifiRadioState(): MobileWifiRadio = when {
        !hasWifiHardware -> MobileWifiRadio.UNAVAILABLE
        wifi?.isWifiEnabled == true -> MobileWifiRadio.ON
        else -> MobileWifiRadio.OFF
    }

    private fun hotspotPermissions(): List<String> =
        if (Build.VERSION.SDK_INT >= 33) listOf(Manifest.permission.NEARBY_WIFI_DEVICES)
        else listOf(Manifest.permission.ACCESS_FINE_LOCATION)

    private fun missingHotspotPermissions(): List<String> = hotspotPermissions().filter {
        appContext.checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED
    }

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
                    detail = "Android asks you to approve the connection. The connection belongs to ClipX " +
                            "and ends when ClipX releases it; it supports WPA2 passwords only.",
                )
            }

            else -> support(
                MobileSupportStatus.UNSUPPORTED,
                detail = "Wi-Fi Direct is still handled by ClipX's legacy Wi-Fi Direct link on Android " +
                        "and is not available through the network provider yet.",
            )
        }
    }

    private fun locationEnabled(): Boolean =
        appContext.getSystemService(LocationManager::class.java)?.isLocationEnabled == true

    // ---- activation ------------------------------------------------------

    override fun activate(request: MobileActivationRequest, completion: ActivationCompletion) {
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
                            is MobileActivationRequest.JoinNetwork ->
                                exclusive { joinNetwork(request.ssid, request.passphrase) }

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
                        "ClipX is shutting down."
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

    private fun newHandle(kind: String) = "$kind:${handleCounter.incrementAndGet()}"

    /** Asks the user to turn Wi-Fi on through the system panel, then checks what really happened. */
    private suspend fun enableWifi(): MobileActivationResult {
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
        val missing = missingHotspotPermissions()
        if (missing.isNotEmpty()) {
            when (val r =
                NetworkUserActionBroker.request(appContext, UserAction.Permissions(missing))) {
                is UserActionResult.Unavailable -> return failure(
                    MobileActivationFailure.UNAVAILABLE,
                    r.message
                )

                is UserActionResult.Denied -> return failure(
                    MobileActivationFailure.PERMISSION_DENIED,
                    r.message
                )

                UserActionResult.Completed -> Unit
            }
            if (missingHotspotPermissions().isNotEmpty()) {
                return failure(
                    MobileActivationFailure.PERMISSION_DENIED,
                    "The permission is needed to start a hotspot."
                )
            }
        }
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

    private class HotspotStartException(val reason: Int) : Exception()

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
        return MobileJoinCredentials(unquote(ssid), unquote(pass))
    }

    private suspend fun joinNetwork(ssid: String, passphrase: String): MobileActivationResult {
        val specifier = try {
            WifiNetworkSpecifier.Builder().setSsid(ssid).setWpa2Passphrase(passphrase).build()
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

        var callbackRef: ConnectivityManager.NetworkCallback? = null
        val joined: Network? = suspendCancellableCoroutine { cont ->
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
                runCatching {
                    connectivity.unregisterNetworkCallback(
                        callback
                    )
                }
            }
            try {
                connectivity.requestNetwork(request, callback, mainHandler, JOIN_TIMEOUT_MS)
            } catch (e: Exception) {
                if (cont.isActive) cont.resumeWithException(e)
            }
        }
        val callback = callbackRef!!
        if (joined == null) {
            runCatching { connectivity.unregisterNetworkCallback(callback) }
            return failure(
                MobileActivationFailure.USER_DECLINED,
                "The network was not joined. It was declined, out of range, or the password was wrong.",
            )
        }
        val handle = newHandle("join")
        active[handle] = Active.Join(callback)
        return MobileActivationResult.Success(handle, changedSystem = true, credentials = null)
    }

    private fun announceInterfaceChange() {
        notify(MobileNetworkChange.OTHER)
        // The interface gets its address a moment after Android reports the change.
        mainHandler.postDelayed({ notify(MobileNetworkChange.OTHER) }, 1500)
    }

    // ---- deactivation ----------------------------------------------------

    override fun deactivate(handle: String): MobileOperationResult =
        if (release(handle)) MobileOperationResult(null)
        else MobileOperationResult("Unknown activation $handle.")

    /** Returns false if the handle is unknown. */
    private fun release(handle: String): Boolean {
        val entry = active.remove(handle) ?: return false
        when (entry) {
            // Android does not let apps turn Wi-Fi off, and it is a setting
            // the user now owns, so it is deliberately left on.
            Active.WifiEnabled -> Log.d(TAG, "Wi-Fi was enabled by the user; leaving it on")
            is Active.Hotspot -> {
                runCatching { entry.reservation.close() }
                announceInterfaceChange()
            }

            is Active.Join -> runCatching { connectivity.unregisterNetworkCallback(entry.callback) }
        }
        return true
    }

    private companion object {
        const val TAG = "ClipxNetwork"
        const val POLL_MS = 3_000L
        const val ACTIVATION_TIMEOUT_MS = 90_000L
        const val JOIN_TIMEOUT_MS = 60_000
        const val WIFI_LIMIT =
            "ClipX can turn Wi-Fi on only with your approval and cannot turn it off again."
    }
}
