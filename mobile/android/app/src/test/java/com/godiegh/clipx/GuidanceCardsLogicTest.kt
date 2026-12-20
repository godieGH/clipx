package com.godiegh.clipx

import org.junit.Assert.assertEquals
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
}
