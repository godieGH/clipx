package com.godiegh.clipx

import android.app.Activity
import android.app.Application
import android.os.Bundle
import com.godiegh.clipx.ffi.BridgeService
import com.godiegh.clipx.ffi.initLogging
import com.godiegh.clipx.ui.ClipxSheetController
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first

/**
 * Android application singleton for Clipx.
 *
 * This class owns the app-wide bridge lifecycle, activity visibility state, and
 * the event stream that the Compose UI listens to for device and clipboard
 * updates. It acts as the host-side coordinator between the Rust core and the
 * Android presentation layer.
 */
class ClipxApplication : Application() {
    val sheetController = ClipxSheetController()
    val transferNotifications by lazy { AndroidTransferNotificationController(this) }


    private val unreadClipboardPromptIds = mutableSetOf<String>()

    @Synchronized
    fun markClipboardPromptUnread(promptId: String): Int {
        unreadClipboardPromptIds.add(promptId)
        return unreadClipboardPromptIds.size
    }

    @Synchronized
    fun clearClipboardPrompt(promptId: String): Int {
        unreadClipboardPromptIds.remove(promptId)
        return unreadClipboardPromptIds.size
    }

    @Volatile
    var bridgeService: BridgeService? = null
        private set

    private val _bridge = MutableStateFlow<BridgeService?>(null)

    val bridgeFlow: StateFlow<BridgeService?> = _bridge.asStateFlow()

    @Volatile
    var isActivityVisible: Boolean = false
        private set

    private var startedActivityCount = 0

    /** Set by ClipxCoreForegroundService once clipboardPlatform exists; triggers
     *  a one-shot clipboard check whenever an Activity becomes active again. */
    @Volatile
    var onActiveClipboardCheck: (() -> Unit)? = null

    /** Set by ClipxCoreForegroundService; asks it to show/hide the floating button now. */
    @Volatile
    var floatingButtonSync: (() -> Unit)? = null

    private val _coreEvents = MutableSharedFlow<CoreUiEvent>(extraBufferCapacity = 32)
    val coreEvents: SharedFlow<CoreUiEvent> = _coreEvents.asSharedFlow()

    fun publishCoreEvent(event: CoreUiEvent) {
        _coreEvents.tryEmit(event)
    }

    fun setBridgeService(service: BridgeService?) {
        bridgeService = service
        _bridge.value = service
    }

    suspend fun awaitBridgeService(): BridgeService = _bridge.filterNotNull().first()

    private val holds = java.util.concurrent.ConcurrentHashMap<String, Long>()
    private val mainHandler = android.os.Handler(android.os.Looper.getMainLooper())

    val isCoreHeld: Boolean
        get() {
            val now = android.os.SystemClock.elapsedRealtime()
            holds.entries.removeIf { it.value <= now }
            return holds.isNotEmpty()
        }

    /** Call right before opening a screen the app expects to come back from. */
    fun holdCore(reason: String, maxMs: Long = 5 * 60_000L) {
        holds[reason] = android.os.SystemClock.elapsedRealtime() + maxMs
        // Safety net only: if the user never returns, the core can stop.
        mainHandler.postDelayed(
            { ClipxCoreForegroundService.stopIfNotNeeded(this) }, maxMs + 1_000
        )
    }

    fun clearHolds() {
        holds.clear()
    }

    override fun onCreate() {
        super.onCreate()
        initLogging()
        com.godiegh.clipx.ffi.setLogDir(java.io.File(filesDir, "logs").absolutePath)
        val previousHandler = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, error ->
            ClipxLog.e(
                "Crash",
                "uncaught on ${thread.name} at ${error.stackTrace.firstOrNull()}",
                error
            )
            previousHandler?.uncaughtException(thread, error)
        }
        ClipxLog.i(
            "App",
            "start: Android ${android.os.Build.VERSION.RELEASE} (API ${android.os.Build.VERSION.SDK_INT}), " +
                    "${android.os.Build.MANUFACTURER} ${android.os.Build.MODEL}",
        )
        com.godiegh.clipx.ui.LogLimit.load(this)
        registerActivityLifecycleCallbacks(object : ActivityLifecycleCallbacks {
            private var permissions = ""
            override fun onActivityResumed(activity: android.app.Activity) {
                ClipxLog.d("Screen", "${activity.javaClass.simpleName} resumed")
                val now = "nearbyMissing=${ClipxPermissions.missingNearby(activity)} " +
                        "localNetworkMissing=${ClipxPermissions.missingLocalNetwork(activity)}"
                if (now != permissions) ClipxLog.i("Permissions", "was [$permissions] now [$now]")
                permissions = now
            }

            override fun onActivityPaused(activity: android.app.Activity) {
                ClipxLog.d("Screen", "${activity.javaClass.simpleName} paused")
            }

            override fun onActivityCreated(
                activity: android.app.Activity,
                state: android.os.Bundle?
            ) {
            }

            override fun onActivityStarted(activity: android.app.Activity) {}
            override fun onActivityStopped(activity: android.app.Activity) {}
            override fun onActivitySaveInstanceState(
                activity: android.app.Activity,
                state: android.os.Bundle
            ) {
            }

            override fun onActivityDestroyed(activity: android.app.Activity) {}
        })
        AppPrefs.load(this)
        registerActivityLifecycleCallbacks(object : ActivityLifecycleCallbacks {

            override fun onActivityCreated(
                activity: Activity,
                savedInstanceState: Bundle?,
            ) = Unit

            override fun onActivityStarted(activity: Activity) {
                startedActivityCount++
                isActivityVisible = startedActivityCount > 0
                floatingButtonSync?.invoke()
                if (NotificationPrefs.onlyInBackground(this@ClipxApplication)) {
                    transferNotifications.hideLiveTransfers()
                }
            }

            override fun onActivityResumed(activity: Activity) {
                isActivityVisible = startedActivityCount > 0

                /*
                 * A resume covers both returning from background and returning from
                 * another window. Keep the existing one-shot clipboard check.
                 */
                onActiveClipboardCheck?.invoke()
                if (activity is MainActivity) holds.clear()
            }

            override fun onActivityPaused(activity: Activity) = Unit

            override fun onActivityStopped(activity: Activity) {
                startedActivityCount = (startedActivityCount - 1).coerceAtLeast(0)
                isActivityVisible = startedActivityCount > 0
                floatingButtonSync?.invoke()

                /*
                 * Only stop the Core when the last Clipx Activity has disappeared.
                 *
                 * If Background Sync is ON, stopIfNotNeeded() does nothing.
                 *
                 * If Background Sync is OFF, this releases the Core now that the
                 * UI no longer needs it.
                 */
                if (startedActivityCount == 0) {
                    transferNotifications.showLiveTransfers()
                    ClipxCoreForegroundService.stopIfNotNeeded(
                        activity.applicationContext,
                    )
                }
            }

            override fun onActivitySaveInstanceState(
                activity: Activity,
                outState: Bundle,
            ) = Unit

            override fun onActivityDestroyed(activity: Activity) = Unit
        })
    }
}

/**
 * Events pushed from the Rust core into the Android UI state layer.
 *
 * These are converted into Compose state updates such as refreshing paired
 * devices, update clipboard history, or showing file-transfer progress.
 */
sealed interface CoreUiEvent {
    data object DevicesChanged : CoreUiEvent
    data object ClipboardChanged : CoreUiEvent
    data class PairingChanged(val deviceId: String, val state: Int, val message: String) :
        CoreUiEvent

    data class FileTransferChanged(
        val entryId: String,
        val fileId: String,
        val fileName: String,
        val direction: String,
        val done: Long,
        val total: Long,
        val state: String,
        val message: String,
        val deviceId: String = "",
        val deviceName: String = "",
        val canPause: Boolean = false
    ) : CoreUiEvent
}
