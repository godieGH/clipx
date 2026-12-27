package com.godiegh.clipx

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class WifiQrTest {
    @Test
    fun payloadHasTheStandardShape() {
        assertEquals("WIFI:T:WPA;S:Home;P:secret123;;", wifiQrPayload("Home", "secret123"))
        assertEquals("WIFI:T:nopass;S:Open;;", wifiQrPayload("Open", ""))
    }

    @Test
    fun specialCharactersSurviveARoundTrip() {
        val ssid = "My;Net:work,\"x\"\\"
        val password = "pa;ss:wo,rd\\"
        val parsed = parseWifiQr(wifiQrPayload(ssid, password))
        assertEquals(ssid to password, parsed)
    }

    @Test
    fun otherCodesAreNotWifiCodes() {
        assertNull(parseWifiQr("https://example.com"))
        assertNull(parseWifiQr("WIFI:T:WPA;P:nopassword;;"))
    }

    @Test
    fun anOpenNetworkHasAnEmptyPassword() {
        assertEquals("Open" to "", parseWifiQr("WIFI:T:nopass;S:Open;;"))
    }
}
