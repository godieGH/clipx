package com.godiegh.clipx

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.core.net.toUri
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.godiegh.clipx.ffi.BridgeService
import com.godiegh.clipx.ffi.clearLogEntries
import com.godiegh.clipx.ffi.recentLogEntries
import com.godiegh.clipx.ui.ClipxHistoryItem
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext
import kotlin.time.Duration.Companion.milliseconds


/**
 * View model that exposes Clipx core state to the Android Compose UI.
 *
 * It keeps the current device identity, paired/available peers, clipboard history,
 * shared files, and active connection state synchronized with the Rust bridge.
 */
class ClipxCoreViewModel(
    private val application: ClipxApplication,
) : ViewModel() {
    var pairedDevices by androidx.compose.runtime.mutableStateOf<List<PairedDevice>>(emptyList())
        private set
    var availableDevices by androidx.compose.runtime.mutableStateOf<List<AvailableDevice>>(emptyList())
        private set

    /** Device ids picked on the Send screen. Empty means every connected device. */
    var sendTargets by androidx.compose.runtime.mutableStateOf<Set<String>>(emptySet())
        private set

    fun toggleSendTarget(deviceId: String) {
        sendTargets =
            if (deviceId in sendTargets) sendTargets - deviceId else sendTargets + deviceId
    }

    fun clearSendTargets() {
        sendTargets = emptySet()
    }

    /** Picked devices that are still connected; empty means send to all connected. */
    private fun activeTargets(): List<String> =
        sendTargets.filter { id -> pairedDevices.any { it.id == id && it.status == ConnectionStatus.CONNECTED } }

    /** Why a send cannot start right now, or null if it can. */
    private fun sendBlockedReason(): String? = when {
        connectedDeviceCount() == 0 -> "No connected devices"
        sendTargets.isNotEmpty() && activeTargets().isEmpty() -> "The selected device is not connected"
        else -> null
    }

    var historyItems by androidx.compose.runtime.mutableStateOf<List<ClipxHistoryItem>>(emptyList())
        private set
    var systemClipboardItem by androidx.compose.runtime.mutableStateOf<SystemClipboardItem?>(null)
        private set

    var writtenText by androidx.compose.runtime.mutableStateOf<String?>(null)
        private set

    var autoSyncOnResume by androidx.compose.runtime.mutableStateOf(
        AndroidClipboardPlatform.isAutoSyncOnResumeEnabled(application)
    )
        private set
    var floatingButtonEnabled by androidx.compose.runtime.mutableStateOf(
        FloatingButtonPrefs.isActive(application)
    )
        private set
    var identity by androidx.compose.runtime.mutableStateOf<ThisDeviceInfo?>(null)
        private set
    var requestingPairId by androidx.compose.runtime.mutableStateOf<String?>(null)
        private set
    var loading by androidx.compose.runtime.mutableStateOf(true)
        private set
    var lastError by androidx.compose.runtime.mutableStateOf<String?>(null)
        private set
    var diagnosticLogs by androidx.compose.runtime.mutableStateOf<List<String>>(emptyList())
        private set
    var pendingFiles by androidx.compose.runtime.mutableStateOf<List<OutgoingFile>>(emptyList())
        private set
    var sharedSyncRequested by androidx.compose.runtime.mutableStateOf(false)
        private set
    var fileTransfers by androidx.compose.runtime.mutableStateOf<Map<String, FileTransferUi>>(
        emptyMap()
    )
        private set

    /**
     * Every transfer, one entry per file *and device* (key "deviceId|fileId"):
     * an offer sent to two devices is two transfers. Feeds the Transfers screen.
     */
    var transfers by androidx.compose.runtime.mutableStateOf<Map<String, FileTransferUi>>(emptyMap())
        private set
    var refreshing by androidx.compose.runtime.mutableStateOf(false)
        private set
    val sendingFiles: Boolean
        get() = pendingFiles.any { it.phase != null && it.phase != SendPhase.FAILED }

    private val _messages = MutableSharedFlow<String>(extraBufferCapacity = 16)
    val messages: SharedFlow<String> = _messages.asSharedFlow()

    private val bridge: BridgeService?
        get() = application.bridgeService
    private var scanJob: Job? = null

    val coreSettings = CoreSettingsModel(
        scope = viewModelScope,
        bridge = { bridge },
        message = ::emitMessage,
        restartCore = { restartServiceAndRefresh(application) },
    )

    // Max files being copied/offered at once. Flash storage gets slower with many
    // parallel big copies, and each in-flight file temporarily needs its own space.
    private val sendGate = kotlinx.coroutines.sync.Semaphore(3)

    init {
        viewModelScope.launch {
            application.coreEvents.collect(::handleEvent)
        }
        viewModelScope.launch {
            application.bridgeFlow.filterNotNull().collect {
                coreSettings.load()
                refreshAll()
                refreshAvailable()
            }
        }

    }

    private suspend fun handleEvent(event: CoreUiEvent) {
        // Names the event only: payloads can hold clipboard content.
        if (event !is CoreUiEvent.FileTransferChanged) {
            ClipxLog.d("CoreEvent", event.javaClass.simpleName)
        } else if (event.state != "receiving" && event.state != "sending") {
            ClipxLog.d(
                "CoreEvent",
                "transfer ${event.state} file=${event.fileId} device=${event.deviceId} ${event.done}/${event.total}"
            )
        }
        when (event) {
            CoreUiEvent.DevicesChanged -> {
                refreshPaired()
                refreshAvailable()
            }

            CoreUiEvent.ClipboardChanged -> refreshHistory()
            is CoreUiEvent.PairingChanged -> {
                refreshPaired()
                refreshAvailable()
                when (event.state) {
                    0 -> requestingPairId = event.deviceId
                    1, 2 -> {
                        if (requestingPairId == event.deviceId) requestingPairId = null
                    }
                }
            }

            is CoreUiEvent.FileTransferChanged -> {
                if (event.direction == "download" && event.state == "failed") {
                    val reason =
                        if (event.message == "Device is not connected") "${event.deviceName} is not connected"
                        else event.message
                    emitMessage("Can't download ${event.fileName}: $reason")
                }
                val ui = FileTransferUi(
                    event.fileId,
                    event.fileName,
                    event.direction,
                    event.done,
                    event.total,
                    event.state,
                    event.message,
                    event.deviceId,
                    event.deviceName,
                    event.canPause
                )
                fileTransfers = fileTransfers + (event.entryId to ui) + (event.fileId to ui)
                transfers = trimFinishedTransfers(
                    transfers + (transferKey(
                        event.deviceId,
                        event.fileId
                    ) to ui)
                )
            }
        }
    }

    fun refreshDiagnosticLogs() {
        diagnosticLogs =
            runCatching { recentLogEntries(com.godiegh.clipx.ui.LogLimit.value.toUInt()) }
                .getOrElse { error -> listOf("[error] Unable to read Clipx diagnostics: ${error.message ?: "unknown error"}") }
    }

    fun clearDiagnosticLogs() {
        runCatching { clearLogEntries() }
            .onSuccess { diagnosticLogs = emptyList() }
            .onFailure { error ->
                diagnosticLogs =
                    listOf("[error] Unable to clear diagnostics: ${error.message ?: "unknown error"}")
            }
    }

    suspend fun refreshAll() {
        loading = true
        refreshIdentity()
        refreshPaired()
        refreshHistory()
        loading = false
    }

    /**
     * Refresh failures are reported once per failure, not once per refresh.
     * The device scan refreshes every couple of seconds, so a failure that
     * lasts (a core that is not running, say) would otherwise show a message
     * every time. It is reported again only after a refresh worked in between.
     */
    private val failingRefreshes = mutableSetOf<String>()

    private fun refreshSucceeded(key: String) {
        failingRefreshes.remove(key)
    }

    private fun refreshFailed(key: String, error: Throwable, fallback: String) {
        lastError = error.message
        ClipxLog.d("UI", "$key refresh failed", error)
        if (failingRefreshes.add(key)) emitMessage(error.message ?: fallback)
    }

    suspend fun refreshIdentity() {
        bridge?.let { service ->
            runCatching { service.getIdentity() }
                .onSuccess { value ->
                    refreshSucceeded("identity")
                    identity = ThisDeviceInfo(
                        id = value.id,
                        name = value.name,
                        fingerprint = value.fingerprint,
                        deviceType = deviceTypeFromString(value.deviceType),
                        ipAddress = value.ipAddress,
                        wsPort = value.wsPort.toInt(),
                    )
                }
                .onFailure { refreshFailed("identity", it, "failed to fetch device identity") }
        }
    }

    suspend fun refreshPaired() {
        bridge?.let { service ->
            runCatching { service.getPairedDevices() }
                .onSuccess { list ->
                    refreshSucceeded("paired")
                    pairedDevices = list.map {
                        PairedDevice(
                            id = it.id,
                            name = it.name,
                            type = deviceTypeFromString(it.deviceType),
                            status = connectionStatusFromString(it.connection),
                            ipAddress = it.ipAddress,
                            wsPort = it.wsPort.toInt(),
                            autoConnect = it.autoConnect,
                            autoSend = it.autoSend,
                            sendKinds = it.sendKinds.toInt(),
                        )
                    }
                }
                .onFailure { refreshFailed("paired", it, "failed to refresh paired devices") }
        }
    }

    suspend fun refreshAvailable() {
        bridge?.let { service ->
            runCatching { service.getAvailableDevices() }
                .onSuccess { list ->
                    refreshSucceeded("available")
                    availableDevices = list
                        .filterNot { candidate -> pairedDevices.any { it.id == candidate.id } }
                        .map {
                            AvailableDevice(
                                id = it.id,
                                name = it.name,
                                type = deviceTypeFromString(it.deviceType),
                                status = PairedStatus.IDLE,
                            )
                        }
                }
                .onFailure { refreshFailed("available", it, "failed to fetch discovered devices") }
        }
    }

    suspend fun refreshHistory() {
        bridge?.let { service ->
            runCatching { service.getClipboardHistory(0u) }
                .onSuccess { list ->
                    refreshSucceeded("history")
                    historyItems = list.map {
                        val type = when (it.kind.lowercase()) {
                            "rich_text", "richtext" -> ClipType.RICH_TEXT
                            "image" -> ClipType.IMAGE
                            "file" -> ClipType.FILE
                            "link" -> ClipType.LINK
                            else -> ClipType.TEXT
                        }
                        ClipxHistoryItem(
                            id = it.id,
                            preview = it.fileName.ifBlank { it.content },
                            content = it.content,
                            sourceDevice = it.sourceDevice,
                            ageLabel = timeAgo(it.receivedAtMs),
                            type = type,
                            html = it.html.ifBlank { null },
                            fileId = it.fileId.ifBlank { null },
                            fileName = it.fileName.ifBlank { null },
                            mimeType = it.mimeType.ifBlank { null },
                            fileSize = it.fileSize.toLong(),
                            fileExpiresAtMs = it.fileExpiresAtMs.toLong(),
                            fileDownloaded = it.fileDownloaded && isLocalFileAvailable(it.localFilePath),
                            localFilePath = it.localFilePath.ifBlank { null },
                        )
                    }
                }
                .onFailure { refreshFailed("history", it, "failed to fetch history items") }
        }
    }

    /** The network guidance cards' facts and what the user did on them. */
    val networkGuidance = NetworkGuidanceModel(application, viewModelScope, ::emitMessage)

    fun setUiVisible(visible: Boolean) = networkGuidance.setUiVisible(visible)

    fun pair(deviceId: String) {
        requestingPairId = deviceId
        viewModelScope.launch {
            bridge?.let { service ->
                runCatching { service.pairDevice(deviceId) }
                    .onSuccess { message ->
                        if (!message.equals("pairing started", ignoreCase = true)) {
                            requestingPairId = null
                            emitMessage(message)
                        }
                    }
                    .onFailure {
                        requestingPairId = null
                        emitMessage(it.message ?: "Pairing failed")
                    }
            }
        }
    }

    fun connect(deviceId: String) {
        viewModelScope.launch {
            bridge?.let { service ->
                runCatching { service.connectDevice(deviceId) }
                    .onSuccess { message ->
                        refreshPaired()
                        if (!message.equals("connecting", ignoreCase = true)) emitMessage(message)
                    }
                    .onFailure { emitMessage(it.message ?: "Unable to connect") }
            }
        }
    }

    fun disconnect(deviceId: String) {
        viewModelScope.launch {
            bridge?.let { service ->
                runCatching { service.disconnectDevice(deviceId) }
                    .onSuccess { message ->
                        refreshPaired()
                        emitMessage(message.replaceFirstChar { it.uppercase() })
                    }
                    .onFailure { emitMessage(it.message ?: "Unable to disconnect") }
            }
        }
    }

    fun setAutoConnect(deviceId: String, enabled: Boolean) {
        viewModelScope.launch {
            bridge?.let { service ->
                runCatching { service.setAutoConnect(deviceId, enabled) }
                    .onSuccess { ok ->
                        if (ok) refreshPaired() else emitMessage("Could not update auto-connect")
                    }
                    .onFailure { emitMessage(it.message ?: "Could not update auto-connect") }
            }
        }
    }

    fun setAutoSend(deviceId: String, enabled: Boolean) =
        updateSendPrefs(deviceId, autoSend = enabled)

    fun setSendKinds(deviceId: String, mask: Int) = updateSendPrefs(deviceId, sendKinds = mask)

    private fun updateSendPrefs(
        deviceId: String,
        autoSend: Boolean? = null,
        sendKinds: Int? = null
    ) {
        viewModelScope.launch {
            bridge?.let { service ->
                runCatching { service.setSendPrefs(deviceId, autoSend, sendKinds?.toUInt()) }
                    .onSuccess { refreshPaired() }
                    .onFailure { emitMessage(it.message ?: "Could not update send settings") }
            }
        }
    }

    fun forget(deviceId: String) {
        viewModelScope.launch {
            bridge?.let { service ->
                runCatching { service.forgetDevice(deviceId) }
                    .onSuccess {
                        refreshPaired()
                        emitMessage("Device forgotten")
                    }
                    .onFailure { emitMessage(it.message ?: "Could not forget device") }
            }
        }
    }

    fun forgetAll() {
        val ids = pairedDevices.map { it.id }
        viewModelScope.launch {
            bridge?.let { service ->
                var failed = 0
                ids.forEach { id ->
                    runCatching { service.forgetDevice(id) }.onFailure { failed++ }
                }
                refreshPaired()
                emitMessage(
                    if (failed == 0) "All paired devices were forgotten"
                    else "Could not forget $failed device(s)"
                )
            }
        }
    }

    fun refreshSystemClipboard(context: Context) {
        val item = AndroidClipboardPlatform
            .readPrimaryClipboard(context)
            .firstOrNull { it.canSend }

        if (item == null) {
            emitMessage("No sendable content in the system clipboard")
            return
        }

        // Selecting clipboard content replaces manually written content.
        systemClipboardItem = item
        writtenText = null
    }

    fun saveWrittenText(text: String) {
        if (text.isBlank()) return

        writtenText = text
        systemClipboardItem = null
    }

    fun clearWrittenText() {
        writtenText = null
    }

    fun openLink(context: Context, url: String) {
        viewModelScope.launch {
            runCatching {
                val safe = bridge?.normalizeLink(url) ?: error("Clipx core is not ready")
                context.startActivity(
                    Intent(Intent.ACTION_VIEW, safe.toUri())
                        .addCategory(Intent.CATEGORY_BROWSABLE)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                )
            }.onFailure { emitMessage(it.message ?: "Could not open the link") }
        }
    }

    fun openHistoryFile(context: Context, item: ClipxHistoryItem) {
        val path = item.localFilePath ?: return
        runCatching {
            val uri = if (path.startsWith("content://")) path.toUri()
            else androidx.core.content.FileProvider.getUriForFile(
                context, "${context.packageName}.fileprovider", java.io.File(path)
            )
            context.startActivity(
                Intent(Intent.ACTION_VIEW)
                    .setDataAndType(uri, item.mimeType ?: "*/*")
                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
            )
        }.onFailure { emitMessage("No app can open this file") }
    }

    fun showDownloads(context: Context) {
        runCatching {
            context.startActivity(
                Intent(android.app.DownloadManager.ACTION_VIEW_DOWNLOADS)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            )
        }.onFailure { emitMessage("Could not open Downloads") }
    }

    fun clearSyncClipboardItem() {
        systemClipboardItem = null
        writtenText = null
    }

    fun enqueueFiles(context: Context, uris: List<Uri>) {
        viewModelScope.launch(Dispatchers.IO) {
            val known = pendingFiles.toMutableList()
            val accepted = mutableListOf<OutgoingFile>()
            var skipped = 0
            for (uri in uris) {
                val f = readOutgoingFile(context, uri) ?: continue
                if (isDuplicate(context, f, known)) {
                    skipped++; continue
                }
                known += f
                accepted += f
            }
            withContext(Dispatchers.Main) {
                pendingFiles =
                    pendingFiles + accepted.filter { a -> pendingFiles.none { it.uri == a.uri } }
                if (skipped > 0) emitMessage("$skipped duplicate file${if (skipped == 1) "" else "s"} skipped")
            }
        }
    }

    private fun readOutgoingFile(context: Context, uri: Uri): OutgoingFile? = runCatching {
        var name = "clipx-file"
        var size = 0L
        context.contentResolver.query(uri, null, null, null, null)?.use { cursor ->
            val nameIndex = cursor.getColumnIndex(android.provider.OpenableColumns.DISPLAY_NAME)
            val sizeIndex = cursor.getColumnIndex(android.provider.OpenableColumns.SIZE)
            if (cursor.moveToFirst()) {
                if (nameIndex >= 0) name = cursor.getString(nameIndex) ?: name
                if (sizeIndex >= 0) size = cursor.getLong(sizeIndex).coerceAtLeast(0L)
            }
        }
        val mime = context.contentResolver.getType(uri) ?: "application/octet-stream"
        OutgoingFile(uri, name, mime, size)
    }.getOrNull()

    private fun isDuplicate(
        context: Context,
        f: OutgoingFile,
        existing: List<OutgoingFile>
    ): Boolean {
        return existing.any { it.uri == f.uri } || existing
            .filter { it.size == f.size || it.size == 0L || f.size == 0L }
            .any { sameContent(context, it.uri, f.uri) }
    }

    private fun sameContent(context: Context, a: Uri, b: Uri): Boolean = try {
        context.contentResolver.openInputStream(a)!!.use { ia ->
            context.contentResolver.openInputStream(b)!!.use { ib ->
                val ba = ByteArray(256 * 1024)
                val bb = ByteArray(256 * 1024)
                var same = true
                while (same) {
                    val na = ia.readFully(ba)
                    val nb = ib.readFully(bb)
                    if (na != nb) {
                        same = false
                    } else {
                        for (i in 0 until na) if (ba[i] != bb[i]) {
                            same = false; break
                        }
                        if (na == 0) break
                    }
                }
                same
            }
        }
    } catch (e: Exception) {
        ClipxLog.w("ClipxDedup", "compare failed", e)
        false
    }

    fun enqueueSharedText(text: String) {
        if (text.isBlank()) return
        writtenText = null
        systemClipboardItem = SystemClipboardItem(
            -1,
            text,
            null,
            listOf("text/plain"),
            isImage = false,
            isText = true
        )

        sharedSyncRequested = true
    }

    fun openSharedSync() {
        sharedSyncRequested = true
    }

    fun consumeSharedSyncRequest() {
        sharedSyncRequested = false
    }

    fun connectedDeviceCount(): Int =
        pairedDevices.count { it.status == ConnectionStatus.CONNECTED }

    fun connectedDevices(): List<PairedDevice> =
        pairedDevices.filter { it.status == ConnectionStatus.CONNECTED }

    fun sendSelectedClipboardItem(
        item: SystemClipboardItem?,
        context: Context,
        onDone: () -> Unit = {}
    ) {
        if (item == null) {
            emitMessage("Select clipboard content to send"); return
        }
        sendBlockedReason()?.let { emitMessage(it); return }
        val targets = activeTargets()
        viewModelScope.launch(Dispatchers.IO) {
            runCatching {
                when {
                    item.isFile -> {
                        val uri =
                            item.fileUri?.let(Uri::parse) ?: error("Clipboard file is unavailable")
                        sendUriAsFile(
                            context,
                            uri,
                            item.fileName ?: "clipboard-file",
                            item.fileMimeType ?: "application/octet-stream",
                            targets = targets
                        )
                    }

                    item.isImage -> {
                        val uri = item.fileUri?.let(Uri::parse)
                            ?: error("Clipboard image is unavailable")

                        val dimensions = AndroidClipboardPlatform.readImageDimensions(context, uri)
                            ?: error("Unable to read clipboard image")

                        val inlineCapBytes = bridge?.inlineImageCapBytes()?.toLong()
                            ?: error("Clipx core is not ready")

                        val pixelCount = dimensions.first.toLong() * dimensions.second.toLong()

                        if (pixelCount > inlineCapBytes / 4L) {
                            val mimeType = item.fileMimeType
                                ?.takeIf { it.startsWith("image/") }
                                ?: context.contentResolver.getType(uri)
                                    ?.takeIf { it.startsWith("image/") }
                                ?: "image/png"

                            val extension = android.webkit.MimeTypeMap.getSingleton()
                                .getExtensionFromMimeType(mimeType) ?: "img"

                            val fileName = item.fileName
                                ?.takeIf { it.isNotBlank() && it != "clipboard-file" }
                                ?: "clipboard-image.$extension"

                            sendUriAsFile(context, uri, fileName, mimeType, targets = targets)
                        } else {
                            val image = readImage(context, uri)
                                ?: error("Unable to decode clipboard image")

                            bridge?.sendImage(
                                image.first.toUInt(),
                                image.second.toUInt(),
                                image.third,
                                targets,
                            ) ?: error("Clipx core is not ready")
                        }
                    }

                    item.isRichText -> bridge?.sendRichText(
                        item.text.orEmpty(),
                        item.htmlText.orEmpty(),
                        targets
                    ) ?: error("Clipx core is not ready")

                    item.isText -> bridge?.sendClipboard(item.text.orEmpty(), targets)
                        ?: error("Clipx core is not ready")

                    else -> error("Clipboard content is not supported")
                }
            }.onSuccess {
                AndroidClipboardPlatform.setLastSyncedMarker(
                    context,
                    AndroidClipboardPlatform.markerFor(item)
                )
                withContext(Dispatchers.Main) { emitMessage("Clipboard sent"); onDone() }
            }.onFailure {
                withContext(Dispatchers.Main) {
                    emitMessage(
                        it.message ?: "Could not send clipboard"
                    )
                }
            }
        }
    }

    fun sendWrittenText(text: String) {
        if (text.isBlank()) {
            emitMessage("Enter some text before sending")
            return
        }

        sendBlockedReason()?.let {
            emitMessage(it)
            return
        }

        val targets = activeTargets()
        viewModelScope.launch(Dispatchers.IO) {
            runCatching {
                val service = bridge ?: error("Clipx core is not ready")
                service.sendClipboard(text, targets)
            }.onSuccess {
                withContext(Dispatchers.Main) {
                    emitMessage("Text sent")
                }
            }.onFailure {
                withContext(Dispatchers.Main) {
                    emitMessage(it.message ?: "Could not send text")
                }
            }
        }
    }

    /** True when [text] is a web link the core accepts, for enabling a "Send as link" toggle. */
    fun canSendAsLink(text: String): Boolean =
        text.isNotBlank() && runCatching { bridge?.normalizeLink(text) }.getOrNull() != null

    /** Sends [text] as a link; the receiving device shows it with an Open action. */
    fun sendLink(text: String) {
        sendBlockedReason()?.let {
            emitMessage(it)
            return
        }

        val targets = activeTargets()
        viewModelScope.launch(Dispatchers.IO) {
            runCatching {
                val service = bridge ?: error("Clipx core is not ready")
                service.sendLink(text, targets)
            }.onSuccess {
                withContext(Dispatchers.Main) {
                    emitMessage("Link sent")
                }
            }.onFailure {
                withContext(Dispatchers.Main) {
                    emitMessage(it.message ?: "Could not send link")
                }
            }
        }
    }

    private val sendJobs = mutableMapOf<Uri, Job>()
    private var batchOffered = 0

    private fun updateFile(uri: Uri, block: (OutgoingFile) -> OutgoingFile) {
        pendingFiles = pendingFiles.map { if (it.uri == uri) block(it) else it }
    }

    // By uri, not index: rows now leave the list in any order.
    fun removePendingFile(uri: Uri) {
        sendJobs.remove(uri)
            ?.cancel()   // stops the copy mid-way, the finally in sendUriAsFile deletes the partial
        pendingFiles = pendingFiles.filterNot { it.uri == uri }
    }

    fun sendPendingFiles(context: Context, onDone: () -> Unit = {}) {
        sendBlockedReason()?.let { emitMessage(it); return }
        val todo = pendingFiles.filter { it.phase == null || it.phase == SendPhase.FAILED }
        if (todo.isEmpty()) {
            emitMessage("Select at least one file"); return
        }
        todo.forEach { startSend(context, it.uri, onDone) }
    }

    fun retrySend(context: Context, uri: Uri) {
        sendBlockedReason()?.let { emitMessage(it); return }
        startSend(context, uri)
    }

    private fun startSend(context: Context, uri: Uri, onDone: () -> Unit = {}) {
        if (sendJobs[uri]?.isActive == true) return
        val targets = activeTargets()
        updateFile(uri) { it.copy(phase = SendPhase.QUEUED, progress = null, error = null) }
        sendJobs[uri] = viewModelScope.launch {   // Main: every state write happens on one thread
            try {
                sendGate.withPermit {
                    val file = pendingFiles.firstOrNull { it.uri == uri } ?: return@launch
                    updateFile(uri) { it.copy(phase = SendPhase.PREPARING, progress = 0f) }
                    withContext(Dispatchers.IO) {
                        sendUriAsFile(
                            context, file.uri, file.name, file.mimeType, file.size,
                            targets = targets,
                            onProgress = { p ->
                                withContext(Dispatchers.Main) {
                                    updateFile(uri) {
                                        it.copy(
                                            progress = p
                                        )
                                    }
                                }
                            },
                            onOffering = {
                                withContext(Dispatchers.Main) {
                                    updateFile(uri) {
                                        it.copy(
                                            phase = SendPhase.OFFERING
                                        )
                                    }
                                }
                            },
                        )
                    }
                }
                pendingFiles =
                    pendingFiles.filterNot { it.uri == uri }   // offered: leaves the panel now
                batchOffered++
                onFileSettled(onDone)
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                updateFile(uri) {
                    it.copy(
                        phase = SendPhase.FAILED,
                        error = e.message ?: "Couldn't prepare this file"
                    )
                }
                onFileSettled(onDone)
            } finally {
                sendJobs.remove(uri)
            }
        }
    }

    // Runs when a file finishes or fails. Only the last one in flight reports.
    private fun onFileSettled(onDone: () -> Unit) {
        if (sendingFiles) return
        val failed = pendingFiles.count { it.phase == SendPhase.FAILED }
        if (failed > 0) {
            emitMessage("$failed file${if (failed == 1) "" else "s"} couldn't be prepared. Tap Retry.")
        } else if (batchOffered > 0) {
            emitMessage("$batchOffered file${if (batchOffered == 1) "" else "s"} offered")
        }
        batchOffered = 0
        if (failed == 0 && pendingFiles.isEmpty()) onDone()
    }

    private suspend fun sendUriAsFile(
        context: Context,
        uri: Uri,
        name: String,
        mimeType: String,
        size: Long = 0L,
        targets: List<String> = emptyList(),
        onProgress: suspend (Float) -> Unit = {},
        onOffering: suspend () -> Unit = {},
    ) {
        val service = bridge ?: error("Clipx core is not ready")
        val stagedDir = java.io.File(context.cacheDir, "clipx-outgoing").apply { mkdirs() }
        val staged = java.io.File(stagedDir, java.util.UUID.randomUUID().toString())
        try {
            val copyTime = kotlin.time.measureTime {
                context.contentResolver.openInputStream(uri)?.use { input ->
                    staged.outputStream().use { output ->
                        val buf = ByteArray(256 * 1024)
                        var done = 0L
                        var lastPct = -1
                        while (true) {
                            currentCoroutineContext().ensureActive()   // this is what makes X stop the copy
                            val n = input.read(buf)
                            if (n < 0) break
                            output.write(buf, 0, n)
                            done += n
                            if (size > 0) {
                                val pct = (done * 100 / size).toInt()
                                if (pct != lastPct) {
                                    lastPct = pct; onProgress(pct / 100f)
                                }
                            }
                        }
                    }
                } ?: error("Unable to read $name")
            }
            ClipxLog.d("elapsed-time", "copy to cache: $copyTime ($size bytes)")
            onOffering()
            val elapsed = kotlin.time.measureTime {
                service.sendTempFilePath(
                    name,
                    mimeType,
                    staged.absolutePath,
                    targets
                )
            }
            ClipxLog.d("elapsed-time", "time elapsed: $elapsed")
        } finally {
            staged.delete()   // canceled or failed: the partial copy goes away
        }
    }

    fun restartServiceAndRefresh(context: Context) {
        if (refreshing) return
        refreshing = true
        viewModelScope.launch {
            try {
                application.setBridgeService(null)
                context.stopService(Intent(context, ClipxCoreForegroundService::class.java))
                ClipxCoreForegroundService.start(context)
                application.awaitBridgeService()
                refreshSystemClipboard(context)
            } catch (t: Throwable) {
                lastError = t.message ?: "Refresh failed"
            } finally {
                refreshing = false
            }
        }
    }

    private fun isLocalFileAvailable(path: String): Boolean {
        return path.isNotBlank() && runCatching {
            val uri = path.toUri()
            when (uri.scheme?.lowercase()) {
                "content" -> application.contentResolver.openFileDescriptor(uri, "r")?.use { true }
                    ?: false

                "file", null -> java.io.File(uri.path ?: path).isFile
                else -> false
            }
        }.getOrDefault(false)
    }

    fun downloadHistoryFile(item: ClipxHistoryItem) {
        if (item.type != ClipType.FILE || item.fileDownloaded) return
        val transfer = fileTransfers[item.id] ?: item.fileId?.let { fileTransfers[it] }
        if (transfer != null && transfer.state in setOf(
                "requesting",
                "receiving",
                "sending",
                "saving"
            )
        ) return
        viewModelScope.launch {
            bridge?.let { service ->
                // Shown first: a failure event can arrive before the call returns.
                emitMessage("File download requested")
                runCatching { service.downloadClipboardFile(item.id) }
                    .onSuccess { if (it != "download requested") emitMessage(it) }
                    .onFailure { emitMessage(it.message ?: "Could not download file") }
            }
        }
    }


    fun copyHistoryImage(id: String) {
        viewModelScope.launch {
            bridge?.let { service ->
                runCatching {
                    service.copyClipboardEntry(id)
                }
                    .onSuccess {
                        emitMessage("Image copied to clipboard")
                    }
                    .onFailure {
                        emitMessage(it.message ?: "Could not copy image")
                    }
            }
        }
    }

    fun saveHistoryImage(item: ClipxHistoryItem) {
        if (item.type != ClipType.IMAGE) return

        viewModelScope.launch {
            bridge?.let { service ->
                runCatching {
                    service.saveClipboardImage(item.id)
                }
                    .onSuccess {
                        emitMessage("Image saved to Downloads")
                    }
                    .onFailure {
                        emitMessage(it.message ?: "Could not save image")
                    }
            }
        }
    }

    // ---- Pause / resume / cancel ----------------------------------------
    // The core decides what is allowed. A peer that is an older build cannot
    // pause or resume; the core answers with an error whose message explains it,
    // which is shown as a toast. Cancel works with every peer.

    private fun runTransferAction(failure: String, block: suspend (BridgeService) -> Unit) {
        viewModelScope.launch {
            bridge?.let { service ->
                runCatching { block(service) }.onFailure { emitMessage(it.message ?: failure) }
            }
        }
    }

    /** History row: stops the download but keeps the partial data; [resumeTransfer] continues it. */
    fun pauseTransfer(item: ClipxHistoryItem) {
        val fileId = item.fileId ?: return
        runTransferAction("Could not pause transfer") { it.pauseTransfer(fileId, null) }
    }

    /** History row: continues a paused or interrupted download from where it stopped. */
    fun resumeTransfer(item: ClipxHistoryItem) = downloadHistoryFile(item)

    /** History row: stops the transfer and discards partial data; the entry stays, so the file can be downloaded again. */
    fun cancelTransfer(item: ClipxHistoryItem) {
        val fileId = item.fileId ?: return
        runTransferAction("Could not cancel transfer") { it.cancelTransfer(fileId, null) }
    }

    /** Transfers screen: the ring. Pauses a running transfer, or resumes a paused one. */
    fun toggleTransfer(row: FileTransferUi) {
        val device = row.deviceId.ifBlank { null }
        when (row.state) {
            "requesting", "receiving", "sending" -> {
                if (!row.canPause) {
                    emitMessage("${row.deviceName.ifBlank { "That device" }} runs an older Clipx that can't pause or resume transfers. You can still cancel.")
                    return
                }
                runTransferAction("Could not pause transfer") {
                    it.pauseTransfer(
                        row.fileId,
                        device
                    )
                }
            }

            "paused" ->
                // A paused upload asks the receiver to continue; a paused
                // download is asked for again and continues from its kept offset.
                if (row.direction == "send") runTransferAction("Could not resume transfer") {
                    it.resumeTransfer(
                        row.fileId,
                        device
                    )
                }
                else runTransferAction("Could not resume transfer") { it.downloadClipboardFile(row.fileId) }

            "interrupted" ->
                if (row.direction == "send") emitMessage("${row.deviceName.ifBlank { "The receiving device" }} continues an interrupted transfer when it is ready.")
                else runTransferAction("Could not resume transfer") { it.downloadClipboardFile(row.fileId) }
        }
    }

    /** Transfers screen: cancels this one transfer (not the same offer going to other devices). */
    fun cancelTransferRow(row: FileTransferUi) {
        runTransferAction("Could not cancel transfer") {
            it.cancelTransfer(
                row.fileId,
                row.deviceId.ifBlank { null })
        }
    }

    /** Removes a finished row from the list. It does not touch history or the file. */
    fun clearTransfer(row: FileTransferUi) {
        transfers = transfers - transferKey(row.deviceId, row.fileId)
    }

    fun clearFinishedTransfers() {
        transfers = transfers.filterValues { !it.isFinished() }
    }

    /** Fills in transfers that started before this screen (or this process) existed. Live events win. */
    fun refreshTransfers() {
        viewModelScope.launch {
            val service = bridge ?: return@launch
            runCatching { service.listTransfers() }.onSuccess { rows ->
                val merged = LinkedHashMap(transfers)
                rows.forEach { t ->
                    val key = transferKey(t.deviceId, t.fileId)
                    if (key !in merged) {
                        merged[key] = FileTransferUi(
                            t.fileId,
                            t.fileName,
                            t.direction,
                            t.done.toLong(),
                            t.total.toLong(),
                            t.state,
                            "",
                            t.deviceId,
                            t.deviceName,
                            t.canPause
                        )
                    }
                }
                transfers = merged
            }
        }
    }

    /** Rows still doing something, or waiting for the user: what the badge counts. */
    val activeTransferCount: Int
        get() = transfers.values.count { it.isActive() || it.state == "paused" }

    private fun trimFinishedTransfers(all: Map<String, FileTransferUi>): Map<String, FileTransferUi> {
        val limit = 100
        if (all.size <= limit) return all
        var extra = all.size - limit
        val kept = LinkedHashMap<String, FileTransferUi>()
        for ((key, value) in all) {
            if (extra > 0 && value.isFinished()) extra-- else kept[key] = value
        }
        return kept
    }

    fun setAutoSyncOnResume(context: Context, enabled: Boolean) {
        AndroidClipboardPlatform.setAutoSyncOnResumeEnabled(context, enabled)
        autoSyncOnResume = enabled
    }

    /** Returns false when the overlay permission is still missing. */
    fun setFloatingButtonEnabled(context: Context, enabled: Boolean): Boolean {
        if (enabled) {
            val ok =
                runCatching { ClipxCoreForegroundService.enableFloatingButton(context) }.getOrDefault(
                    false
                )
            floatingButtonEnabled = ok
            return ok
        }
        ClipxCoreForegroundService.disableFloatingButton(context)
        floatingButtonEnabled = false
        return true
    }

    fun refreshFloatingButtonState(context: Context) {
        if (FloatingButtonPrefs.consumePendingEnable(context) && FloatingButtonPrefs.canDrawOverlays(
                context
            )
        ) {
            runCatching { ClipxCoreForegroundService.enableFloatingButton(context) }
        }
        floatingButtonEnabled = FloatingButtonPrefs.isActive(context)
    }

    @Suppress("UNUSED")
    fun sendClipboardItem(content: String) {
        viewModelScope.launch {
            val service = bridge
            if (service == null) {
                emitMessage("Clipx core is not ready")
                return@launch
            }
            runCatching { service.sendClipboard(content, activeTargets()) }
                .onSuccess {
                    AndroidClipboardPlatform.setLastSyncedMarker(application, "text:$content")
                    emitMessage("Clipboard sent")
                }
                .onFailure { emitMessage(it.message ?: "Could not send clipboard") }
        }
    }

    fun removeHistory(id: String) {
        viewModelScope.launch {
            bridge?.let { service ->
                runCatching { service.removeClipboardEntry(id) }
                    .onSuccess { removed ->
                        if (removed) refreshHistory()
                    }
                    .onFailure { emitMessage(it.message ?: "Could not remove item") }
            }
        }
    }

    fun clearHistory() {
        viewModelScope.launch {
            bridge?.let { service ->
                runCatching { service.clearClipboardHistory() }
                    .onSuccess { refreshHistory() }
                    .onFailure { emitMessage(it.message ?: "Could not clear history") }
            }
        }
    }

    fun startActiveScan() {
        if (scanJob?.isActive == true) return
        scanJob = viewModelScope.launch {
            while (isActive) {
                refreshAvailable()
                delay(2_000.milliseconds)
            }
        }
    }

    fun stopActiveScan() {
        scanJob?.cancel()
        scanJob = null
    }

    @Suppress("UNUSED")
    fun clearError() {
        lastError = null
    }

    private fun emitMessage(message: String) {
        if (message.isNotBlank()) {
            ClipxLog.d("UI", "message shown: $message")
            _messages.tryEmit(message)
        }
    }

    override fun onCleared() {
        networkGuidance.release()
        stopActiveScan()
        // no need to call the super.onCleared it is annotated @Empty or has
        // code that shouldn't be run when overridden
        // super.onCleared()
    }
}

private fun deviceTypeFromString(value: String): DeviceType = when (value.lowercase()) {
    "windows" -> DeviceType.WINDOWS
    "linux" -> DeviceType.LINUX
    "macos" -> DeviceType.MACOS
    "android" -> DeviceType.ANDROID
    "ios" -> DeviceType.IOS
    else -> DeviceType.UNKNOWN
}

private fun connectionStatusFromString(value: String): ConnectionStatus = when (value.lowercase()) {
    "connected" -> ConnectionStatus.CONNECTED
    "connecting" -> ConnectionStatus.CONNECTING
    "unavailable" -> ConnectionStatus.UNAVAILABLE
    else -> ConnectionStatus.DISCONNECTED
}

private fun timeAgo(timestampMs: ULong): String {
    val seconds = ((System.currentTimeMillis() - timestampMs.toLong()).coerceAtLeast(0L)) / 1_000L
    return when {
        seconds < 60 -> "just now"
        seconds < 3_600 -> "${seconds / 60}m ago"
        seconds < 86_400 -> "${seconds / 3_600}h ago"
        else -> "${seconds / 86_400}d ago"
    }
}


data class FileTransferUi(
    val fileId: String,
    val fileName: String,
    val direction: String,
    val done: Long,
    val total: Long,
    val state: String,
    val message: String,
    /** The other end of this transfer; empty for events from before the core reported it. */
    val deviceId: String = "",
    val deviceName: String = "",
    /** False when the peer is an older build that cannot pause or resume. */
    val canPause: Boolean = false,
) {
    fun isActive(): Boolean =
        state == "requesting" || state == "receiving" || state == "sending" || state == "saving"

    /** Nothing more will happen to this row on its own, and it needs no action. */
    fun isFinished(): Boolean =
        state == "complete" || state == "failed" || state == "expired" || state == "cancelled"
}

fun transferKey(deviceId: String, fileId: String): String = "$deviceId|$fileId"

private fun readImage(context: Context, uri: Uri): Triple<Int, Int, ByteArray>? {
    val bitmap = context.contentResolver.openInputStream(uri)
        ?.use { android.graphics.BitmapFactory.decodeStream(it) } ?: return null
    val pixels = IntArray(bitmap.width * bitmap.height)
    bitmap.getPixels(pixels, 0, bitmap.width, 0, 0, bitmap.width, bitmap.height)
    val rgba = ByteArray(pixels.size * 4)
    var o = 0
    for (pixel in pixels) {
        rgba[o++] = ((pixel shr 16) and 0xFF).toByte()
        rgba[o++] = ((pixel shr 8) and 0xFF).toByte()
        rgba[o++] = (pixel and 0xFF).toByte()
        rgba[o++] = ((pixel ushr 24) and 0xFF).toByte()
    }
    val result = Triple(bitmap.width, bitmap.height, rgba)
    bitmap.recycle()
    return result
}

private fun java.io.InputStream.readFully(buf: ByteArray): Int {
    var n = 0
    while (n < buf.size) {
        val k = read(buf, n, buf.size - n)
        if (k < 0) break
        n += k
    }
    return n
}