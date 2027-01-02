package com.godiegh.clipx

import android.util.Log
import com.godiegh.clipx.ffi.AppLogLevel
import com.godiegh.clipx.ffi.appLog

/**
 * App logging, shared with the core's subscriber (logcat and Diagnostics).
 * v: high volume, logcat only. d: enough to solve a problem. i: milestones.
 * w: something is off but the app carries on. e: broken, needs attention.
 */
object ClipxLog {
    fun v(tag: String, message: String, error: Throwable? = null) =
        write(AppLogLevel.TRACE, tag, message, error)

    fun d(tag: String, message: String, error: Throwable? = null) =
        write(AppLogLevel.DEBUG, tag, message, error)

    fun i(tag: String, message: String, error: Throwable? = null) =
        write(AppLogLevel.INFO, tag, message, error)

    fun w(tag: String, message: String, error: Throwable? = null) =
        write(AppLogLevel.WARN, tag, message, error)

    fun e(tag: String, message: String, error: Throwable? = null) =
        write(AppLogLevel.ERROR, tag, message, error)

    private fun write(level: AppLogLevel, tag: String, message: String, error: Throwable?) {
        val text =
            if (error == null) message else "$message: ${error.javaClass.simpleName}: ${error.message}"
        runCatching { appLog(level, tag, text) }.onFailure { Log.w(tag, text) }
        // The stack trace goes to logcat only.
        if (error != null) Log.d(tag, message, error)
    }
}
