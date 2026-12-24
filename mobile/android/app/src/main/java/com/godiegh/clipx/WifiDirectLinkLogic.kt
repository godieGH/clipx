package com.godiegh.clipx

/**
 * When two Clipx devices discover each other, only one may ask to connect:
 * the one with the higher fingerprint.
 */
internal fun shouldInitiate(ownFingerprint: String, peerFingerprint: String): Boolean =
    ownFingerprint > peerFingerprint

internal fun normalizeDeviceAddress(deviceAddress: String?): String? {
    val cleaned = deviceAddress?.trim() ?: return null
    if (cleaned.isEmpty()) return null
    val normalized = cleaned.replace('-', ':').lowercase()
    if (!Regex("^([0-9a-f]{2}:){5}[0-9a-f]{2}$").matches(normalized)) return null
    return normalized
}
