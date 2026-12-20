package com.godiegh.clipx

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import com.godiegh.clipx.ffi.NetworkGuidanceListener
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import java.util.concurrent.ConcurrentHashMap

/**
 * Where the core's "the network guidance changed" lands. A process-wide
 * stream, so a screen that is recreated, or a core that restarts with a new
 * bridge, keeps receiving it.
 */
object NetworkGuidanceChanges {
    private val _changes = MutableSharedFlow<Unit>(
        replay = 0,
        extraBufferCapacity = 1,
        onBufferOverflow = kotlinx.coroutines.channels.BufferOverflow.DROP_OLDEST,
    )
    val changes: SharedFlow<Unit> = _changes.asSharedFlow()

    internal fun notifyChanged() {
        _changes.tryEmit(Unit)
    }
}

/** Handed to the core when it starts. Only says "fetch it again". */
class AndroidNetworkGuidanceListener : NetworkGuidanceListener {
    override fun onGuidanceChanged() {
        NetworkGuidanceChanges.notifyChanged()
    }
}

/**
 * Whether a VPN is active. This is Android's concern alone: a VPN affects the
 * traffic of this phone, so no other platform and no part of the core needs to
 * know. It is read straight from the system.
 */
class VpnMonitor(context: Context) {
    private val connectivity = context.applicationContext
        .getSystemService(ConnectivityManager::class.java)
    private val networks = ConcurrentHashMap.newKeySet<Network>()
    private val _active = MutableStateFlow(false)
    val active: StateFlow<Boolean> = _active.asStateFlow()

    private var callback: ConnectivityManager.NetworkCallback? = null

    fun start() {
        if (callback != null) return
        val request = NetworkRequest.Builder()
            .addTransportType(NetworkCapabilities.TRANSPORT_VPN)
            // The default request leaves VPNs out; this one is about them.
            .removeCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
            .build()
        val cb = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                networks += network
                _active.value = true
            }

            override fun onLost(network: Network) {
                networks -= network
                _active.value = networks.isNotEmpty()
            }
        }
        try {
            connectivity.registerNetworkCallback(request, cb)
            callback = cb
        } catch (e: Exception) {
            android.util.Log.w("ClipxVpn", "could not watch for a VPN", e)
        }
    }

    fun stop() {
        callback?.let { runCatching { connectivity.unregisterNetworkCallback(it) } }
        callback = null
        networks.clear()
        _active.value = false
    }
}
