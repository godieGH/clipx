package com.godiegh.clipx

import android.Manifest
import android.annotation.SuppressLint
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.net.wifi.WifiManager
import android.net.wifi.WpsInfo
import android.net.wifi.p2p.WifiP2pConfig
import android.net.wifi.p2p.WifiP2pDevice
import android.net.wifi.p2p.WifiP2pGroup
import android.net.wifi.p2p.WifiP2pManager
import android.net.wifi.p2p.nsd.WifiP2pDnsSdServiceInfo
import android.net.wifi.p2p.nsd.WifiP2pDnsSdServiceRequest
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import androidx.core.content.edit
import com.godiegh.clipx.ffi.MobileNetworkRole
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import java.net.Inet4Address
import java.net.NetworkInterface
import kotlin.coroutines.resume

/** The user's "Wi-Fi Direct" switch. On unless turned off. */
object P2pPrefs {
    private const val PREFS = "clipx_p2p"
    private const val KEY_ENABLED = "enabled"
    private const val KEY_GROUP = "group"

    private fun prefs(context: Context) =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun isEnabled(context: Context): Boolean = prefs(context).getBoolean(KEY_ENABLED, true)

    fun setEnabled(context: Context, enabled: Boolean) {
        ClipxLog.i("Settings", "setEnabled enabled=$enabled")
        prefs(context).edit { putBoolean(KEY_ENABLED, enabled) }
    }

    /** Name of the group Clipx formed, kept because a group can outlive the process. */
    internal fun ownedGroup(context: Context): String? = prefs(context).getString(KEY_GROUP, null)

    internal fun setOwnedGroup(context: Context, name: String?) {
        prefs(context).edit { putString(KEY_GROUP, name) }
    }
}

/**
 * Where a Wi-Fi Direct P2P connection stands. Searching is reported separately
 * (the core's `p2pActive`), and a discovered raw peer is never a state.
 * CONNECTING is negotiation, SETTING_UP is a formed group without a usable
 * address yet, and CONNECTED is a usable link.
 */
enum class P2pPhase { IDLE, CONNECTING, SETTING_UP, CONNECTED, DISCONNECTING }

/** What the nearby devices screen shows. Peers themselves come from core discovery. */
object P2pStatus {
    val phase = MutableStateFlow(P2pPhase.IDLE)

    /** Why the last connection attempt failed, in words for the user. */
    val error = MutableStateFlow<String?>(null)
}

/**
 * Android's side of real Wi-Fi Direct: finds other Clipx devices with DNS-SD
 * service discovery and connects to them without any network name or password.
 * Once the group exists it is an ordinary link, and core discovery and
 * transport run over it.
 *
 * Driven by [AndroidNetworkPlatform]. All state lives on the main thread; the
 * @Volatile fields are also read by core threads.
 */
@SuppressLint("MissingPermission")
internal class WifiDirectP2p(
    private val context: Context,
    private val manager: WifiP2pManager,
    private val onChanged: () -> Unit,
) {
    private val handler = Handler(Looper.getMainLooper())
    private val wifi = context.getSystemService(Context.WIFI_SERVICE) as? WifiManager
    private var channel: WifiP2pManager.Channel? = null
    private var multicastLock: WifiManager.MulticastLock? = null

    /** Handle of the running search, or null. */
    @Volatile
    private var liveHandle: String? = null
    private var sessions = 0
    private var serviceInfo: WifiP2pDnsSdServiceInfo? = null
    private var serviceRequest: WifiP2pDnsSdServiceRequest? = null
    private var ownFingerprint = ""

    @Volatile
    private var group: WifiP2pGroup? = null
    private var connecting = false
    private var disconnecting = false

    /** P2P addresses of devices that advertised the Clipx service. */
    private val clipxPeers = HashSet<String>()

    /** The device Clipx last asked to connect to, and until when that counts. */
    private var pendingTarget: String? = null
    private var pendingUntil = 0L

    /** A group that formed while Clipx was searching; ours once a member proves it. */
    private var candidateGroup: String? = null
    private var addressChecks = 0
    private val attempts = HashMap<String, Int>()

    private val receiver = object : BroadcastReceiver() {
        override fun onReceive(c: Context, intent: Intent) {
            when (intent.action) {
                WifiP2pManager.WIFI_P2P_STATE_CHANGED_ACTION -> {
                    val state = intent.getIntExtra(WifiP2pManager.EXTRA_WIFI_STATE, -1)
                    if (state == WifiP2pManager.WIFI_P2P_STATE_DISABLED) {
                        endSearch()
                        onGroup(null)
                    }
                }

                WifiP2pManager.WIFI_P2P_CONNECTION_CHANGED_ACTION -> refreshGroup()
            }
        }
    }

    private val connectTimeout = Runnable {
        if (!connecting) return@Runnable
        ClipxLog.w(TAG, "connection did not form in time")
        P2pStatus.error.value = CONNECT_FAILED
        cancelPending()
    }

    /** A group's address arrives shortly after the group does. */
    private val addressCheck = Runnable {
        addressChecks++
        publishPhase()
        onChanged()
    }

    private val rediscover = object : Runnable {
        override fun run() {
            if (liveHandle == null) return
            val ch = channel ?: return
            // Android ends discovery after a while. A client of a group cannot
            // add peers, and scanning would only slow its link down.
            if (!connecting && group?.isGroupOwner != false) {
                runCatching {
                    manager.discoverPeers(ch, logged("discoverPeers"))
                    manager.discoverServices(ch, logged("discoverServices"))
                }.onFailure { ClipxLog.w(TAG, "rediscovery refused", it) }
            }
            handler.postDelayed(this, REDISCOVER_MS)
        }
    }

    init {
        handler.post {
            openChannel()
            val filter = IntentFilter().apply {
                addAction(WifiP2pManager.WIFI_P2P_STATE_CHANGED_ACTION)
                addAction(WifiP2pManager.WIFI_P2P_CONNECTION_CHANGED_ACTION)
            }
            context.registerReceiver(receiver, filter)
            // Re-adopt, or leave if turned off, a group that outlived the process.
            refreshGroup()
        }
    }

    // ---- called from any thread ----

    fun isAlive(handle: String): Boolean = handle == liveHandle

    fun roleOf(interfaceName: String): MobileNetworkRole {
        val current = group ?: return MobileNetworkRole.UNKNOWN
        return when {
            current.`interface` != interfaceName -> MobileNetworkRole.UNKNOWN
            current.isGroupOwner -> MobileNetworkRole.WIFI_DIRECT_GROUP_OWNER
            else -> MobileNetworkRole.WIFI_DIRECT_CLIENT
        }
    }

    /**
     * False only when Android has told us there is no group on this interface.
     * Without the permission to ask, the interface is taken at its word.
     */
    fun hasGroup(interfaceName: String): Boolean {
        if (!canReadGroup()) return true
        val current = group ?: return false
        return current.`interface`.isNullOrEmpty() || current.`interface` == interfaceName
    }

    fun stop(handle: String) {
        ClipxLog.d("WifiDirect", "step stop")
        handler.post { if (handle == liveHandle) endSearch() }
    }

    /**
     * Ends the search and leaves the group, if Clipx formed it. [done] runs once
     * Android confirms the group is gone (null), or with why it is not.
     */
    fun disconnect(done: (String?) -> Unit) {
        ClipxLog.d("WifiDirect", "step disconnect")
        handler.post {
            endSearch()
            cancelPending()
            val ch = openChannel() ?: return@post done(DISCONNECT_FAILED)
            disconnecting = true
            publishPhase()
            val finish = { error: String? ->
                disconnecting = false
                publishPhase()
                done(error)
            }
            readGroup(ch, finish) { info ->
                onGroup(info)
                if (info == null || !isOwned(info)) {
                    finish(null)
                } else {
                    // A refusal can mean a removal is already under way, so the
                    // group itself decides the outcome, not this answer.
                    runCatching { manager.removeGroup(ch, logged("removeGroup")) }
                        .onFailure { ClipxLog.w(TAG, "removeGroup refused", it) }
                    awaitRemoval(ch, 0, finish)
                }
            }
        }
    }

    private fun awaitRemoval(ch: WifiP2pManager.Channel, tries: Int, finish: (String?) -> Unit) {
        handler.postDelayed({
            readGroup(ch, finish) { info ->
                if (info == null || !isOwned(info)) {
                    onGroup(info)
                    finish(null)
                } else if (tries >= REMOVAL_CHECKS) {
                    finish(DISCONNECT_FAILED)
                } else {
                    awaitRemoval(ch, tries + 1, finish)
                }
            }
        }, REMOVAL_CHECK_MS)
    }

    private fun readGroup(
        ch: WifiP2pManager.Channel,
        onRefused: (String?) -> Unit,
        onInfo: (WifiP2pGroup?) -> Unit,
    ) {
        runCatching { manager.requestGroupInfo(ch) { onInfo(it) } }
            .onFailure {
                ClipxLog.w(TAG, "group info not available", it)
                onRefused(DISCONNECT_FAILED)
            }
    }

    /** The provider is going away. A formed group is deliberately kept. */
    fun release() {
        ClipxLog.d("WifiDirect", "step release")
        handler.post {
            endSearch()
            runCatching { context.unregisterReceiver(receiver) }
            handler.removeCallbacks(addressCheck)
            releaseMulticast()
            runCatching { channel?.close() }
            channel = null
            group = null
            P2pStatus.phase.value = P2pPhase.IDLE
        }
    }

    // ---- search ----

    /** Returns the handle of the search, or null if Android refused to start it. */
    suspend fun start(fingerprint: String): String? = withContext(Dispatchers.Main) {
        ClipxLog.d("WifiDirect", "step start")
        liveHandle?.let { return@withContext it }
        val ch = openChannel() ?: return@withContext null
        val generation = ++sessions
        ownFingerprint = fingerprint
        attempts.clear()
        P2pStatus.error.value = null

        val info = WifiP2pDnsSdServiceInfo.newInstance(
            INSTANCE,
            SERVICE_TYPE,
            mapOf(KEY_FINGERPRINT to fingerprint),
        )
        val request = WifiP2pDnsSdServiceRequest.newInstance()
        serviceInfo = info
        serviceRequest = request
        manager.setDnsSdResponseListeners(
            ch,
            { _, _, _ -> },
            { domain, txt, device ->
                if (domain.contains(SERVICE_TYPE, ignoreCase = true)) {
                    txt[KEY_FINGERPRINT]?.let { onPeer(it, device) }
                }
            },
        )

        // Leftovers from an earlier process would be advertised twice.
        await { manager.clearLocalServices(ch, it) }
        await { manager.clearServiceRequests(ch, it) }
        val started = await { manager.addLocalService(ch, info, it) } &&
                await { manager.addServiceRequest(ch, request, it) } &&
                await { manager.discoverPeers(ch, it) } &&
                await { manager.discoverServices(ch, it) }

        if (!started || generation != sessions || !P2pPrefs.isEnabled(context)) {
            removeDiscovery()
            return@withContext null
        }
        val handle = HANDLE_PREFIX + generation
        liveHandle = handle
        handler.postDelayed(rediscover, REDISCOVER_MS)
        handle
    }

    private fun endSearch() {
        sessions++
        val wasRunning = liveHandle != null
        liveHandle = null
        handler.removeCallbacks(rediscover)
        removeDiscovery()
        // A connection still being negotiated is not an established group.
        if (wasRunning) cancelPending()
    }

    private fun removeDiscovery() {
        val ch = channel ?: return
        runCatching {
            serviceRequest?.let {
                manager.removeServiceRequest(
                    ch,
                    it,
                    logged("removeServiceRequest")
                )
            }
            serviceInfo?.let { manager.removeLocalService(ch, it, logged("removeLocalService")) }
            manager.stopPeerDiscovery(ch, logged("stopPeerDiscovery"))
        }.onFailure { ClipxLog.w(TAG, "could not stop discovery", it) }
        serviceRequest = null
        serviceInfo = null
    }

    // ---- connecting ----

    private fun onPeer(peerFingerprint: String, device: WifiP2pDevice) {
        ClipxLog.d("WifiDirect", "step onPeer")
        if (liveHandle == null || !P2pPrefs.isEnabled(context)) return
        val address = normalizeDeviceAddress(device.deviceAddress) ?: return
        if (peerFingerprint != ownFingerprint) clipxPeers.add(address)
        // The group can form before this side hears the peer's service.
        group?.let {
            if (it.networkName == candidateGroup && !isOwned(it)) onGroup(it)
        }
        if (connecting || disconnecting) return
        if (!shouldInitiate(ownFingerprint, peerFingerprint)) return
        val current = group
        if (current != null) {
            // Only an owner can invite, and not someone who is already in.
            if (!current.isGroupOwner) return
            if (current.clientList.any { normalizeDeviceAddress(it.deviceAddress) == address }) return
        }
        val tries = attempts[peerFingerprint] ?: 0
        if (tries >= MAX_ATTEMPTS) return
        attempts[peerFingerprint] = tries + 1
        val ch = channel ?: return

        val config = WifiP2pConfig().apply {
            deviceAddress = address
            wps.setup = WpsInfo.PBC
        }
        connecting = true
        pendingTarget = address
        pendingUntil = SystemClock.elapsedRealtime() + CONNECT_TIMEOUT_MS * 2
        P2pStatus.error.value = null
        P2pStatus.phase.value = P2pPhase.CONNECTING
        handler.postDelayed(connectTimeout, CONNECT_TIMEOUT_MS)
        runCatching {
            manager.connect(ch, config, object : WifiP2pManager.ActionListener {
                override fun onSuccess() = Unit

                override fun onFailure(reason: Int) {
                    ClipxLog.w(TAG, "connect failed: $reason")
                    connecting = false
                    pendingTarget = null
                    P2pStatus.error.value = CONNECT_FAILED
                    handler.removeCallbacks(connectTimeout)
                    publishPhase()
                }
            })
        }.onFailure {
            ClipxLog.w(TAG, "connect refused", it)
            cancelPending()
        }
    }

    private fun cancelPending() {
        handler.removeCallbacks(connectTimeout)
        if (!connecting) return
        connecting = false
        channel?.let { ch -> runCatching { manager.cancelConnect(ch, logged("cancelConnect")) } }
        publishPhase()
    }

    // ---- the group ----

    private fun refreshGroup() {
        val ch = channel ?: return
        runCatching {
            manager.requestGroupInfo(ch) { info ->
                onGroup(info)
                if (!P2pPrefs.isEnabled(context)) leaveOwnedGroup()
            }
        }.onFailure { ClipxLog.w(TAG, "group info not available", it) }
    }

    /** [authoritative] is false when the group is unknown rather than gone. */
    private fun onGroup(info: WifiP2pGroup?, authoritative: Boolean = true) {
        val formedNow = group == null
        group = info
        val stored = P2pPrefs.ownedGroup(context)
        // Forget ownership once that group no longer exists, so a later group
        // with the same name is not mistaken for ours.
        if (authoritative && stored != null && canReadGroup() && info?.networkName != stored) {
            P2pPrefs.setOwnedGroup(context, null)
        }
        if (info == null) {
            candidateGroup = null
            addressChecks = 0
        } else {
            if (formedNow && (liveHandle != null || connecting)) candidateGroup = info.networkName
            claim(info)
            if (connecting) {
                connecting = false
                handler.removeCallbacks(connectTimeout)
            }
        }
        // Without the lock many phones drop the UDP broadcasts discovery needs.
        if (info != null && (liveHandle != null || isOwned(info))) acquireMulticast()
        else releaseMulticast()
        publishPhase()
        onChanged()
    }

    /**
     * A group is Clipx's if it answers Clipx's own connect request, or if it
     * formed during a search and one of its members advertised Clipx. The
     * 5 GHz password network is a different feature and is never claimed.
     */
    private fun claim(info: WifiP2pGroup) {
        ClipxLog.d("WifiDirect", "step claim")
        val name = info.networkName ?: return
        if (name.startsWith(PASSWORD_GROUP_PREFIX) || isOwned(info)) return
        val members =
            if (info.isGroupOwner) info.clientList.toList() else listOfNotNull(info.owner)
        val addresses = members.mapNotNull { normalizeDeviceAddress(it.deviceAddress) }
        val target = pendingTarget?.takeIf { SystemClock.elapsedRealtime() < pendingUntil }
        val answersUs = connecting || (target != null && target in addresses)
        val clipxMember = name == candidateGroup && addresses.any { it in clipxPeers }
        if (answersUs || clipxMember) {
            P2pPrefs.setOwnedGroup(context, name)
            pendingTarget = null
        }
    }

    private fun canReadGroup(): Boolean {
        val permission = if (Build.VERSION.SDK_INT >= 33) Manifest.permission.NEARBY_WIFI_DEVICES
        else Manifest.permission.ACCESS_FINE_LOCATION
        return context.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED
    }

    private fun isOwned(info: WifiP2pGroup) = info.networkName == P2pPrefs.ownedGroup(context)

    private fun leaveOwnedGroup() {
        ClipxLog.d("WifiDirect", "step leaveOwnedGroup")
        val current = group ?: return
        val ch = channel ?: return
        if (!isOwned(current)) return
        // Ownership is cleared when Android reports the group gone.
        runCatching { manager.removeGroup(ch, logged("removeGroup")) }
            .onFailure { ClipxLog.w(TAG, "removeGroup refused", it) }
    }

    private fun hasIpv4(info: WifiP2pGroup): Boolean {
        val name = info.`interface`
        if (name.isNullOrEmpty()) return true
        return runCatching {
            NetworkInterface.getByName(name)?.inetAddresses?.toList()
                .orEmpty().any { it is Inet4Address }
        }.getOrDefault(false)
    }

    private fun publishPhase() {
        val current = group
        handler.removeCallbacks(addressCheck)
        // An owner with no clients has nobody to talk to yet.
        val joined = current != null && isOwned(current) &&
                (!current.isGroupOwner || current.clientList.isNotEmpty())
        P2pStatus.phase.value = when {
            disconnecting -> P2pPhase.DISCONNECTING
            joined && current != null && hasIpv4(current) -> {
                P2pStatus.error.value = null
                P2pPhase.CONNECTED
            }

            joined -> {
                if (addressChecks < ADDRESS_CHECKS) handler.postDelayed(addressCheck, 1_000)
                P2pPhase.SETTING_UP
            }

            connecting -> P2pPhase.CONNECTING
            else -> P2pPhase.IDLE
        }
    }

    // ---- helpers ----

    private fun openChannel(): WifiP2pManager.Channel? {
        ClipxLog.d("WifiDirect", "step openChannel")
        channel?.let { return it }
        channel = manager.initialize(context, Looper.getMainLooper()) {
            // Android dropped the connection to the Wi-Fi Direct service.
            channel = null
            liveHandle = null
            connecting = false
            handler.removeCallbacks(rediscover)
            onGroup(null, authoritative = false)
        }
        return channel
    }

    private fun acquireMulticast() {
        if (multicastLock?.isHeld == true) return
        multicastLock = wifi?.createMulticastLock("clipx-p2p")?.apply {
            setReferenceCounted(false)
            acquire()
        }
    }

    private fun releaseMulticast() {
        runCatching { multicastLock?.takeIf { it.isHeld }?.release() }
        multicastLock = null
    }

    private fun logged(what: String) = object : WifiP2pManager.ActionListener {
        override fun onSuccess() = Unit

        override fun onFailure(reason: Int) {
            ClipxLog.d(TAG, "$what failed: $reason")
        }
    }

    /** True when Android accepted the request. */
    private suspend fun await(call: (WifiP2pManager.ActionListener) -> Unit): Boolean =
        suspendCancellableCoroutine { cont ->
            val listener = object : WifiP2pManager.ActionListener {
                override fun onSuccess() {
                    if (cont.isActive) cont.resume(true)
                }

                override fun onFailure(reason: Int) {
                    ClipxLog.w(TAG, "Wi-Fi Direct request failed: $reason")
                    if (cont.isActive) cont.resume(false)
                }
            }
            try {
                call(listener)
            } catch (e: SecurityException) {
                ClipxLog.w(TAG, "Wi-Fi Direct request refused", e)
                if (cont.isActive) cont.resume(false)
            }
        }

    companion object {
        const val HANDLE_PREFIX = "p2p:"
        private const val TAG = "ClipxWifiDirect"
        private const val INSTANCE = "clipx"
        private const val SERVICE_TYPE = "_clipx._tcp"
        private const val KEY_FINGERPRINT = "fp"
        private const val PASSWORD_GROUP_PREFIX = "DIRECT-cx-"
        private const val REDISCOVER_MS = 30_000L
        private const val CONNECT_TIMEOUT_MS = 30_000L
        private const val MAX_ATTEMPTS = 3
        private const val ADDRESS_CHECKS = 30
        private const val REMOVAL_CHECKS = 30
        private const val REMOVAL_CHECK_MS = 300L
        private const val CONNECT_FAILED =
            "Couldn’t connect to a nearby device. Keep both phones on Nearby Devices and try again."
        private const val DISCONNECT_FAILED =
            "Wi-Fi Direct did not disconnect. Turn Wi-Fi off and on to end the connection."
    }
}
