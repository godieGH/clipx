package com.godiegh.clipx

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.os.Build
import android.os.IBinder
import android.os.Process
import android.provider.Settings
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import androidx.core.content.edit
import androidx.core.net.toUri
import com.godiegh.clipx.ffi.BridgeService
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking

class ClipxCoreForegroundService : Service() {
    companion object {
        private const val CHANNEL_ID = "clipx_core"
        private const val NOTIFICATION_ID = 1001

        const val PROMPT_CHANNEL_ID = "clipx_prompts"
        const val TRANSFER_CHANNEL_ID = "clipx_transfers"

        private const val ACTION_KILL_CLIPX =
            "com.godiegh.clipx.action.KILL_PROCESS"

        /** Buttons on a file-transfer notification (see AndroidTransferNotificationController). */
        const val ACTION_TRANSFER_PAUSE = "com.godiegh.clipx.action.TRANSFER_PAUSE"
        const val ACTION_TRANSFER_RESUME = "com.godiegh.clipx.action.TRANSFER_RESUME"
        const val ACTION_TRANSFER_CANCEL = "com.godiegh.clipx.action.TRANSFER_CANCEL"
        private const val EXTRA_FILE_ID = "com.godiegh.clipx.extra.FILE_ID"
        private const val EXTRA_DEVICE_ID = "com.godiegh.clipx.extra.DEVICE_ID"
        private const val EXTRA_DIRECTION = "com.godiegh.clipx.extra.DIRECTION"
        private val TRANSFER_ACTIONS =
            setOf(ACTION_TRANSFER_PAUSE, ACTION_TRANSFER_RESUME, ACTION_TRANSFER_CANCEL)

        /**
         * Intent for a transfer notification button. A transfer is one file going to
         * or from one device, so both ids travel with it. The data Uri makes the
         * intent unique per transfer and action, so two transfers never share one
         * PendingIntent (extras are ignored when Android compares intents).
         */
        fun transferActionIntent(
            context: android.content.Context,
            action: String,
            deviceId: String,
            fileId: String,
            direction: String,
        ): Intent =
            Intent(context, ClipxCoreForegroundService::class.java).apply {
                this.action = action
                data = "clipx-transfer://${android.net.Uri.encode(deviceId)}/${
                    android.net.Uri.encode(fileId)
                }/$action".toUri()
                putExtra(EXTRA_FILE_ID, fileId)
                putExtra(EXTRA_DEVICE_ID, deviceId)
                putExtra(EXTRA_DIRECTION, direction)
            }

        /*
         * User preference:
         * whether Clipx should keep its Core running in the background.
         *
         * Keep the same preference file/key used by the first implementation
         * so an existing installed debug build keeps its current setting.
         */
        private const val CORE_PREFS = "clipx_core_state"
        private const val KEY_BACKGROUND_SYNC_ENABLED = "enabled"

        fun isBackgroundSyncEnabled(
            context: android.content.Context,
        ): Boolean =
            context.getSharedPreferences(
                CORE_PREFS,
                MODE_PRIVATE,
            ).getBoolean(
                KEY_BACKGROUND_SYNC_ENABLED,
                true,
            )

        private fun setBackgroundSyncEnabledPreference(
            context: android.content.Context,
            enabled: Boolean,
        ) {
            context.getSharedPreferences(
                CORE_PREFS,
                MODE_PRIVATE,
            )
                .edit {
                    putBoolean(
                        KEY_BACKGROUND_SYNC_ENABLED,
                        enabled,
                    )
                }
        }

        private fun requestQuickSettingsTileUpdate(
            context: android.content.Context,
        ) {
            android.service.quicksettings.TileService.requestListeningState(
                context,
                android.content.ComponentName(
                    context,
                    ClipxQuickSettingsTile::class.java,
                ),
            )
        }

        /**
         * Starts the Core without changing the user's Background Sync setting.
         *
         * Used when:
         * - Clipx UI needs the Core
         * - refresh/restart needs the Core
         */
        fun start(context: android.content.Context) {
            val intent = Intent(
                context,
                ClipxCoreForegroundService::class.java,
            )

            ContextCompat.startForegroundService(context, intent)
        }

        /**
         * Enables Background Sync and starts the Core.
         */
        fun enableBackgroundSync(
            context: android.content.Context,
        ) {
            setBackgroundSyncEnabledPreference(
                context,
                true,
            )

            try {
                start(context)
            } catch (t: Throwable) {
                // If Android rejects the foreground-service start immediately,
                // don't leave the preference saying that Background Sync is ON.
                setBackgroundSyncEnabledPreference(
                    context,
                    false,
                )
                ClipxLog.e("Service", "Android refused to start the service", t)
                throw t
            }

            requestQuickSettingsTileUpdate(context)
        }

        /**
         * Disables Background Sync.
         *
         * If the Clipx UI is still visible, the Core remains running because
         * the UI still needs the BridgeService.
         *
         * If the UI is not visible, the Core is stopped.
         */
        fun disableBackgroundSync(
            context: android.content.Context,
        ) {
            setBackgroundSyncEnabledPreference(
                context,
                false,
            )

            requestQuickSettingsTileUpdate(context)
            stopIfNotNeeded(context)
        }

        internal fun requestFloatingTileUpdate(context: android.content.Context) {
            android.service.quicksettings.TileService.requestListeningState(
                context,
                android.content.ComponentName(context, ClipxFloatingButtonTile::class.java),
            )
        }

        /** Returns false (and changes nothing) if the overlay permission isn't granted. */
        fun enableFloatingButton(context: android.content.Context): Boolean {
            if (!FloatingButtonPrefs.canDrawOverlays(context)) return false
            FloatingButtonPrefs.setEnabled(context, true)
            try {
                start(context)
            } catch (t: Throwable) {
                FloatingButtonPrefs.setEnabled(context, false)
                ClipxLog.e("Service", "Android refused to start the service", t)
                throw t
            }
            requestFloatingTileUpdate(context)
            return true
        }

        fun disableFloatingButton(context: android.content.Context) {
            FloatingButtonPrefs.setEnabled(context, false)
            (context.applicationContext as ClipxApplication).floatingButtonSync?.invoke()
            requestFloatingTileUpdate(context)
            stopIfNotNeeded(context)
        }

        /**
         * Stops the Core only when:
         * - Background Sync is disabled, and
         * - no Clipx Activity is visible.
         */
        fun stopIfNotNeeded(
            context: android.content.Context,
        ) {
            val app =
                context.applicationContext as ClipxApplication

            if (
                !isBackgroundSyncEnabled(context) &&
                !FloatingButtonPrefs.isActive(context) &&
                !app.isActivityVisible &&
                !app.isCoreHeld
            ) {
                app.setBridgeService(null)

                context.stopService(
                    Intent(
                        context,
                        ClipxCoreForegroundService::class.java,
                    ),
                )
            }
        }
    }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private lateinit var bridgeService: BridgeService
    private lateinit var clipboardPlatform: AndroidClipboardPlatform
    private lateinit var notificationPlatform: AndroidNotificationPlatform
    private lateinit var networkPlatform: AndroidNetworkPlatform
    private lateinit var eventListener: AndroidCoreEventListener
    private var listening = false
    private var coreStarted = false
    private var cleanedUp = false

    private var floatingButton: FloatingClipButtonController? = null

    private val floatingHandler = android.os.Handler(android.os.Looper.getMainLooper())

    private fun syncFloatingButton() {
        if (FloatingButtonPrefs.isEnabled(this) && !FloatingButtonPrefs.canDrawOverlays(this)) {
            FloatingButtonPrefs.setEnabled(this, false)   // permission was revoked
            requestFloatingTileUpdate(this)
        }
        if (FloatingButtonPrefs.isActive(this)) {
            val controller = floatingButton
                ?: FloatingClipButtonController(
                    this,
                    clipboardPlatform,
                    scope
                ).also { floatingButton = it }
            val preview =
                FloatingButtonPrefs.previewUntil - android.os.SystemClock.elapsedRealtime()
            val inApp = (application as ClipxApplication).isActivityVisible
            if (!inApp || preview > 0) controller.show() else controller.hide()
            floatingHandler.removeCallbacksAndMessages(null)
            if (inApp && preview > 0) floatingHandler.postDelayed({ syncFloatingButton() }, preview)
        } else {
            floatingButton?.hide()
            floatingButton = null
        }
    }

    override fun onConfigurationChanged(newConfig: android.content.res.Configuration) {
        super.onConfigurationChanged(newConfig)
        floatingButton?.onConfigurationChanged()
    }

    override fun onCreate() {
        super.onCreate()
        ClipxLog.i("Service", "created")
        createNotificationChannel()
        startForeground(NOTIFICATION_ID, buildNotification())

        bridgeService = BridgeService()
        clipboardPlatform = AndroidClipboardPlatform(this, bridgeService)
        notificationPlatform = AndroidNotificationPlatform(this, bridgeService)
        networkPlatform = AndroidNetworkPlatform(this)
        eventListener = AndroidCoreEventListener(application as ClipxApplication)
        (application as ClipxApplication).onActiveClipboardCheck =
            { clipboardPlatform.checkClipboardNow() }
        (application as ClipxApplication).floatingButtonSync = {
            android.os.Handler(android.os.Looper.getMainLooper()).post { syncFloatingButton() }
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        ClipxLog.d(
            "Service",
            "start command: ${intent?.action ?: "none"}, core started: $coreStarted"
        )
        if (intent?.action == ACTION_KILL_CLIPX) {
            disableBackgroundSync(this)
            stopCoreAndSelf(wait = true)
            stopSelfResult(startId)
            Process.killProcess(Process.myPid())
            return START_NOT_STICKY
        }
        val transferFileId = intent?.getStringExtra(EXTRA_FILE_ID)
        if (intent?.action in TRANSFER_ACTIONS && transferFileId != null && coreStarted) {
            // A notification button. If the core is not running there is no
            // transfer to act on, so that case just falls through to startup.
            // Act on this one transfer (device + file); an offer may be going to
            // several devices at once.
            val transferDeviceId =
                intent.getStringExtra(EXTRA_DEVICE_ID)?.takeIf { it.isNotBlank() }
            val sending = intent.getStringExtra(EXTRA_DIRECTION) == "send"
            scope.launch {
                runCatching {
                    when (intent.action) {
                        ACTION_TRANSFER_PAUSE -> bridgeService.pauseTransfer(
                            transferFileId,
                            transferDeviceId
                        )

                        ACTION_TRANSFER_CANCEL -> bridgeService.cancelTransfer(
                            transferFileId,
                            transferDeviceId
                        )
                        // A paused upload asks the receiver to continue. A
                        // paused or interrupted download is a normal download
                        // request: the core continues from the kept partial data.
                        else ->
                            if (sending) bridgeService.resumeTransfer(
                                transferFileId,
                                transferDeviceId
                            )
                            else bridgeService.downloadClipboardFile(transferFileId)
                    }
                }.onFailure { ClipxLog.w("Service", "transfer action ${intent.action} failed", it) }
            }
            return START_STICKY
        }
        if (!listening) {
            clipboardPlatform.startListening()
            listening = true
        }

        syncFloatingButton()

        if (coreStarted) {
            return START_STICKY
        }
        coreStarted = true

        scope.launch {
            bridgeService.start(
                dataDir = noBackupFilesDir.absolutePath,
                deviceName = resolveDeviceName(),
                clipboard = clipboardPlatform,
                notifier = notificationPlatform,
                network = networkPlatform,
                guidance = AndroidNetworkGuidanceListener(),
                event = eventListener,
            )
            // Only now are the Rust command channels actually wired. If the
            // Activity resumed while the service was starting, its lifecycle
            // callback may already have fired; re-check after the core is
            // ready so that clipboard changes made in another app are not lost.
            val app = application as ClipxApplication
            app.setBridgeService(bridgeService)
            runCatching { bridgeService.getIdentity() }
                .onSuccess { networkPlatform.p2pFingerprint = it.fingerprint }
                .onFailure { ClipxLog.w("Service", "could not read identity after start", it) }
            if (app.isActivityVisible && AndroidClipboardPlatform.isAutoSyncOnResumeEnabled(this@ClipxCoreForegroundService)) {
                clipboardPlatform.checkClipboardNow()
            }
        }

        return START_STICKY
    }

    override fun onTaskRemoved(rootIntent: Intent?) {
        // Keep the core running when the app is removed from Recents.
        // The core is stopped explicitly by the user, unless overridden by user settings.
        // stopCoreAndSelf()
        super.onTaskRemoved(rootIntent)
        ClipxLog.i("Service", "app removed from Recents")

        // Clear any active holds when the user leaves the held screen and returns
        // to the Android Home screen without resuming the app.
        // This indicates that the user has left the session, so there is no need
        // to wait for the hold timeout.
        (application as ClipxApplication).clearHolds()
        // does nothing while background sync is on
        stopIfNotNeeded(this)
    }

    override fun onDestroy() {
        ClipxLog.i("Service", "destroyed")
        floatingHandler.removeCallbacksAndMessages(null)
        floatingButton?.hide()
        floatingButton = null
        (application as ClipxApplication).floatingButtonSync = null
        coreStarted = false
        listening = false
        stopCoreAndSelf(wait = true)
        scope.cancel()
        super.onDestroy()
    }

    private fun clearBridgeIfOwned(app: ClipxApplication) {
        if (app.bridgeService === bridgeService) app.setBridgeService(null)
    }

    private fun stopCoreAndSelf(wait: Boolean = false) {
        if (cleanedUp) return
        cleanedUp = true
        if (listening) {
            clipboardPlatform.stopListening()
            listening = false
        }

        (application as ClipxApplication).onActiveClipboardCheck = null

        if (wait) {
            if (::bridgeService.isInitialized) runBlocking { bridgeService.stop() }
            clearBridgeIfOwned(application as ClipxApplication)
            return
        }

        scope.launch {
            if (::bridgeService.isInitialized) bridgeService.stop()
            clearBridgeIfOwned(application as ClipxApplication)
            stopSelf()
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun buildNotification(): Notification {
        val pendingIntent = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val killIntent = Intent(this, ClipxCoreForegroundService::class.java).apply {
            action = ACTION_KILL_CLIPX
        }
        val killPendingIntent = PendingIntent.getService(
            this,
            1002,
            killIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_notification_clipx)
            .setContentTitle("Clipx")
            .setContentText("Clipboard synchronization is running")
            .setContentIntent(pendingIntent)
            .addAction(R.drawable.ic_notification_clipx, "Kill Clipx", killPendingIntent)
            .setOngoing(true)
            .build()
    }

    private fun createNotificationChannel() {
        val manager = getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(
            NotificationChannel(
                CHANNEL_ID,
                "Clipx core service",
                NotificationManager.IMPORTANCE_LOW,
            ).apply { setShowBadge(false) },
        )
        manager.createNotificationChannel(
            NotificationChannel(
                PROMPT_CHANNEL_ID,
                "Clipx requests",
                NotificationManager.IMPORTANCE_HIGH,
            ).apply { setShowBadge(true) },
        )
        manager.createNotificationChannel(
            NotificationChannel(
                TRANSFER_CHANNEL_ID,
                "Clipx transfers",
                NotificationManager.IMPORTANCE_LOW,
            ).apply { setShowBadge(true) },
        )
    }

    private fun resolveDeviceName(): String {
        val settingsName = Settings.Global.getString(contentResolver, Settings.Global.DEVICE_NAME)
        return if (!settingsName.isNullOrBlank()) settingsName else Build.MODEL
    }
}
