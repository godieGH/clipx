package com.godiegh.clipx

import android.graphics.Bitmap
import android.graphics.Color
import androidx.core.graphics.createBitmap
import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel
import androidx.core.graphics.set

/**
 * The text of a standard Wi-Fi join QR code, which phone cameras understand:
 * `WIFI:T:WPA;S:<name>;P:<password>;;`. The characters `\ ; , : "` have a
 * meaning inside the code and are escaped with a backslash.
 */
internal fun wifiQrPayload(ssid: String, passphrase: String): String {
    fun escape(value: String) = value.replace(Regex("""([\\;,:"])"""), """\\$1""")
    val security = if (passphrase.isEmpty()) "nopass" else "WPA"
    val password = if (passphrase.isEmpty()) "" else "P:${escape(passphrase)};"
    return "WIFI:T:$security;S:${escape(ssid)};$password;"
}

/** Reads a Wi-Fi join code. `null` if it is not one, or has no network name. */
internal fun parseWifiQr(text: String): Pair<String, String>? {
    if (!text.startsWith("WIFI:", ignoreCase = true)) return null
    val fields = HashMap<String, String>()
    val key = StringBuilder()
    val value = StringBuilder()
    var inKey = true
    var escaped = false

    fun commit() {
        if (key.isNotEmpty()) fields[key.toString().uppercase()] = value.toString()
        key.clear()
        value.clear()
        inKey = true
    }

    for (ch in text.substring(5)) {
        when {
            escaped -> {
                (if (inKey) key else value).append(ch)
                escaped = false
            }

            ch == '\\' -> escaped = true
            ch == ';' -> commit()
            ch == ':' && inKey -> inKey = false
            else -> (if (inKey) key else value).append(ch)
        }
    }
    commit()

    val ssid = fields["S"]?.takeIf { it.isNotEmpty() } ?: return null
    return ssid to (fields["P"] ?: "")
}

/**
 * Draws a QR code. The highest error-correction level lets a logo cover the
 * middle and still be read. The quiet zone around the code is the caller's to
 * draw, so the code can be framed like the desktop one; `margin` is in modules
 * and is 0 unless a plain bitmap is wanted.
 */
internal fun qrBitmap(text: String, sizePx: Int, margin: Int = 0): Bitmap {
    val hints = mapOf(
        EncodeHintType.ERROR_CORRECTION to ErrorCorrectionLevel.H,
        EncodeHintType.MARGIN to margin,
    )
    val matrix = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, sizePx, sizePx, hints)
    val bitmap = createBitmap(matrix.width, matrix.height)
    for (x in 0 until matrix.width) {
        for (y in 0 until matrix.height) {
            bitmap[x, y] = if (matrix.get(x, y)) Color.BLACK else Color.WHITE
        }
    }
    return bitmap
}
