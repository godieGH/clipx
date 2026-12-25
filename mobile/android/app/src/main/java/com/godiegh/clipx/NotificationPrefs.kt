package com.godiegh.clipx

import android.content.Context
import androidx.core.content.edit

object NotificationPrefs {
    private const val PREFS = "clipx_notifications"
    private const val KEY_TRANSFER_METRICS = "show_transfer_metrics"

    /** Speed and time left in transfer notifications. The Transfers screen always shows them. */
    fun showTransferMetrics(context: Context): Boolean =
        prefs(context).getBoolean(KEY_TRANSFER_METRICS, true)

    fun setShowTransferMetrics(context: Context, show: Boolean) {
        prefs(context).edit { putBoolean(KEY_TRANSFER_METRICS, show) }
    }

    private fun prefs(context: Context) =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
}
