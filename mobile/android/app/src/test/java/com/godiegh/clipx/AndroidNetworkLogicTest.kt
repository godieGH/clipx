package com.godiegh.clipx

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class AndroidNetworkLogicTest {
    @Test
    fun interfaceNamesAreClassifiedByConvention() {
        assertEquals(InterfaceKind.WIFI_DIRECT, classifyInterfaceName("p2p-wlan0-0").kind)
        assertEquals(InterfaceKind.WIFI, classifyInterfaceName("wlan0").kind)
        assertEquals(InterfaceRole.UNKNOWN, classifyInterfaceName("wlan0").role)
        assertEquals(InterfaceRole.HOTSPOT, classifyInterfaceName("ap0").role)
        assertEquals(InterfaceRole.HOTSPOT, classifyInterfaceName("swlan0").role)
        assertEquals(InterfaceKind.ETHERNET, classifyInterfaceName("eth0").kind)
        assertEquals(InterfaceKind.TUNNEL, classifyInterfaceName("tun0").kind)
        assertEquals(InterfaceKind.CELLULAR, classifyInterfaceName("rmnet_data1").kind)
    }

    @Test
    fun unknownNamesAreNeverGuessed() {
        assertEquals(InterfaceKind.OTHER, classifyInterfaceName("dummy0").kind)
        assertEquals(InterfaceKind.OTHER, classifyInterfaceName("apple").kind)
    }

    @Test
    fun rssiIsClampedToPercent() {
        assertEquals(0, rssiToPercent(-120))
        assertEquals(100, rssiToPercent(-30))
        assertEquals(60, rssiToPercent(-70))
    }

    @Test
    fun textHelpers() {
        assertEquals("fe80::1", stripScope("fe80::1%wlan0"))
        assertEquals("192.168.1.2", stripScope("192.168.1.2"))
        assertEquals("Net", unquote("\"Net\""))
        assertEquals("Net", unquote("Net"))
    }

    @Test
    fun hotspotFailuresAreExplainedInPlainWords() {
        assertTrue(describeHotspotFailure(3).contains("Disconnect from your Wi-Fi network"))
        assertTrue(describeHotspotFailure(99).startsWith("Android could not start"))
    }

    @Test
    fun fastNetworkFailuresSayWhatToDoNext() {
        assertTrue(describeFastGroupFailure(1).contains("doesn't support Wi-Fi Direct"))
        assertTrue(describeFastGroupFailure(2).contains("busy"))
        assertTrue(describeFastGroupFailure(0).contains("regular network"))
    }

    @Test
    fun theJoinNoticeTellsTheUserToTapConnect() {
        assertTrue(joinNotice().contains("tap Connect", ignoreCase = true))
        assertTrue(joiningNotice().contains("Connect"))
        assertTrue(joinFailureMessage().contains("tap Connect"))
    }
}

