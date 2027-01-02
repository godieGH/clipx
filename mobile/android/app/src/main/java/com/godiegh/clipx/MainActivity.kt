package com.godiegh.clipx

import android.Manifest
import android.app.AlertDialog
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import com.godiegh.clipx.ui.ClipxApp
import com.godiegh.clipx.ui.theme.ClipxTheme

/**
 * Application entry point for the Android UI.
 *
 * This activity boots the Jetpack Compose shell, requests notification
 * permissions when required, handles shared-text/file intents, and starts the
 * background Clipx service once the user returns to the app.
 */
class MainActivity : ComponentActivity() {
    private val coreViewModel: ClipxCoreViewModel by viewModels {
        object : ViewModelProvider.Factory {
            @Suppress("UNCHECKED_CAST")
            override fun <T : ViewModel> create(modelClass: Class<T>): T =
                ClipxCoreViewModel(application as ClipxApplication) as T
        }
    }

    /**
     * Initializes the activity, configures edge-to-edge UI, and prepares the
     * app for share-intent payloads.
     */
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        ClipxLog.d("Activity", "created, restored: ${savedInstanceState != null}")
        // Local network access and notifications are asked at launch.
        // Nearby-device permissions are asked for by the feature that needs them.
        if (savedInstanceState == null) {
            if (ClipxPermissions.missingLocalNetwork(this)) {
                requestPermissions(arrayOf(Manifest.permission.ACCESS_LOCAL_NETWORK), 101)
            } else {
                explainNotifications()
            }
        }
        enableEdgeToEdge()
        handleShareIntent(intent)
        setContent {
            ClipxTheme {
                CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.onSurface) {
                    ClipxApp(coreViewModel)
                }
            }
        }
    }

    private fun explainNotifications() {
        if (Build.VERSION.SDK_INT < 33 ||
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) ==
            PackageManager.PERMISSION_GRANTED ||
            ClipxPermissions.notificationsAsked(this)
        ) return
        AlertDialog.Builder(this, android.R.style.Theme_DeviceDefault_Dialog_Alert)
            .setTitle("Stay informed")
            .setMessage(
                "Allow notifications so Clipx can show transfer progress and tell you when " +
                        "devices send you something. Clipx still works if you say no, but " +
                        "you may miss requests while it is in the background."
            )
            .setPositiveButton("Continue") { _, _ ->
                ClipxPermissions.markNotificationsAsked(this)
                requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 100)
            }
            .setNegativeButton("Not now") { _, _ ->
                ClipxPermissions.markNotificationsAsked(this)
            }
            .show()
    }

    private fun explainLocalNetwork() {
        AlertDialog.Builder(this, android.R.style.Theme_DeviceDefault_Dialog_Alert)
            .setTitle("Local network access needed")
            .setMessage("Clipx can't find or connect to your devices without it. Allow “Nearby devices” in Settings.")
            .setPositiveButton("Open settings") { _, _ ->
                startActivity(
                    Intent(
                        android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                        android.net.Uri.fromParts("package", packageName, null),
                    )
                )
            }
            .setNegativeButton("Not now") { _, _ -> explainNotifications() }
            .show()
    }

    override fun onStart() {
        super.onStart()
        ClipxLog.d("Activity", "visible")
        // The core only says things about the network while someone can see them.
        coreViewModel.setUiVisible(true)
    }

    override fun onStop() {
        ClipxLog.d("Activity", "hidden")
        coreViewModel.setUiVisible(false)
        super.onStop()
    }

    override fun onPostResume() {
        super.onPostResume()

        /*
         * The UI needs the Core while Clipx is open.
         *
         * start() deliberately does NOT change Background Sync preference.
         * Therefore, opening Clipx cannot silently turn the user's Quick
         * Settings choice back ON.
         */
        ClipxCoreForegroundService.start(this)
        coreViewModel.refreshFloatingButtonState(this)
    }

    @Deprecated(
        "This method has been deprecated in favor of using the Activity Result API\n" +
                "      which brings increased type safety via an {@link ActivityResultContract} and the prebuilt\n" +
                "      contracts for common intents available in\n" +
                "      {@link androidx.activity.result.contract.ActivityResultContracts}, provides hooks for\n" +
                "      testing, and allow receiving results in separate, testable classes independent from your\n" +
                "      activity. Use\n" +
                "      {@link #registerForActivityResult(ActivityResultContract, ActivityResultCallback)} passing\n" +
                "      in a {@link RequestMultiplePermissions} object for the {@link ActivityResultContract} and\n" +
                "      handling the result in the {@link ActivityResultCallback#onActivityResult(Object) callback}."
    )
    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<String>,
        grantResults: IntArray,
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == 101) {
            if (ClipxPermissions.missingLocalNetwork(this)) explainLocalNetwork()
            else explainNotifications()
        }
        // Lets the service post its notification now that it may.
        ClipxCoreForegroundService.start(this)
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) {
            (application as ClipxApplication).onActiveClipboardCheck?.invoke()
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleShareIntent(intent)
    }

    /**
     * Consumes Android share intents and forwards the payload into the core view model.
     */
    private fun handleShareIntent(intent: Intent?) {
        if (intent?.action != Intent.ACTION_SEND && intent?.action != Intent.ACTION_SEND_MULTIPLE) return
        val uris = buildList {
            intent.getParcelableExtra<android.net.Uri>(Intent.EXTRA_STREAM)?.let(::add)
            intent.getParcelableArrayListExtra<android.net.Uri>(Intent.EXTRA_STREAM)
                ?.let { addAll(it) }
            intent.clipData?.let { clip ->
                for (i in 0 until clip.itemCount) clip.getItemAt(i).uri?.let(
                    ::add
                )
            }
        }.distinct()
        if (uris.isNotEmpty()) coreViewModel.enqueueFiles(this, uris)
        else intent.getStringExtra(Intent.EXTRA_TEXT)?.let(coreViewModel::enqueueSharedText)
        if (uris.isNotEmpty()) coreViewModel.openSharedSync()
    }
}
