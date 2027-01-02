package com.godiegh.clipx

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit

enum class ThemeMode { SYSTEM, LIGHT, DARK }

/** Same choices and values as desktop (settings/prefs.ts). */
enum class Accent(val label: String, val argb: Long) {
    BLUE("Blue", 0xFF396CD8),
    PINK("Pink", 0xFFC2407A),
    PURPLE("Purple", 0xFF7C5CD6),
    TEAL("Teal", 0xFF0F8F83),
    ORANGE("Orange", 0xFFC2620F),
}

/** App-wide Android settings that the core knows nothing about. */
object AppPrefs {
    private const val PREFS = "clipx_app"
    private const val KEY_THEME = "theme"
    private const val KEY_ACCENT = "accent"
    private const val KEY_START_ON_BOOT = "start_on_boot"

    /** Compose state, so the whole UI follows a change at once. */
    var themeMode by mutableStateOf(ThemeMode.SYSTEM)
        private set

    var accent by mutableStateOf(Accent.BLUE)
        private set

    /** Call once, before any UI is drawn. */
    fun load(context: Context) {
        val saved = prefs(context).getString(KEY_THEME, null)
        themeMode = ThemeMode.entries.firstOrNull { it.name == saved } ?: ThemeMode.SYSTEM
        val savedAccent = prefs(context).getString(KEY_ACCENT, null)
        accent = Accent.entries.firstOrNull { it.name == savedAccent } ?: Accent.BLUE
    }

    fun setAccent(context: Context, value: Accent) {
        prefs(context).edit { putString(KEY_ACCENT, value.name) }
        accent = value
    }

    fun setThemeMode(context: Context, mode: ThemeMode) {
        prefs(context).edit { putString(KEY_THEME, mode.name) }
        themeMode = mode
    }

    fun startOnBoot(context: Context): Boolean =
        prefs(context).getBoolean(KEY_START_ON_BOOT, true)

    fun setStartOnBoot(context: Context, enabled: Boolean) {
        ClipxLog.i("Settings", "setStartOnBoot enabled=$enabled")
        prefs(context).edit { putBoolean(KEY_START_ON_BOOT, enabled) }
    }

    private fun prefs(context: Context) =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
}
