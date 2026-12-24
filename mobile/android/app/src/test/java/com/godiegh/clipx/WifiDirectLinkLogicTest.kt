package com.godiegh.clipx

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class WifiDirectLinkLogicTest {
    @Test
    fun onlyTheHigherFingerprintInitiates() {
        assertEquals(true, shouldInitiate("ffff", "aaaa"))
        assertEquals(false, shouldInitiate("aaaa", "ffff"))
        assertEquals(false, shouldInitiate("abcd", "abcd"))
    }

    @Test
    fun deviceAddressesAreNormalized() {
        assertNull(normalizeDeviceAddress(""))
        assertNull(normalizeDeviceAddress("not-a-mac"))
        assertEquals("00:11:22:33:44:55", normalizeDeviceAddress("00:11:22:33:44:55"))
        assertEquals("00:aa:bb:33:44:55", normalizeDeviceAddress("00-AA-bb-33-44-55"))
    }
}
