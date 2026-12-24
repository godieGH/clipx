package com.godiegh.clipx

import android.annotation.SuppressLint
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.wifi.WifiManager
import android.net.wifi.WpsInfo
import android.net.wifi.p2p.WifiP2pConfig
import android.net.wifi.p2p.WifiP2pDevice
import android.net.wifi.p2p.WifiP2pGroup
import android.net.wifi.p2p.WifiP2pManager
import android.net.wifi.p2p.nsd.WifiP2pDnsSdServiceInfo
import android.net.wifi.p2p.nsd.WifiP2pDnsSdServiceRequest
import android.os.Handler
import android.os.Looper
import android.util.Log
import androidx.core.content.edit
import com.godiegh.clipx.ffi.MobileNetworkRole
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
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
        prefs(context).edit { putBoolean(KEY_ENABLED, enabled) }
    }

    /** Name of the group Clipx formed, kept because a group can outlive the process. */
    internal fun ownedGroup(context: Context): String? = prefs(context).getString(KEY_GROUP, null)

    internal fun setOwnedGroup(context: Context, name: String?) {
        prefs(context).edit { putString(KEY_GROUP, name) }
    }
}

enum class P2pPhase { IDLE, CONNECTING, CONNECTED }

/** What the nearby devices screen shows. Peers themselves come from core discovery. */
object P2pStatus {
    val phase = MutableStateFlow(P2pPhase.IDLE)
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
        Log.w(TAG, "connection did not form in time")
        cancelPending()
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
                }.onFailure { Log.w(TAG, "rediscovery refused", it) }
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

    fun stop(handle: String) {
        handler.post { if (handle == liveHandle) endSearch() }
    }

    /** Ends the search and leaves the group, if Clipx formed it. */
    fun disconnect() {
        handler.post {
            endSearch()
            cancelPending()
            refreshGroup(leave = true)
        }
    }

    /** The provider is going away. A formed group is deliberately kept. */
    fun release() {
        handler.post {
            endSearch()
            runCatching { context.unregisterReceiver(receiver) }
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
        liveHandle?.let { return@withContext it }
        val ch = openChannel() ?: return@withContext null
        val generation = ++sessions
        ownFingerprint = fingerprint
        attempts.clear()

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
        }.onFailure { Log.w(TAG, "could not stop discovery", it) }
        serviceRequest = null
        serviceInfo = null
    }

    // ---- connecting ----

    private fun onPeer(peerFingerprint: String, device: WifiP2pDevice) {
        if (liveHandle == null || connecting || !P2pPrefs.isEnabled(context)) return
        if (!shouldInitiate(ownFingerprint, peerFingerprint)) return
        val address = normalizeDeviceAddress(device.deviceAddress) ?: return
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
        P2pStatus.phase.value = P2pPhase.CONNECTING
        handler.postDelayed(connectTimeout, CONNECT_TIMEOUT_MS)
        runCatching {
            manager.connect(ch, config, object : WifiP2pManager.ActionListener {
                override fun onSuccess() = Unit

                override fun onFailure(reason: Int) {
                    Log.w(TAG, "connect failed: $reason")
                    connecting = false
                    handler.removeCallbacks(connectTimeout)
                    publishPhase()
                }
            })
        }.onFailure {
            Log.w(TAG, "connect refused", it)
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

    private fun refreshGroup(leave: Boolean = false) {
        val ch = channel ?: return
        runCatching {
            manager.requestGroupInfo(ch) { info ->
                onGroup(info)
                if (leave || !P2pPrefs.isEnabled(context)) leaveOwnedGroup()
            }
        }.onFailure { Log.w(TAG, "group info not available", it) }
    }

    private fun onGroup(info: WifiP2pGroup?) {
        val formedNow = group == null
        group = info
        if (info != null) {
            // A group formed while Clipx was looking or asking is ours. The
            // 5 GHz password network is a different feature and is left alone.
            val name = info.networkName
            if (formedNow && (liveHandle != null || connecting) && !name.startsWith(
                    PASSWORD_GROUP_PREFIX
                )
            ) {
                P2pPrefs.setOwnedGroup(context, name)
            }
            connecting = false
            handler.removeCallbacks(connectTimeout)
        }
        // Without the lock many phones drop the UDP broadcasts discovery needs.
        if (info != null && isOwned(info)) acquireMulticast() else releaseMulticast()
        publishPhase()
        onChanged()
    }

    private fun isOwned(info: WifiP2pGroup) = info.networkName == P2pPrefs.ownedGroup(context)

    private fun leaveOwnedGroup() {
        val current = group ?: return
        val ch = channel ?: return
        if (!isOwned(current)) return
        runCatching {
            manager.removeGroup(ch, object : WifiP2pManager.ActionListener {
                override fun onSuccess() {
                    P2pPrefs.setOwnedGroup(context, null)
                }

                override fun onFailure(reason: Int) {
                    Log.w(TAG, "removeGroup failed: $reason")
                }
            })
        }.onFailure { Log.w(TAG, "removeGroup refused", it) }
    }

    private fun publishPhase() {
        val current = group
        P2pStatus.phase.value = when {
            // An owner with no clients has nobody to talk to yet.
            current != null && isOwned(current) &&
                    (!current.isGroupOwner || current.clientList.isNotEmpty()) -> P2pPhase.CONNECTED

            connecting -> P2pPhase.CONNECTING
            else -> P2pPhase.IDLE
        }
    }

    // ---- helpers ----

    private fun openChannel(): WifiP2pManager.Channel? {
        channel?.let { return it }
        channel = manager.initialize(context, Looper.getMainLooper()) {
            // Android dropped the connection to the Wi-Fi Direct service.
            channel = null
            liveHandle = null
            connecting = false
            handler.removeCallbacks(rediscover)
            onGroup(null)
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
            Log.d(TAG, "$what failed: $reason")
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
                    Log.w(TAG, "Wi-Fi Direct request failed: $reason")
                    if (cont.isActive) cont.resume(false)
                }
            }
            try {
                call(listener)
            } catch (e: SecurityException) {
                Log.w(TAG, "Wi-Fi Direct request refused", e)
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
    }
}
