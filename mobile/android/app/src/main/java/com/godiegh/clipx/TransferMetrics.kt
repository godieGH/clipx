package com.godiegh.clipx

import android.os.SystemClock
import com.godiegh.clipx.ui.transferSizeLabel
import java.util.concurrent.ConcurrentHashMap

/**
 * Speed and time left per transfer. Follows the desktop app's rules
 * (apply_speed in nc_store.rs, transferSpeed/transferEta in logic.ts) so both
 * show the same numbers for the same progress.
 */
object TransferMetrics {
    private data class Sample(val ms: Long, val done: Long, val bps: Long)

    private val samples = ConcurrentHashMap<String, Sample>()

    private fun isMoving(state: String) = state == "receiving" || state == "sending"

    /** Call once per core transfer event, before anything reads the numbers. */
    fun record(deviceId: String, fileId: String, done: Long, state: String) {
        val key = transferKey(deviceId, fileId)
        if (!isMoving(state)) {
            samples.remove(key)
            return
        }
        val now = SystemClock.elapsedRealtime()
        samples.compute(key) { _, p ->
            // First sample, or a fresh attempt: start over.
            if (p == null || done < p.done) return@compute Sample(now, done, 0L)
            val dt = now - p.ms
            // Too soon for a stable number: keep the old sample and speed.
            if (dt < 500L) return@compute p
            val instant = (done - p.done) * 1000L / dt
            // Smoothing (30% new, 70% old) so the number doesn't jitter.
            val bps = if (p.bps == 0L) instant else (instant * 3L + p.bps * 7L) / 10L
            Sample(now, done, bps)
        }
    }

    private fun bps(deviceId: String, fileId: String): Long =
        samples[transferKey(deviceId, fileId)]?.bps ?: 0L

    /** "2.1 MB/s", or "" while unknown or not moving. */
    fun speed(deviceId: String, fileId: String, state: String): String {
        val bps = bps(deviceId, fileId)
        return if (isMoving(state) && bps > 0L) "${transferSizeLabel(bps)}/s" else ""
    }

    /** "~ 12s left", "Calculating…", or "" when there is nothing left to wait for. */
    fun eta(deviceId: String, fileId: String, done: Long, total: Long, state: String): String {
        if (!isMoving(state) || total <= 0L || total <= done) return ""
        val bps = bps(deviceId, fileId)
        if (bps <= 0L) return "Calculating…"
        return "~ ${duration((total - done + bps - 1L) / bps)} left"
    }

    private fun duration(seconds: Long): String {
        val s = seconds.coerceAtLeast(1L)
        if (s < 60L) return "${s}s"
        val m = s / 60L
        if (m < 60L) return "${m}m ${(s % 60L).toString().padStart(2, '0')}s"
        return "${m / 60L}h ${(m % 60L).toString().padStart(2, '0')}m"
    }
}
