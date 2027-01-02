package com.godiegh.clipx

import android.content.Context
import androidx.core.content.edit

object NotificationPrefs {
    private const val PREFS = "clipx_notifications"
    private const val KEY_TRANSFER_METRICS = "show_transfer_metrics"
    private const val KEY_ONLY_BACKGROUND = "only_in_background"
    private const val KEY_TRANSFER_PROGRESS = "show_transfer_progress"

    fun onlyInBackground(context: Context): Boolean =
        prefs(context).getBoolean(KEY_ONLY_BACKGROUND, true)

    fun setOnlyInBackground(context: Context, only: Boolean) {
        ClipxLog.i("Settings", "setOnlyInBackground only=$only")
        prefs(context).edit { putBoolean(KEY_ONLY_BACKGROUND, only) }
    }

    /** Live progress notifications. Finished and failed ones are always posted. */
    fun showTransferProgress(context: Context): Boolean =
        prefs(context).getBoolean(KEY_TRANSFER_PROGRESS, true)

    fun setShowTransferProgress(context: Context, show: Boolean) {
        ClipxLog.i("Settings", "setShowTransferProgress show=$show")
        prefs(context).edit { putBoolean(KEY_TRANSFER_PROGRESS, show) }
    }

    /** Speed and time left in transfer notifications. The Transfers screen always shows them. */
    fun showTransferMetrics(context: Context): Boolean =
        prefs(context).getBoolean(KEY_TRANSFER_METRICS, true)

    fun setShowTransferMetrics(context: Context, show: Boolean) {
        ClipxLog.i("Settings", "setShowTransferMetrics show=$show")
        prefs(context).edit { putBoolean(KEY_TRANSFER_METRICS, show) }
    }

    private fun prefs(context: Context) =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
}
