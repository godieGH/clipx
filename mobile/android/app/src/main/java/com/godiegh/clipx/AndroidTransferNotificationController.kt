package com.godiegh.clipx

import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.webkit.MimeTypeMap
import androidx.core.app.NotificationCompat
import androidx.core.content.FileProvider
import androidx.core.net.toUri
import java.util.concurrent.ConcurrentHashMap

/**
 * Owns the system notification for active file transfers. It is fed directly
 * by core events, so the tray notification and the in-app transfer state cannot
 * drift into separate progress lifecycles.
 */
class AndroidTransferNotificationController(private val context: Context) {
    private val notificationManager =
        context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
    private val titles = ConcurrentHashMap<String, String>()

    private class Snapshot(
        val deviceId: String, val deviceName: String, val canPause: Boolean,
        val fileId: String, val fileName: String, val direction: String,
        val done: Long, val total: Long, val state: String, val message: String,
    )

    private val latest = ConcurrentHashMap<String, Snapshot>()

    /**
     * One notification per transfer, not per file: an offer sent to several
     * devices is several transfers that must not share (and overwrite) one
     * notification.
     */
    private fun transferKey(deviceId: String, fileId: String): String = "$deviceId|$fileId"

    private fun notificationId(deviceId: String, fileId: String): Int =
        2000 + (transferKey(deviceId, fileId).hashCode() and 0x7fffffff) % 100000

    private fun titleFromMessage(message: String): String = when {
        message.startsWith("Requesting ") -> message.removePrefix("Requesting ")
        message.startsWith("Receiving ") -> message.removePrefix("Receiving ")
        message.startsWith("Sending ") -> message.removePrefix("Sending ")
        else -> message.ifBlank { "File transfer" }
    }.substringBefore(" · ").ifBlank { "File transfer" }

    /**
     * On a "complete" download event, `message` is whatever
     * ClipboardPlatform.saveFile / saveFileFromPath returned: a
     * content://media/... string on API 29+, or a plain absolute file path
     * on older devices (we write those under getExternalFilesDir). Either
     * way, turn it into a Uri a viewer app can actually open — a bare
     * file:// Uri is blocked by StrictMode past API 24, so the file-path
     * branch has to go through our FileProvider instead.
     */
    private fun openableUriFor(message: String): Uri? {
        if (message.startsWith("content://")) return message.toUri()
        val file = java.io.File(message)
        if (!file.isFile) return null
        return runCatching {
            FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", file)
        }.onFailure { ClipxLog.w("Transfers", "cannot share the saved file", it) }.getOrNull()
    }

    private fun mimeTypeFor(fileName: String): String {
        val ext = fileName.substringAfterLast('.', "").lowercase()
        if (ext.isEmpty()) return "*/*"
        return MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "*/*"
    }

    fun update(
        deviceId: String, deviceName: String, canPause: Boolean, fileId: String,
        fileName: String, direction: String, done: Long, total: Long,
        state: String, message: String,
    ) {
        val key = transferKey(deviceId, fileId)
        val live = state in setOf("requesting", "receiving", "sending", "saving", "paused")
        if (live) latest[key] = Snapshot(
            deviceId,
            deviceName,
            canPause,
            fileId,
            fileName,
            direction,
            done,
            total,
            state,
            message
        )
        else latest.remove(key)

        val app = context.applicationContext as ClipxApplication
        if (app.isActivityVisible && NotificationPrefs.onlyInBackground(context)) {
            notificationManager.cancel(notificationId(deviceId, fileId))
            if (!live) titles.remove(key)
            return
        }
        post(
            deviceId,
            deviceName,
            canPause,
            fileId,
            fileName,
            direction,
            done,
            total,
            state,
            message
        )
    }

    fun showLiveTransfers() = latest.values.forEach {
        post(
            it.deviceId, it.deviceName, it.canPause, it.fileId, it.fileName,
            it.direction, it.done, it.total, it.state, it.message
        )
    }

    fun hideLiveTransfers() = latest.values.forEach {
        notificationManager.cancel(notificationId(it.deviceId, it.fileId))
    }

    fun post(
        deviceId: String,
        deviceName: String,
        canPause: Boolean,
        fileId: String,
        fileName: String,
        direction: String,
        done: Long,
        total: Long,
        state: String,
        message: String,
    ) {
        val key = transferKey(deviceId, fileId)
        val notificationId = notificationId(deviceId, fileId)
        val inProgress =
            state in setOf("requesting", "receiving", "sending", "saving", "paused")
        if (inProgress && !NotificationPrefs.showTransferProgress(context)) {
            notificationManager.cancel(notificationId)
            return
        }
        val percent = if (total > 0L) ((done.toDouble() / total.toDouble()) * 100.0).toInt()
            .coerceIn(0, 100) else 0
        val active =
            state == "requesting" || state == "receiving" || state == "sending" || state == "saving"
        val paused = state == "paused"
        // A paused transfer keeps its notification (and title) so the user can
        // still Resume or Cancel it from the tray.
        val title = if (active || paused) {
            val resolved = fileName.ifBlank { titleFromMessage(message) }
            titles.putIfAbsent(key, resolved) ?: resolved
        } else {
            titles.remove(key) ?: fileName.ifBlank { titleFromMessage(message) }
        }
        val content = when (state) {
            "requesting" -> if (direction == "send") "Sending file" else "Downloading file"
            "receiving" -> "Downloading · $percent%"
            "sending" -> if (done == 0L) "Sending file" else "Sending · $percent%"
            "saving" -> "Saving file…"
            "paused" -> "Paused · $percent%"
            "cancelled" -> if (direction == "send") "Sending cancelled" else "Download cancelled"
            "interrupted" -> if (direction == "send") "Sending interrupted" else "Download interrupted · $percent%"
            "complete" -> if (direction == "send") "Sending finished" else "Download finished"
            "failed" -> "Download failed"
            "expired" -> if (direction == "send") "File offer expired" else "Download expired"
            else -> message
        }

        val metrics =
            if (NotificationPrefs.showTransferMetrics(context)) listOf(
                TransferMetrics.speed(deviceId, fileId, state),
                TransferMetrics.eta(deviceId, fileId, done, total, state),
            ) else emptyList()

        val builder =
            NotificationCompat.Builder(context, ClipxCoreForegroundService.TRANSFER_CHANNEL_ID)
                .setSmallIcon(R.drawable.ic_notification_clipx)
                .setContentTitle(title)
                .setContentText((listOf(content) + metrics).filter { it.isNotEmpty() }
                    .joinToString(" · "))
                .setOnlyAlertOnce(true)
                .setOngoing(active)
                .setAutoCancel(!active && !paused)
        if (deviceName.isNotBlank()) {
            builder.setSubText(if (direction == "send") "To $deviceName" else "From $deviceName")
        }

        if (state == "requesting" || state == "saving") {
            builder.setProgress(0, 0, true)
        } else if (total > 0L) {
            builder.setProgress(100, percent, false)
        }

        // A finished, successfully-saved download gets an "Open" action (and
        // becomes the notification's tap target) that hands the file to
        // whatever viewer the OS resolves for it — an image opens in a
        // gallery/viewer, a PDF in a reader, and so on — instead of just
        // bouncing back into Clipx.
        val downloadedFileUri =
            if (state == "complete" && direction == "download") openableUriFor(message) else null

        if (downloadedFileUri != null) {
            val mimeType = mimeTypeFor(fileName.ifBlank { title })
            val viewIntent = Intent(Intent.ACTION_VIEW).apply {
                setDataAndType(downloadedFileUri, mimeType)
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            val openPendingIntent = PendingIntent.getActivity(
                context,
                notificationId,
                viewIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            builder.setContentIntent(openPendingIntent)
            builder.addAction(R.drawable.ic_notification_clipx, "Open", openPendingIntent)
        } else {
            val openAppIntent = PendingIntent.getActivity(
                context,
                notificationId,
                Intent(context, MainActivity::class.java).apply {
                    flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
                },
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            builder.setContentIntent(openAppIntent)
        }

        addTransferActions(builder, notificationId, deviceId, fileId, direction, state, canPause)

        notificationManager.notify(notificationId, builder.build())
    }

    /**
     * Pause / Resume / Cancel buttons on the transfer notification, for this one
     * transfer (device + file):
     *  - a running transfer can be canceled, and paused when the peer is a
     *    build that supports it (older peers can still transfer and cancel),
     *  - a paused transfer can be resumed or canceled,
     *  - an interrupted download can be resumed (asked for again from where it
     *    stopped).
     * "saving" has none: the bytes have all arrived and only the copy into the
     * public folder is left. The buttons go to the foreground service, which
     * owns the core bridge.
     */
    private fun addTransferActions(
        builder: NotificationCompat.Builder,
        notificationId: Int,
        deviceId: String,
        fileId: String,
        direction: String,
        state: String,
        canPause: Boolean,
    ) {
        val running = state == "requesting" || state == "receiving" || state == "sending"
        fun action(label: String, action: String, slot: Int) {
            builder.addAction(
                0,
                label,
                transferActionIntent(notificationId, deviceId, fileId, direction, action, slot)
            )
        }
        when {
            running -> {
                if (canPause) action("Pause", ClipxCoreForegroundService.ACTION_TRANSFER_PAUSE, 0)
                action("Cancel", ClipxCoreForegroundService.ACTION_TRANSFER_CANCEL, 1)
            }

            state == "paused" -> {
                action("Resume", ClipxCoreForegroundService.ACTION_TRANSFER_RESUME, 2)
                action("Cancel", ClipxCoreForegroundService.ACTION_TRANSFER_CANCEL, 1)
            }

            state == "interrupted" && direction != "send" -> {
                action("Resume", ClipxCoreForegroundService.ACTION_TRANSFER_RESUME, 2)
            }
        }
    }

    private fun transferActionIntent(
        notificationId: Int,
        deviceId: String,
        fileId: String,
        direction: String,
        action: String,
        slot: Int,
    ): PendingIntent {
        val intent = ClipxCoreForegroundService.transferActionIntent(
            context,
            action,
            deviceId,
            fileId,
            direction
        )
        return PendingIntent.getService(
            context,
            notificationId * 4 + slot,
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }
}
