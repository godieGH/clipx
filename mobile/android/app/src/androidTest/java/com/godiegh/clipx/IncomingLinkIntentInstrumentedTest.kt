package com.godiegh.clipx

import android.content.Intent
import android.net.Uri
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class IncomingLinkIntentInstrumentedTest {
    @Test
    fun receivedLinkUsesBrowsableViewIntentAndStartsFromApplicationContext() {
        val url = "https://example.com/path?q=clipx"
        val intent = receivedLinkViewIntent(url)

        assertEquals(Intent.ACTION_VIEW, intent.action)
        assertEquals(Uri.parse(url), intent.data)
        assertTrue(intent.categories?.contains(Intent.CATEGORY_BROWSABLE) == true)
        assertTrue(intent.flags and Intent.FLAG_ACTIVITY_NEW_TASK != 0)
    }
}
