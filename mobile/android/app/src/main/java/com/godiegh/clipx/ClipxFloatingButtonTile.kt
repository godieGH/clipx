package com.godiegh.clipx

import android.app.PendingIntent
import android.content.Intent
import android.graphics.drawable.Icon
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService

class ClipxFloatingButtonTile : TileService() {

    override fun onStartListening() {
        super.onStartListening()
        updateTile()
    }

    override fun onClick() {
        super.onClick()
        when {
            FloatingButtonPrefs.isActive(this) ->
                ClipxCoreForegroundService.disableFloatingButton(this)

            !FloatingButtonPrefs.canDrawOverlays(this) -> {
                FloatingButtonPrefs.markPendingEnable(this, true)
                openAndCollapse(FloatingButtonPrefs.overlayPermissionIntent(this))
            }

            else -> runCatching { ClipxCoreForegroundService.enableFloatingButton(this) }
        }
        updateTile()
    }

    @Suppress("DEPRECATION")
    private fun openAndCollapse(intent: Intent) {
        if (Build.VERSION.SDK_INT >= 34) {
            startActivityAndCollapse(
                PendingIntent.getActivity(
                    this, 0, intent,
                    PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
                ),
            )
        } else {
            startActivityAndCollapse(intent)
        }
    }

    private fun updateTile() {
        val tile = qsTile ?: return
        tile.icon = Icon.createWithResource(this, R.drawable.ic_notification_clipx)
        tile.label = "Clipx Floating Button"
        tile.state =
            if (FloatingButtonPrefs.isActive(this)) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
        tile.updateTile()
    }
}