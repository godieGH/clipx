package com.godiegh.clipx

import android.app.Activity
import android.app.NotificationManager
import android.os.Bundle
import android.widget.Toast
import com.godiegh.clipx.ffi.NotifierDecision

/**
 * Target of the "Open link" button on the background "Link received" notification.
 *
 * A notification button cannot open a link through a BroadcastReceiver on Android
 * 12+ (the system blocks that activity start without an error), so the button
 * launches this invisible activity instead. It re-checks the link with the core,
 * opens it in the browser, tells the core how the prompt ended, and finishes.
 */
class LinkOpenActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        openLinkAndResolvePrompt()
        finish()
    }

    private fun openLinkAndResolvePrompt() {
        val promptId = intent.getStringExtra(ClipxNotificationActionReceiver.EXTRA_PROMPT_ID)
            ?: return
        val app = applicationContext as ClipxApplication
        val service = app.bridgeService

        val opened = runCatching {
            val url = intent.getStringExtra(ClipxNotificationActionReceiver.EXTRA_LINK_URL)
                ?: error("The received link is missing")
            val safe = (service ?: error("Clipx is not running")).normalizeLink(url)
            startActivity(receivedLinkViewIntent(safe))
        }.onFailure { error ->
            ClipxLog.w("Link", "could not open a received link", error)
            Toast.makeText(
                applicationContext,
                error.message ?: "Could not open the link",
                Toast.LENGTH_LONG,
            ).show()
        }.isSuccess

        // Open = 2, Ignore = 1 (see incomingClipboardDecisionValue).
        service?.resolvePrompt(
            promptId,
            NotifierDecision.IncomingClipboardDecision(if (opened) 2u else 1u),
        )
        app.clearClipboardPrompt(promptId)
        (getSystemService(NOTIFICATION_SERVICE) as NotificationManager)
            .cancel(promptId.hashCode())
    }
}
