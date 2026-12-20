package com.godiegh.clipx

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import kotlinx.coroutines.CancellableContinuation
import kotlinx.coroutines.suspendCancellableCoroutine
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import kotlin.coroutines.resume

/** Something only the user can do, requested by the network provider. */
internal sealed interface UserAction {
    /** Show the system Wi-Fi panel. */
    data object EnableWifi : UserAction

    /** Ask for runtime permissions. */
    data class Permissions(val permissions: List<String>) : UserAction
}

internal sealed interface UserActionResult {
    /** The user went through the prompt. The caller must re-check the real state. */
    data object Completed : UserActionResult

    data class Denied(val message: String) : UserActionResult

    /** The prompt could not be shown. */
    data class Unavailable(val message: String) : UserActionResult
}

/**
 * Hands user-mediated steps to [NetworkUserActionActivity] and waits for the
 * outcome. Android only lets an app with a visible window start these
 * screens, so a request made while ClipX is not on screen is refused with a
 * clear message instead of failing silently.
 */
internal object NetworkUserActionBroker {
    private class Pending(
        val action: UserAction,
        val continuation: CancellableContinuation<UserActionResult>,
    ) {
        @Volatile
        var activity: ComponentActivity? = null
    }

    private val pending = ConcurrentHashMap<String, Pending>()

    suspend fun request(context: Context, action: UserAction): UserActionResult {
        val app = context.applicationContext as? ClipxApplication
        if (app == null || !app.isActivityVisible) {
            return UserActionResult.Unavailable(
                "Open ClipX so Android can ask you, then try again.",
            )
        }
        return suspendCancellableCoroutine { continuation ->
            val id = UUID.randomUUID().toString()
            pending[id] = Pending(action, continuation)
            continuation.invokeOnCancellation {
                pending.remove(id)?.activity?.let { a -> a.runOnUiThread { a.finish() } }
            }
            val intent = Intent(app, NetworkUserActionActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                .putExtra(NetworkUserActionActivity.EXTRA_ID, id)
            try {
                app.startActivity(intent)
            } catch (e: Exception) {
                complete(
                    id,
                    UserActionResult.Unavailable("Android would not show the prompt: ${e.message}")
                )
            }
        }
    }

    internal fun actionFor(id: String): UserAction? = pending[id]?.action

    /** Idempotent: only the first result for an id counts. */
    internal fun complete(id: String, result: UserActionResult) {
        val entry = pending.remove(id) ?: return
        if (entry.continuation.isActive) entry.continuation.resume(result)
    }

    internal fun attach(id: String, activity: ComponentActivity) {
        pending[id]?.activity = activity
    }
}

/**
 * Transparent screen that runs one [UserAction] and reports back. It has no
 * UI of its own: the permission dialog or the system Wi-Fi panel is the UI.
 */
class NetworkUserActionActivity : ComponentActivity() {
    private var id: String? = null

    private val permissionLauncher =
        registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { grants ->
            val denied = grants.filterValues { !it }.keys
            finishWith(
                if (denied.isEmpty()) UserActionResult.Completed
                else UserActionResult.Denied("Permission was not granted."),
            )
        }

    private val settingsLauncher =
        registerForActivityResult(ActivityResultContracts.StartActivityForResult()) {
            finishWith(UserActionResult.Completed)
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        id = intent.getStringExtra(EXTRA_ID)
        id?.let { NetworkUserActionBroker.attach(it, this) }
        // After a configuration change the launchers above restore the
        // pending result themselves; do not start the prompt twice.
        if (savedInstanceState != null) return
        val actionId = id ?: return finish()
        when (val action = NetworkUserActionBroker.actionFor(actionId)) {
            null -> finish()
            is UserAction.Permissions -> permissionLauncher.launch(action.permissions.toTypedArray())
            UserAction.EnableWifi -> {
                try {
                    settingsLauncher.launch(Intent(Settings.Panel.ACTION_WIFI))
                } catch (_: ActivityNotFoundException) {
                    (application as ClipxApplication).holdCore("wifi-settings")
                    try {
                        settingsLauncher.launch(Intent(Settings.ACTION_WIFI_SETTINGS))
                    } catch (_: ActivityNotFoundException) {
                        finishWith(UserActionResult.Unavailable("This device has no Wi-Fi settings screen."))
                    }
                }
            }
        }
    }

    private fun finishWith(result: UserActionResult) {
        id?.let { NetworkUserActionBroker.complete(it, result) }
        finish()
    }

    override fun onDestroy() {
        // Closed without an answer (back button, system killed the screen).
        if (isFinishing) {
            id?.let {
                NetworkUserActionBroker.complete(
                    it,
                    UserActionResult.Denied("The prompt was dismissed.")
                )
            }
        }
        super.onDestroy()
    }

    companion object {
        const val EXTRA_ID = "network_action_id"
    }
}
