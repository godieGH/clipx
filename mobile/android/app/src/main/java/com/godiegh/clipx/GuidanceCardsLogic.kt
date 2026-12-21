package com.godiegh.clipx

/*
 * What the guidance cards show, decided from facts the core reports plus what
 * the user already did on this screen. Pure Kotlin with no Android or FFI
 * types, so it is unit tested. The core never says what a card looks like.
 */

internal enum class RadioFact { UNKNOWN, ON, OFF, UNAVAILABLE }

internal enum class FlowFact { IDLE, ENABLING, WAITING, CONNECTED, NOT_CONNECTED }

/** Where a card is in its life. */
internal enum class CardPhase {
    HIDDEN,

    /** There is something to do (a chevron or a button). */
    ACTION,

    /** The thing was asked for and is happening (a spinner). */
    WORKING,

    /** It happened (a checked dot), with a hint on how it went. */
    DONE,
}

internal data class CardState(val phase: CardPhase, val hint: String = "")

/**
 * The "Turn Wi-Fi on" card. It exists only if Wi-Fi was found off (`armed`),
 * so it never appears for something that was fine from the start. Once the
 * user presses it, it follows the flow to the end and says how it went. It
 * gives way once the user moves on to sharing a network.
 */
internal fun wifiCard(
    armed: Boolean,
    canEnable: Boolean,
    radio: RadioFact,
    flow: FlowFact,
    enabling: Boolean,
    shareOpen: Boolean,
): CardState {
    if (!armed || !canEnable || radio == RadioFact.UNAVAILABLE) return CardState(CardPhase.HIDDEN)

    val working = enabling || flow == FlowFact.ENABLING || flow == FlowFact.WAITING
    if (working) {
        val hint = if (flow == FlowFact.WAITING) {
            "Wi-Fi is on. Looking for a network…"
        } else {
            "Turning Wi-Fi on…"
        }
        return CardState(CardPhase.WORKING, hint)
    }

    if (radio == RadioFact.ON) {
        if (shareOpen) return CardState(CardPhase.HIDDEN)
        val hint = when (flow) {
            FlowFact.CONNECTED -> "Wi-Fi is on and connected to a network."
            FlowFact.NOT_CONNECTED ->
                "Wi-Fi is on, but no network connected. Connect to one in your Wi-Fi settings."

            else -> "Wi-Fi is on."
        }
        return CardState(CardPhase.DONE, hint)
    }

    return CardState(
        CardPhase.ACTION,
        "Clipx uses your Wi-Fi network to connect with other devices"
    )
}

/** Wi-Fi was found off, so the card is worth showing. */
internal fun shouldArmWifi(radio: RadioFact): Boolean = radio == RadioFact.OFF

/**
 * What the VPN card remembers. A VPN is Android's business only, so this
 * never goes through the core.
 */
internal data class VpnMemory(val armed: Boolean = false, val clicked: Boolean = false)

/**
 * The VPN card exists if a VPN was seen on. The chevron turns into a checked
 * dot only when the user used it and the VPN is then off. A VPN that was off
 * from the start, or that the user switched off some other way, leaves no
 * card.
 */
internal fun vpnObserved(memory: VpnMemory, active: Boolean): VpnMemory = when {
    active -> memory.copy(armed = true)
    memory.clicked -> memory
    else -> VpnMemory()
}

internal fun vpnCard(
    memory: VpnMemory,
    active: Boolean,
    shareOpen: Boolean,
    joinedOnVpn: Boolean = false,
): CardState = when {
    !memory.armed -> CardState(CardPhase.HIDDEN)
    active && joinedOnVpn -> CardState(
        CardPhase.ACTION,
        "You joined the network, but your VPN may be blocking the connection. " +
                "If your devices do not connect, turn the VPN off."
    )

    active -> CardState(CardPhase.ACTION, "A VPN can stop Clipx from finding your other devices")
    memory.clicked && !shareOpen -> CardState(CardPhase.DONE, "The VPN is off.")
    else -> CardState(CardPhase.HIDDEN)
}

/**
 * Whether a network ClipX is sharing is the fast 5 GHz one. That network is a
 * Wi-Fi Direct group, and Wi-Fi Direct groups are always named `DIRECT-…`,
 * while a hotspot's name is Android's choice and never starts that way.
 */
internal fun isFastNetwork(ssid: String): Boolean = ssid.startsWith("DIRECT-")

/** What the share card says, by what is happening. */
internal fun shareHint(sharing: Boolean, expanded: Boolean, ssid: String): String = when {
    !sharing -> "Create a live network and share it with other ClipX devices"
    expanded && isFastNetwork(ssid) ->
        "5 GHz network is on. Scan this QR code from the other device to join it"

    expanded -> "Scan this QR code from the other ClipX device to join this network"
    else -> "Share the available network for other devices to connect"
}
