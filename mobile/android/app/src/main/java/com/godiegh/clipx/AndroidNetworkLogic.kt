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
    1 -> "Android has no free channel for a hotspot right now."
    3 -> "This device cannot run a hotspot while it is in its current Wi-Fi mode. Try disconnecting from Wi-Fi."
    4 -> "Hotspots are disabled on this device by policy."
    else -> "Android could not start the hotspot."
}
