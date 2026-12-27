package com.godiegh.clipx

import android.annotation.SuppressLint
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.wifi.WifiNetworkSuggestion
import android.os.Build
import android.provider.Settings
import androidx.core.content.edit

/**
 * How this phone joins a network it scanned.
 *
 *  - [ASK]: ask each time.
 *  - [CLIPX]: Clipx joins it itself, for Clipx only.
 *  - [ANDROID]: hand it to Android's own "save network" screen, so the phone
 *    joins like it does from Wi-Fi settings.
 */
enum class JoinMode { ASK, CLIPX, ANDROID }

internal fun joinModeOf(name: String?): JoinMode =
    JoinMode.values().firstOrNull { it.name == name } ?: JoinMode.ASK

object JoinModePrefs {
    private const val PREFS = "clipx_join_mode"
    private const val KEY = "mode"

    fun get(context: Context): JoinMode =
        joinModeOf(context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(KEY, null))

    fun set(context: Context, mode: JoinMode) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { putString(KEY, mode.name) }
    }
}

/** Android's own save screen needs Android 11. Older phones always join with Clipx. */
internal fun systemSaveSupported(): Boolean = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R

/**
 * The system screen that asks the user to save a network. Only used once
 * [systemSaveSupported] said yes, which lint cannot see.
 */
@SuppressLint("NewApi")
internal fun saveNetworkIntent(ssid: String, passphrase: String): Intent {
    val suggestion = WifiNetworkSuggestion.Builder().setSsid(ssid).apply {
        if (passphrase.isNotEmpty()) setWpa2Passphrase(passphrase)
    }.build()
    return Intent(Settings.ACTION_WIFI_ADD_NETWORKS)
        .putParcelableArrayListExtra(Settings.EXTRA_WIFI_NETWORK_LIST, arrayListOf(suggestion))
}

/** What to tell the user after the save screen closed. Null when they just cancelled. */
@SuppressLint("NewApi")
internal fun saveResultMessage(resultCode: Int, data: Intent?, ssid: String): String? {
    if (resultCode == Activity.RESULT_CANCELED) return null
    val code = if (systemSaveSupported()) {
        data?.getIntegerArrayListExtra(Settings.EXTRA_WIFI_NETWORK_RESULT_LIST)?.firstOrNull()
    } else null
    return when (code) {
        Settings.ADD_WIFI_RESULT_SUCCESS ->
            "Saved \"$ssid\". If your phone does not switch to it, pick it in your Wi-Fi list."

        Settings.ADD_WIFI_RESULT_ALREADY_EXISTS ->
            "\"$ssid\" is already saved on this phone. Pick it in your Wi-Fi list."

        else -> "Android did not save the network."
    }
}
