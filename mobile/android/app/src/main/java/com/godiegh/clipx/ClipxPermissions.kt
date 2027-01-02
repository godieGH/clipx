package com.godiegh.clipx

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.net.wifi.WifiManager
import android.net.wifi.p2p.WifiP2pManager
import android.os.Build
import androidx.core.content.edit

/** True when this device can do real Wi-Fi Direct P2P (not merely host a group). */
fun isWifiDirectP2pSupported(context: Context): Boolean {
    val wifi = context.getSystemService(Context.WIFI_SERVICE) as? WifiManager ?: return false
    return context.packageManager.hasSystemFeature(PackageManager.FEATURE_WIFI_DIRECT) &&
            context.getSystemService(Context.WIFI_P2P_SERVICE) is WifiP2pManager &&
            wifi.isP2pSupported
}

/** Which runtime permissions Clipx needs, and what to tell the user about them. */
object ClipxPermissions {
    private const val PREFS = "clipx_permissions"
    private const val KEY_NEARBY_ASKED = "nearby_asked"
    private const val KEY_NEARBY_DECLINED = "nearby_declined"
    private const val KEY_NOTIFICATIONS_ASKED = "notifications_asked"

    private fun prefs(context: Context) =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /** Android 12 requires coarse and fine location to be requested together. */
    fun nearby(): List<String> =
        if (Build.VERSION.SDK_INT >= 33) listOf(Manifest.permission.NEARBY_WIFI_DEVICES)
        else listOf(
            Manifest.permission.ACCESS_FINE_LOCATION,
            Manifest.permission.ACCESS_COARSE_LOCATION,
        )

    fun missingNearby(context: Context): List<String> = nearby().filter {
        context.checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED
    }

    val nearbyTitle: String
        get() = if (Build.VERSION.SDK_INT >= 33) "Find nearby devices" else "Location permission"

    val nearbyExplanation: String
        get() = if (Build.VERSION.SDK_INT >= 37) {
            "Allow “Nearby devices” so Clipx can find and connect to devices around you and " +
                    "create a network to share. Without it, Clipx may not find devices, even " +
                    "on the same Wi-Fi."
        } else if (Build.VERSION.SDK_INT >= 33) {
            "Allow “Nearby devices” so Clipx can connect to devices around you and create " +
                    "a network to share. Without it, Wi-Fi Direct and network sharing don’t work. " +
                    "Devices already on your Wi-Fi still appear."
        } else {
            "On this version of Android, finding devices over Wi-Fi Direct and creating a " +
                    "network require the Location permission. Clipx does not track where you are. " +
                    "Without it, those features don’t work. Devices already on your Wi-Fi still appear."
        }

    fun nearbyAsked(context: Context) = prefs(context).getBoolean(KEY_NEARBY_ASKED, false)

    fun nearbyDeclined(context: Context) = prefs(context).getBoolean(KEY_NEARBY_DECLINED, false)

    fun setNearbyResult(context: Context, granted: Boolean) {
        ClipxLog.i("Settings", "setNearbyResult granted=$granted")
        prefs(context).edit { putBoolean(KEY_NEARBY_DECLINED, !granted) }
    }

    fun markNearbyAsked(context: Context) {
        ClipxLog.i("Settings", "markNearbyAsked")
        prefs(context).edit { putBoolean(KEY_NEARBY_ASKED, true) }
    }

    /** Lets the next visit to a feature ask again, after the user tapped Allow. */
    fun clearNearbyDeclined(context: Context) = setNearbyResult(context, true)

    fun notificationsAsked(context: Context) =
        prefs(context).getBoolean(KEY_NOTIFICATIONS_ASKED, false)

    fun markNotificationsAsked(context: Context) {
        ClipxLog.i("Settings", "markNotificationsAsked")
        prefs(context).edit { putBoolean(KEY_NOTIFICATIONS_ASKED, true) }
    }

    fun missingLocalNetwork(context: Context): Boolean =
        Build.VERSION.SDK_INT >= 37 &&
                context.checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK) !=
                PackageManager.PERMISSION_GRANTED
}
