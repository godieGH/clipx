package com.godiegh.clipx

import android.content.Context
import android.content.Intent
import android.provider.Settings
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.godiegh.clipx.ffi.MobileNetworkGuidance
import com.godiegh.clipx.ffi.MobileWifiFlow
import com.godiegh.clipx.ffi.MobileWifiRadio
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.launch

/**
 * What the network guidance cards need: the facts the core reports, plus what
 * the user already did on this screen.
 *
 * It lives in the ViewModel, so it survives the screen changing, the activity
 * stopping (for example while the system VPN settings are open) and being
 * recreated. It always talks to the core's *current* bridge, and the core's
 * facts are fetched again whenever it says they changed, so a core that
 * restarted cannot leave this stale. The in-progress work (turning Wi-Fi on,
 * creating a network) is kept by the core, not here.
 */
class NetworkGuidanceModel(
    private val application: ClipxApplication,
    private val scope: CoroutineScope,
    private val onMessage: (String) -> Unit,
) {
    var guidance by mutableStateOf<MobileNetworkGuidance?>(null)
        private set
    var vpnActive by mutableStateOf(false)
        private set
    private var vpnMemory by mutableStateOf(VpnMemory())
    private var wifiArmed by mutableStateOf(false)

    /** The share card is open. The Wi-Fi and VPN cards make room for it once done. */
    var shareOpen by mutableStateOf(false)

    /** A join that would replace the current Wi-Fi connection, waiting for a yes. */
    var pendingJoin by mutableStateOf<Pair<String, String>?>(null)
        private set

    private val vpn = VpnMonitor(application)
    private var uiVisible = false

    init {
        vpn.start()
        scope.launch {
            vpn.active.collect { active ->
                vpnActive = active
                vpnMemory = vpnObserved(vpnMemory, active)
            }
        }
        scope.launch {
            // A new bridge means the core restarted: ask it again, and tell it
            // whether the user can see the app.
            application.bridgeFlow.filterNotNull().collect { service ->
                runCatching { service.setUiVisible(uiVisible) }
                refresh()
            }
        }
        scope.launch { NetworkGuidanceChanges.changes.collect { refresh() } }
    }

    fun release() = vpn.stop()

    // ---- what the cards show ----

    private val radio: RadioFact
        get() = when (guidance?.wifiRadio) {
            MobileWifiRadio.ON -> RadioFact.ON
            MobileWifiRadio.OFF -> RadioFact.OFF
            MobileWifiRadio.UNAVAILABLE -> RadioFact.UNAVAILABLE
            else -> RadioFact.UNKNOWN
        }

    private val flow: FlowFact
        get() = when (guidance?.wifiFlow) {
            MobileWifiFlow.ENABLING -> FlowFact.ENABLING
            MobileWifiFlow.WAITING -> FlowFact.WAITING
            MobileWifiFlow.CONNECTED -> FlowFact.CONNECTED
            MobileWifiFlow.NOT_CONNECTED -> FlowFact.NOT_CONNECTED
            else -> FlowFact.IDLE
        }

    internal val wifiCard: CardState
        get() = wifiCard(
            armed = wifiArmed,
            canEnable = guidance?.canEnableWifi == true,
            radio = radio,
            flow = flow,
            enabling = guidance?.busy == "enable_wifi",
            shareOpen = shareOpen,
        )

    internal val vpnCard: CardState
        get() = vpnCard(vpnMemory, vpnActive, shareOpen)

    val canShare: Boolean
        get() = guidance?.let { it.canStartGroup || it.canStartHotspot } == true

    /** This phone can create the faster 5 GHz network, and nothing is shared yet. */
    val canShareFast: Boolean
        get() = guidance?.let { it.canStartGroup && !it.groupExists } == true

    val canJoin: Boolean
        get() = guidance?.canJoinNetwork == true

    val busy: String
        get() = guidance?.busy.orEmpty()

    // ---- reading the core ----

    suspend fun refresh() {
        val service = application.bridgeService ?: return
        // Not a user action, so a failure here is never a toast: it would
        // repeat on every refresh. The next change event tries again.
        runCatching { service.networkGuidance() }
            .onSuccess { g ->
                guidance = g
                // Wi-Fi found off: the card is worth showing from now on.
                if (g != null && shouldArmWifi(radio)) wifiArmed = true
            }
            .onFailure { android.util.Log.d("ClipxGuidance", "could not read guidance", it) }
    }

    fun setUiVisible(visible: Boolean) {
        uiVisible = visible
        scope.launch {
            runCatching { application.bridgeService?.setUiVisible(visible) }
        }
    }

    // ---- what the user can do ----

    fun enableWifi() = action("enable_wifi")

    /**
     * The regular network: a hotspot, which also works while the phone stays
     * on the router's Wi-Fi. The fast one is a separate choice.
     */
    fun startSharing() {
        action(if (guidance?.canStartHotspot == true) "start_hotspot" else "start_group")
    }

    /** The 5 GHz network, for phones that can create one. */
    fun startFastSharing() = action("start_group")

    fun stopSharing() = action("stop_group")

    /** Joins, after asking if that would cut the connection the phone has now. */
    fun joinNetwork(ssid: String, passphrase: String) {
        if (ssid.isBlank()) return
        if (guidance?.joinMayDisconnect == true) {
            pendingJoin = ssid to passphrase
        } else {
            action("join", ssid, passphrase)
        }
    }

    /** A scanned code carries everything, so it joins by itself. */
    fun joinFromQr(text: String?) {
        val parsed = text?.let(::parseWifiQr)
        if (parsed == null) {
            onMessage("That code is not for a Wi-Fi network")
        } else {
            joinNetwork(parsed.first, parsed.second)
        }
    }

    fun confirmJoin() {
        pendingJoin?.let { (ssid, passphrase) -> action("join", ssid, passphrase) }
        pendingJoin = null
    }

    fun cancelJoin() {
        pendingJoin = null
    }

    /**
     * Opens the system VPN settings. The card only turns into a checked dot
     * after this, so a VPN that was off to begin with never shows one.
     */
    fun openVpnSettings(context: Context) {
        vpnMemory = vpnMemory.copy(clicked = true)
        application.holdCore("vpn-settings")
        context.startActivity(
            Intent(Settings.ACTION_VPN_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }

    private fun action(name: String, ssid: String? = null, passphrase: String? = null) {
        scope.launch {
            runCatching {
                val service = application.bridgeService ?: error("Clipx core is not ready")
                service.networkAction(name, ssid, passphrase)
            }.onFailure { onMessage(it.message ?: "That did not work") }
            refresh()
        }
    }
}
