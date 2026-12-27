package com.godiegh.clipx

import org.junit.Assert.assertEquals
import org.junit.Test

class JoinModeTest {
    @Test
    fun anUnknownOrMissingChoiceMeansAsk() {
        assertEquals(JoinMode.ASK, joinModeOf(null))
        assertEquals(JoinMode.ASK, joinModeOf("something else"))
    }

    @Test
    fun aSavedChoiceIsKept() {
        assertEquals(JoinMode.ANDROID, joinModeOf("ANDROID"))
        assertEquals(JoinMode.CLIPX, joinModeOf("CLIPX"))
    }
}
