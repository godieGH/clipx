package com.godiegh.clipx

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit

enum class ThemeMode { SYSTEM, LIGHT, DARK }

/** App-wide Android settings that the core knows nothing about. */
object AppPrefs {
    private const val PREFS = "clipx_app"
    private const val KEY_THEME = "theme"
    private const val KEY_START_ON_BOOT = "start_on_boot"

    /** Compose state, so the whole UI follows a change at once. */
    var themeMode by mutableStateOf(ThemeMode.SYSTEM)
        private set

    /** Call once, before any UI is drawn. */
    fun load(context: Context) {
        val saved = prefs(context).getString(KEY_THEME, null)
        themeMode = ThemeMode.entries.firstOrNull { it.name == saved } ?: ThemeMode.SYSTEM
    }

    fun setThemeMode(context: Context, mode: ThemeMode) {
        prefs(context).edit { putString(KEY_THEME, mode.name) }
        themeMode = mode
    }

    fun startOnBoot(context: Context): Boolean =
        prefs(context).getBoolean(KEY_START_ON_BOOT, true)

    fun setStartOnBoot(context: Context, enabled: Boolean) {
        prefs(context).edit { putBoolean(KEY_START_ON_BOOT, enabled) }
    }

    private fun prefs(context: Context) =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
}
