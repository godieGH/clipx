package com.godiegh.clipx

import android.content.Context
import android.content.Intent
import android.provider.Settings
import androidx.core.content.edit
import androidx.core.net.toUri

object FloatingButtonPrefs {
    private const val PREFS = "clipx_floating_button"
    private const val KEY_ENABLED = "enabled"
    private const val KEY_DOCK_RIGHT = "dock_right"
    private const val KEY_Y_FRACTION = "y_fraction"
    private const val KEY_PENDING_ENABLE = "pending_enable_after_permission"

    fun isEnabled(context: Context): Boolean =
        prefs(context).getBoolean(KEY_ENABLED, false)

    /** Until this time the button also shows inside Clipx, right after being turned on. */
    var previewUntil = 0L
        private set

    fun setEnabled(context: Context, enabled: Boolean) {
        if (enabled && !isEnabled(context)) previewUntil =
            android.os.SystemClock.elapsedRealtime() + 5_000
        ClipxLog.i("Settings", "setEnabled enabled=$enabled")
        prefs(context).edit { putBoolean(KEY_ENABLED, enabled) }
    }

    fun canDrawOverlays(context: Context): Boolean = Settings.canDrawOverlays(context)

    /** On only if the user wants it AND Android still allows it. */
    fun isActive(context: Context): Boolean = isEnabled(context) && canDrawOverlays(context)

    fun overlayPermissionIntent(context: Context): Intent =
        Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, "package:${context.packageName}".toUri())
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)

    fun markPendingEnable(context: Context, pending: Boolean) {
        ClipxLog.i("Settings", "markPendingEnable pending=$pending")
        prefs(context).edit { putBoolean(KEY_PENDING_ENABLE, pending) }
    }

    fun consumePendingEnable(context: Context): Boolean {
        val pending = prefs(context).getBoolean(KEY_PENDING_ENABLE, false)
        if (pending) markPendingEnable(context, false)
        return pending
    }

    data class Position(val dockRight: Boolean, val yFraction: Float)

    fun position(context: Context): Position {
        val p = prefs(context)
        return Position(
            dockRight = p.getBoolean(KEY_DOCK_RIGHT, true),
            yFraction = p.getFloat(KEY_Y_FRACTION, 0.45f).coerceIn(0f, 1f),
        )
    }

    fun savePosition(context: Context, position: Position) {
        prefs(context).edit {
            putBoolean(KEY_DOCK_RIGHT, position.dockRight)
            putFloat(KEY_Y_FRACTION, position.yFraction.coerceIn(0f, 1f))
        }
    }

    private fun prefs(context: Context) =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
}