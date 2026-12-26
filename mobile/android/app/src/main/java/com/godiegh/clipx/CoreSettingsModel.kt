package com.godiegh.clipx

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.godiegh.clipx.ffi.BridgeService
import com.godiegh.clipx.ffi.MobileSettings
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import org.json.JSONObject

/** The settings the core enforces (device/settings.rs). */
data class CoreSettings(
    val autoShare: Boolean,
    val imagesAsFiles: Boolean,
    val inlineImageLimitMib: Int,
    val historyLimit: Int,
    val detectLinks: Boolean,
    val fileOfferTtlHours: Int,
    val maxConcurrentDownloads: Int,
    val uploadWindow: Int,
    val port: Int,
    val restartRequired: Boolean,
)

data class StorageUsage(val history: Long, val offers: Long, val incoming: Long) {
    val total: Long get() = history + offers + incoming
}

class CoreSettingsModel(
    private val scope: CoroutineScope,
    private val bridge: () -> BridgeService?,
    private val message: (String) -> Unit,
    private val restartCore: () -> Unit,
) {
    /** Null until the core has answered. */
    var values by mutableStateOf<CoreSettings?>(null)
        private set
    var storage by mutableStateOf<StorageUsage?>(null)
        private set

    fun load() = call { values = parse(it.getSettings()) }

    /** [key] is the core's name for the setting. */
    fun set(key: String, value: Any) = call {
        values = parse(it.updateSettings(JSONObject().put(key, value).toString()))
    }

    fun loadStorage() = call {
        val result = it.runAction("storage_usage")
        if (result.ok) {
            val data = JSONObject(result.dataJson)
            storage = StorageUsage(
                history = data.getLong("history_bytes"),
                offers = data.getLong("offers_bytes"),
                incoming = data.getLong("incoming_bytes"),
            )
        }
    }

    fun run(action: String) = call {
        val result = it.runAction(action)
        message(result.message)
        if (result.ok && result.restartRequired) {
            restartCore()
        } else if (result.ok) {
            loadStorage()
        }
    }

    fun restart() = restartCore()

    private fun call(block: suspend (BridgeService) -> Unit) {
        val service = bridge() ?: return
        scope.launch {
            try {
                block(service)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                message(e.message ?: "Could not reach the core")
            }
        }
    }

    private fun parse(reply: MobileSettings): CoreSettings {
        val json = JSONObject(reply.settingsJson)
        return CoreSettings(
            autoShare = json.getBoolean("auto_share"),
            imagesAsFiles = json.getBoolean("images_as_files"),
            inlineImageLimitMib = json.getInt("inline_image_limit_mib"),
            historyLimit = json.getInt("history_limit"),
            detectLinks = json.getBoolean("detect_links"),
            fileOfferTtlHours = json.getInt("file_offer_ttl_hours"),
            maxConcurrentDownloads = json.getInt("max_concurrent_downloads"),
            uploadWindow = json.getInt("upload_window"),
            port = json.getInt("port"),
            restartRequired = reply.restartRequired,
        )
    }
}
