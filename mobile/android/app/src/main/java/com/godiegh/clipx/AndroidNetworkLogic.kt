package com.godiegh.clipx

/** Interface technology, decided without any Android or FFI types so it can be unit tested. */
internal enum class InterfaceKind { ETHERNET, WIFI, WIFI_DIRECT, CELLULAR, TUNNEL, OTHER }

/** Only roles that can be told from an interface name alone. */
internal enum class InterfaceRole { HOTSPOT, UNKNOWN }

internal data class InterfaceClass(val kind: InterfaceKind, val role: InterfaceRole)

/**
 * Classifies an interface that Android reports no Network for (Wi-Fi Direct
 * groups and soft-AP interfaces are not ConnectivityManager networks), using
 * the AOSP/OEM interface naming conventions. Names that match nothing known
 * are OTHER, never a guess.
 */
internal fun classifyInterfaceName(name: String): InterfaceClass {
    val n = name.lowercase()
    fun starts(vararg prefixes: String) = prefixes.any { n.startsWith(it) }
    return when {
        starts("p2p") -> InterfaceClass(InterfaceKind.WIFI_DIRECT, InterfaceRole.UNKNOWN)
        starts("swlan", "softap") || Regex("^ap\\d+$").matches(n) ->
            InterfaceClass(InterfaceKind.WIFI, InterfaceRole.HOTSPOT)

        starts("wlan", "wifi") -> InterfaceClass(InterfaceKind.WIFI, InterfaceRole.UNKNOWN)
        starts("eth") -> InterfaceClass(InterfaceKind.ETHERNET, InterfaceRole.UNKNOWN)
        starts("tun", "ppp", "wg", "ipsec") -> InterfaceClass(
            InterfaceKind.TUNNEL,
            InterfaceRole.UNKNOWN
        )

        starts("rmnet", "ccmni", "pdp", "v4-rmnet") -> InterfaceClass(
            InterfaceKind.CELLULAR,
            InterfaceRole.UNKNOWN
        )

        else -> InterfaceClass(InterfaceKind.OTHER, InterfaceRole.UNKNOWN)
    }
}

/** Coarse 0..100 quality from an RSSI in dBm (-100 or worse is 0, -50 or better is 100). */
internal fun rssiToPercent(dbm: Int): Int = ((dbm + 100) * 2).coerceIn(0, 100)

/** Removes the `%scope` suffix Java adds to IPv6 host addresses. */
internal fun stripScope(host: String): String = host.substringBefore('%')

/** Wi-Fi SSIDs may come back wrapped in quotes. */
internal fun unquote(value: String): String = value.removeSurrounding("\"")

/** Text for the LocalOnlyHotspotCallback.onFailed reason codes. */
internal fun describeHotspotFailure(reason: Int): String = when (reason) {
    1 -> "Android has no free channel for a hotspot right now. Try again in a moment."
    3 -> "This phone can't share a network while it is connected to Wi-Fi. " +
            "Disconnect from your Wi-Fi network and try again."

    4 -> "Sharing a network is turned off on this device by its settings or administrator."
    else -> "Android could not start the network. Try again."
}

/** Text for WifiP2pManager.ActionListener failure reasons (ERROR 0, P2P_UNSUPPORTED 1, BUSY 2). */
internal fun describeFastGroupFailure(reason: Int): String = when (reason) {
    1 -> "This phone doesn't support Wi-Fi Direct, so it can't make a 5 GHz network."
    2 -> "Android is busy with another Wi-Fi Direct connection. Try again in a moment."
    else -> "Android couldn't create a 5 GHz network. Some phones can't while they are " +
            "connected to Wi-Fi. Use the regular network instead."
}

/**
 * What the user needs to know before joining a network by code. Android asks
 * for a confirmation of its own that an app cannot skip or change, and the
 * connection belongs to ClipX alone, so the Wi-Fi icon does not change.
 */
internal fun joinNotice(): String =
    "Android will ask you to confirm. Tap Connect. ClipX keeps this connection to itself, " +
            "so the Wi-Fi icon won't change."

/** Shown when a join did not happen. */
internal fun joinFailureMessage(): String =
    "Could not join the network. When Android asks, tap Connect, and check that the other " +
            "device is still sharing."

/** Shown while the Android confirmation is on screen waiting for the user. */
internal fun joiningNotice(): String = "Waiting for you. Tap Connect in the Android message."
