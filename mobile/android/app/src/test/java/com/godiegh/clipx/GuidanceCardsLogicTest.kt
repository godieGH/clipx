package com.godiegh.clipx

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class GuidanceCardsLogicTest {
    private fun wifi(
        armed: Boolean = true,
        radio: RadioFact = RadioFact.OFF,
        flow: FlowFact = FlowFact.IDLE,
        enabling: Boolean = false,
        shareOpen: Boolean = false,
    ) = wifiCard(armed, true, radio, flow, enabling, shareOpen).phase

    @Test
    fun vpnCardWarnsMoreStronglyOnceANetworkWasJoinedOnTheVpn() {
        val memory = vpnObserved(VpnMemory(), active = true)
        val plain = vpnCard(memory, active = true, shareOpen = false)
        val joined = vpnCard(memory, active = true, shareOpen = false, joinedOnVpn = true)
        assertEquals(CardPhase.ACTION, joined.phase)
        assertTrue(joined.hint.contains("blocking the connection"))
        assertFalse(plain.hint.contains("blocking the connection"))
        // With the VPN off, the joined flag changes nothing.
        assertEquals(
            CardPhase.HIDDEN,
            vpnCard(vpnObserved(VpnMemory(), active = false), false, false, joinedOnVpn = true).phase,
        )
    }

    @Test
    fun wifiCardNeverShowsIfWifiWasOnFromTheStart() {
        assertEquals(CardPhase.HIDDEN, wifi(armed = false, radio = RadioFact.ON))
        assertEquals(false, shouldArmWifi(RadioFact.ON))
        assertEquals(true, shouldArmWifi(RadioFact.OFF))
    }

    @Test
    fun wifiCardFollowsTheFlowToTheEnd() {
        assertEquals(CardPhase.ACTION, wifi())
        assertEquals(CardPhase.WORKING, wifi(enabling = true))
        assertEquals(CardPhase.WORKING, wifi(radio = RadioFact.ON, flow = FlowFact.WAITING))
        assertEquals(CardPhase.DONE, wifi(radio = RadioFact.ON, flow = FlowFact.CONNECTED))
        assertEquals(CardPhase.DONE, wifi(radio = RadioFact.ON, flow = FlowFact.NOT_CONNECTED))
    }

    @Test
    fun wifiCardSaysHowItWent() {
        val connected = wifiCard(true, true, RadioFact.ON, FlowFact.CONNECTED, false, false)
        val notConnected = wifiCard(true, true, RadioFact.ON, FlowFact.NOT_CONNECTED, false, false)
        assertEquals(true, connected.hint.contains("connected"))
        assertEquals(true, notConnected.hint.contains("no network"))
    }

    @Test
    fun wifiCardMakesRoomOnceSharingIsOpen() {
        assertEquals(CardPhase.HIDDEN, wifi(radio = RadioFact.ON, flow = FlowFact.CONNECTED, shareOpen = true))
        // But never while it is still working.
        assertEquals(CardPhase.WORKING, wifi(enabling = true, shareOpen = true))
    }

    @Test
    fun noWifiCardWithoutHardwareOrCapability() {
        assertEquals(CardPhase.HIDDEN, wifi(radio = RadioFact.UNAVAILABLE))
        assertEquals(
            CardPhase.HIDDEN,
            wifiCard(true, false, RadioFact.OFF, FlowFact.IDLE, false, false).phase,
        )
    }

    @Test
    fun vpnOffFromTheStartLeavesNoCard() {
        val memory = vpnObserved(VpnMemory(), active = false)
        assertEquals(CardPhase.HIDDEN, vpnCard(memory, false, false).phase)
    }

    @Test
    fun vpnCardBecomesDoneOnlyAfterTheUserUsedIt() {
        var memory = vpnObserved(VpnMemory(), active = true)
        assertEquals(CardPhase.ACTION, vpnCard(memory, true, false).phase)

        memory = memory.copy(clicked = true)
        memory = vpnObserved(memory, active = false)
        assertEquals(CardPhase.DONE, vpnCard(memory, false, false).phase)
    }

    @Test
    fun vpnSwitchedOffAnotherWayLeavesNoCard() {
        var memory = vpnObserved(VpnMemory(), active = true)
        memory = vpnObserved(memory, active = false)
        assertEquals(CardPhase.HIDDEN, vpnCard(memory, false, false).phase)
    }

    @Test
    fun doneVpnCardMakesRoomForSharing() {
        var memory = vpnObserved(VpnMemory(), active = true).copy(clicked = true)
        memory = vpnObserved(memory, active = false)
        assertEquals(CardPhase.HIDDEN, vpnCard(memory, false, shareOpen = true).phase)
        // The VPN card stays while the VPN is still on.
        assertEquals(CardPhase.ACTION, vpnCard(vpnObserved(memory, true), true, shareOpen = true).phase)
    }

    @Test
    fun theFastNetworkIsRecognisedByItsWifiDirectName() {
        assertTrue(isFastNetwork("DIRECT-cx-a1b2"))
        assertFalse(isFastNetwork("AndroidShare_1234"))
        assertFalse(isFastNetwork(""))
    }

    @Test
    fun theShareHintFollowsWhatIsHappening() {
        assertEquals(
            "Create a live network and share it with other ClipX devices",
            shareHint(sharing = false, expanded = false, ssid = ""),
        )
        assertEquals(
            "5 GHz network is on. Scan this QR code from the other device to join it",
            shareHint(sharing = true, expanded = true, ssid = "DIRECT-cx-a1b2"),
        )
        assertEquals(
            "Scan this QR code from the other ClipX device to join this network",
            shareHint(sharing = true, expanded = true, ssid = "AndroidShare_1234"),
        )
        assertEquals(
            "Share the available network for other devices to connect",
            shareHint(sharing = true, expanded = false, ssid = "DIRECT-cx-a1b2"),
        )
    }
}
