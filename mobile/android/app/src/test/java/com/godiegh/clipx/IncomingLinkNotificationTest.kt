package com.godiegh.clipx

import org.junit.Assert.assertEquals
import org.junit.Test

class IncomingLinkNotificationTest {
    @Test
    fun linkActionsMapToTheRustIncomingClipboardDecisionValues() {
        assertEquals(2.toUByte(), incomingClipboardDecisionValue("open"))
        assertEquals(0.toUByte(), incomingClipboardDecisionValue("copy"))
        assertEquals(1.toUByte(), incomingClipboardDecisionValue("ignore"))
        assertEquals(1.toUByte(), incomingClipboardDecisionValue(null))
    }
}
