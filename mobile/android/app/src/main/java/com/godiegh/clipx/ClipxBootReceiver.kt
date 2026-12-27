package com.godiegh.clipx

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/** Starts the core after a restart, if something needs it to keep running. */
class ClipxBootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_BOOT_COMPLETED) return
        if (!AppPrefs.startOnBoot(context)) return
        if (!ClipxCoreForegroundService.isBackgroundSyncEnabled(context) &&
            !FloatingButtonPrefs.isActive(context)
        ) return
        runCatching { ClipxCoreForegroundService.start(context) }
            .onFailure { android.util.Log.w("ClipxBoot", "could not start the core", it) }
    }
}
