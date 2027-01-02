package com.godiegh.clipx.ui

import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import com.godiegh.clipx.AndroidClipboardPlatform
import com.godiegh.clipx.ClipType
import com.godiegh.clipx.ClipxApplication
import com.godiegh.clipx.ClipxCoreViewModel
import com.godiegh.clipx.ClipxLog
import com.godiegh.clipx.saveNetworkIntent
import com.godiegh.clipx.ui.theme.ClipxLiveBackground
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning

private enum class AppRoute {
    DEVICES, HISTORY, PAIR_NEW, THIS_DEVICE, DEVICE_DETAILS, SYNC, CANT_SEE_DEVICE, DIAGNOSTICS, TRANSFERS, SETTINGS,
}

enum class RootTab { DEVICES, HISTORY }

@Composable
fun ClipxApp(viewModel: ClipxCoreViewModel) {
    var tab by remember { mutableStateOf(RootTab.DEVICES) }
    var route by remember { mutableStateOf(AppRoute.DEVICES) }
    var detailDeviceId by remember { mutableStateOf<String?>(null) }
    var selectedHistory by remember { mutableStateOf<ClipxHistoryItem?>(null) }
    var searchHistory by remember { mutableStateOf(false) }
    var forgetDeviceId by remember { mutableStateOf<String?>(null) }
    // Set when Settings was opened to point at the P2P switch; back returns there.
    var p2pSettingsFrom by remember { mutableStateOf<AppRoute?>(null) }
    val context = LocalContext.current
    val application = context.applicationContext as ClipxApplication
    val clipxSheetController = application.sheetController
    // A Wi-Fi code carries everything needed, so scanning one joins the network.
    val scanWifiQr: () -> Unit = remember {
        {
            application.holdCore("qrcode-scan")
            GmsBarcodeScanning.getClient(context).startScan()
                .addOnSuccessListener { barcode ->
                    viewModel.networkGuidance.joinFromQr(barcode.rawValue)
                }
                .addOnFailureListener { e ->
                    ClipxLog.d("ClipxQr", "scan failed: ${e.message}")
                }
        }
    }
    // Android's own "save network" screen, for joining like Wi-Fi settings does.
    val networkModel = viewModel.networkGuidance
    val saveNetwork =
        rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
            networkModel.systemSaveFinished(result.resultCode, result.data)
        }
    LaunchedEffect(networkModel.systemSave) {
        networkModel.systemSave?.let { (ssid, passphrase) ->
            networkModel.systemSaveStarted()
            application.holdCore("wifi-save")
            runCatching { saveNetwork.launch(saveNetworkIntent(ssid, passphrase)) }.onFailure {
                Toast.makeText(context, "Could not open Android's Wi-Fi screen", Toast.LENGTH_SHORT)
                    .show()
            }
        }
    }
    val pickFiles =
        rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
            if (uris.isNotEmpty()) viewModel.enqueueFiles(context, uris)
        }

    fun openDevices() {
        viewModel.stopActiveScan()
        tab = RootTab.DEVICES
        route = AppRoute.DEVICES
    }

    fun openHistory() {
        viewModel.stopActiveScan()
        tab = RootTab.HISTORY
        route = AppRoute.HISTORY
    }

    LaunchedEffect(route) {
        if (route == AppRoute.PAIR_NEW) viewModel.startActiveScan()
        else viewModel.stopActiveScan()
    }

    // Wi-Fi Direct runs only while Nearby Devices is on screen.
    val lifecycleOwner = LocalLifecycleOwner.current
    var p2pRetry by remember { mutableStateOf(0) }
    val wifiRadio = networkModel.guidance?.wifiRadio
    val p2pSupported = networkModel.guidance?.canWifiDirectP2p
    var helpTopic by remember { mutableStateOf<String?>(null) }
    var helpFrom by remember { mutableStateOf(AppRoute.PAIR_NEW) }
    var diagnosticsFrom by remember { mutableStateOf(AppRoute.DEVICES) }
    LaunchedEffect(route, wifiRadio, p2pSupported, p2pRetry, lifecycleOwner) {
        if (route == AppRoute.PAIR_NEW) {
            lifecycleOwner.repeatOnLifecycle(Lifecycle.State.STARTED) {
                networkModel.searchNearby()
            }
        }
    }

    LaunchedEffect(route) {
        // Transfers that started before this screen existed (a restarted app).
        if (route == AppRoute.TRANSFERS) viewModel.refreshTransfers()
    }

    LaunchedEffect(viewModel.sharedSyncRequested) {
        if (viewModel.sharedSyncRequested) {
            route = AppRoute.SYNC
            viewModel.consumeSharedSyncRequest()
        }
    }

    LaunchedEffect(Unit) {
        viewModel.messages.collect { message ->
            Toast.makeText(context, message, Toast.LENGTH_SHORT).show()
        }
    }

    CompositionLocalProvider(LocalClipxSheetController provides clipxSheetController) {
        Box(modifier = Modifier.fillMaxSize()) {
            ClipxLiveBackground(modifier = Modifier.fillMaxSize())

            ClipxScaffold(
                currentTab = tab,
                showBottomBar = route == AppRoute.DEVICES || route == AppRoute.HISTORY,
                onDevices = ::openDevices,
                onHistory = ::openHistory,
            ) { innerPadding ->
                PullToRefreshBox(
                    isRefreshing = viewModel.refreshing,
                    onRefresh = { viewModel.restartServiceAndRefresh(context) },
                    modifier = innerPadding.fillMaxSize(),
                ) {
                    AnimatedContent(
                        targetState = route,
                        modifier = Modifier.fillMaxSize(),
                        transitionSpec = { fadeIn() togetherWith fadeOut() },
                        label = "clipx-route",
                    ) { currentRoute ->
                        when (currentRoute) {
                            AppRoute.DEVICES -> DevicesScreen(
                                pairedDevices = viewModel.pairedDevices,
                                availableDevices = viewModel.availableDevices.map {
                                    AvailableDeviceUi(it, viewModel.requestingPairId == it.id)
                                },
                                onOpenPair = { route = AppRoute.PAIR_NEW },
                                onOpenThisDevice = { route = AppRoute.THIS_DEVICE },
                                onOpenDiagnostics = {
                                    diagnosticsFrom = AppRoute.DEVICES
                                    route = AppRoute.DIAGNOSTICS
                                },
                                activeTransfers = viewModel.activeTransferCount,
                                onOpenTransfers = { route = AppRoute.TRANSFERS },
                                onOpenSettings = {
                                    p2pSettingsFrom = null
                                    route = AppRoute.SETTINGS
                                },
                                onOpenSync = {
                                    viewModel.clearSyncClipboardItem()
                                    route = AppRoute.SYNC
                                },
                                onOpenDetails = { id ->
                                    detailDeviceId = id
                                    route = AppRoute.DEVICE_DETAILS
                                },
                                onPair = viewModel::pair,
                                onConnect = viewModel::connect,
                                networkGuidance = viewModel.networkGuidance,
                                onOpenVpnSettings = {
                                    viewModel.networkGuidance.openVpnSettings(context)
                                },
                                onScanQrCode = scanWifiQr,
                            )

                            AppRoute.DEVICE_DETAILS -> {
                                val device =
                                    viewModel.pairedDevices.firstOrNull { it.id == detailDeviceId }
                                DeviceDetailsScreen(
                                    device = device,
                                    onBack = ::openDevices,
                                    onAutoConnectChange = { checked ->
                                        detailDeviceId?.let {
                                            viewModel.setAutoConnect(
                                                it, checked
                                            )
                                        }
                                    },
                                    onDisconnect = {
                                        detailDeviceId?.let { viewModel.disconnect(it) }
                                    },
                                    onForget = {
                                        forgetDeviceId = detailDeviceId
                                    },
                                    onAutoSendChange = { checked ->
                                        detailDeviceId?.let { viewModel.setAutoSend(it, checked) }
                                    },
                                    onSendKindsChange = { mask ->
                                        detailDeviceId?.let { viewModel.setSendKinds(it, mask) }
                                    },
                                )
                            }

                            AppRoute.PAIR_NEW -> PairNewDeviceScreen(
                                availableDevices = viewModel.availableDevices.map {
                                    AvailableDeviceUi(it, viewModel.requestingPairId == it.id)
                                },
                                onBack = ::openDevices,
                                requestId = viewModel.requestingPairId,
                                onPair = viewModel::pair,
                                onCantSeeDevice = {
                                    helpTopic = "discovery"
                                    helpFrom = AppRoute.PAIR_NEW
                                    route = AppRoute.CANT_SEE_DEVICE
                                },
                                onScanQrCode = scanWifiQr,
                                guidance = networkModel.guidance,
                                onRetryNearby = { p2pRetry++ },
                                onOpenP2pSettings = {
                                    p2pSettingsFrom = AppRoute.PAIR_NEW
                                    route = AppRoute.SETTINGS
                                },
                            )

                            AppRoute.THIS_DEVICE -> ThisDeviceScreen(
                                identity = viewModel.identity,
                                onBack = ::openDevices,
                            )

                            AppRoute.SYNC -> SendScreen(
                                item = viewModel.systemClipboardItem,
                                writtenText = viewModel.writtenText,
                                pendingFiles = viewModel.pendingFiles,
                                connectedDeviceCount = viewModel.connectedDeviceCount(),
                                autoSyncOnResume = viewModel.autoSyncOnResume,
                                onAutoSyncChange = { enabled ->
                                    viewModel.setAutoSyncOnResume(context, enabled)
                                },
                                floatingButtonEnabled = viewModel.floatingButtonEnabled,
                                onFloatingButtonChange = { enabled ->
                                    viewModel.setFloatingButtonEnabled(context, enabled)
                                },
                                onRefresh = {
                                    viewModel.refreshSystemClipboard(context)
                                },
                                onSaveWrittenText = viewModel::saveWrittenText,
                                onClearWrittenText = viewModel::clearWrittenText,
                                onSendText = viewModel::sendWrittenText,
                                canSendAsLink = viewModel::canSendAsLink,
                                onSendLink = viewModel::sendLink,
                                onPickFiles = {
                                    application.holdCore("file-picker")
                                    pickFiles.launch(arrayOf("*/*"))
                                },
                                onRemovePendingFile = viewModel::removePendingFile,
                                onRetryFile = { uri -> viewModel.retrySend(context, uri) },
                                onSend = { item ->
                                    viewModel.sendSelectedClipboardItem(item, context)
                                },
                                onSendFiles = {
                                    viewModel.sendPendingFiles(context)
                                },
                                sendingFiles = viewModel.sendingFiles,
                                onBack = ::openDevices,
                                onClearClipboard = {
                                    viewModel.clearSyncClipboardItem()
                                },
                                connectedDevices = viewModel.connectedDevices(),
                                selectedTargets = viewModel.sendTargets,
                                onToggleTarget = viewModel::toggleSendTarget,
                                onClearTargets = viewModel::clearSendTargets,
                            )

                            AppRoute.CANT_SEE_DEVICE -> HelpScreen(
                                onBack = { route = helpFrom },
                                initialTopic = helpTopic,
                                onOpenDiagnostics = {
                                    diagnosticsFrom = AppRoute.CANT_SEE_DEVICE
                                    // Back from Diagnostics returns to the same topic.
                                    route = AppRoute.DIAGNOSTICS
                                },
                                onOpenP2pSettings = {
                                    p2pSettingsFrom = AppRoute.CANT_SEE_DEVICE
                                    route = AppRoute.SETTINGS
                                },
                            )

                            AppRoute.TRANSFERS -> TransfersScreen(
                                transfers = viewModel.transfers.values.toList(),
                                onBack = ::openDevices,
                                onToggle = viewModel::toggleTransfer,
                                onCancel = viewModel::cancelTransferRow,
                                onClear = viewModel::clearTransfer,
                                onClearFinished = viewModel::clearFinishedTransfers,
                            )

                            AppRoute.DIAGNOSTICS -> DiagnosticsScreen(
                                logs = viewModel.diagnosticLogs,
                                guidance = networkModel.guidance,
                                vpnActive = networkModel.vpnActive,
                                onOpenHelp = { topic ->
                                    helpTopic = topic
                                    // Help opened from Help's own Diagnostics keeps its way out.
                                    if (diagnosticsFrom != AppRoute.CANT_SEE_DEVICE) {
                                        helpFrom = AppRoute.DIAGNOSTICS
                                    }
                                    route = AppRoute.CANT_SEE_DEVICE
                                },
                                onBack = {
                                    if (diagnosticsFrom == AppRoute.CANT_SEE_DEVICE) {
                                        route = AppRoute.CANT_SEE_DEVICE
                                        diagnosticsFrom = AppRoute.DEVICES
                                    } else {
                                        openDevices()
                                    }
                                },
                                onRefresh = viewModel::refreshDiagnosticLogs,
                                onClear = viewModel::clearDiagnosticLogs,
                            )

                            AppRoute.HISTORY -> HistoryScreen(
                                items = viewModel.historyItems,
                                fileTransfers = viewModel.fileTransfers,
                                search = searchHistory,
                                onSearchChange = { searchHistory = it },
                                onBack = ::openHistory,
                                onClearAll = viewModel::clearHistory,
                                onItemActions = { selectedHistory = it },
                                onPauseTransfer = viewModel::pauseTransfer,
                                onResumeTransfer = viewModel::resumeTransfer,
                                onCancelTransfer = viewModel::cancelTransfer,

                                onCopyItem = { item ->
                                    when (item.type) {
                                        ClipType.FILE -> viewModel.downloadHistoryFile(item)

                                        ClipType.IMAGE -> viewModel.copyHistoryImage(item.id)

                                        else -> {
                                            AndroidClipboardPlatform.copyWithoutSync(
                                                context,
                                                item.content,
                                                item.html,
                                            )
                                            Toast.makeText(
                                                context,
                                                "Copied to clipboard",
                                                Toast.LENGTH_SHORT,
                                            ).show()
                                        }
                                    }
                                },
                            )

                            AppRoute.SETTINGS -> SettingsScreen(
                                onBack = {
                                    p2pSettingsFrom?.let { route = it } ?: openDevices()
                                },
                                highlightP2p = p2pSettingsFrom != null,
                                p2pSupported = p2pSupported,
                                network = networkModel,
                                autoSyncOnResume = viewModel.autoSyncOnResume,
                                onAutoSyncChange = { viewModel.setAutoSyncOnResume(context, it) },
                                floatingButtonEnabled = viewModel.floatingButtonEnabled,
                                onFloatingButtonChange = {
                                    viewModel.setFloatingButtonEnabled(context, it)
                                },
                                onCreateGroup = {
                                    // The Devices screen's share card shows progress and the code.
                                    networkModel.shareOpen = true
                                    if (networkModel.guidance?.groupExists != true) {
                                        networkModel.startSharing()
                                    }
                                    openDevices()
                                },
                                onJoinNetwork = scanWifiQr,
                                pairedCount = viewModel.pairedDevices.size,
                                onForgetAll = viewModel::forgetAll,
                                historyCount = viewModel.historyItems.size,
                                onClearHistory = viewModel::clearHistory,
                                core = viewModel.coreSettings,
                            )
                        }
                    }
                }
            }

            JoinDialogs(
                model = networkModel,
                onOpenVpnSettings = { networkModel.openVpnSettings(context) },
            )

            selectedHistory?.let { item ->
                HistoryActionsSheet(
                    item = item,
                    onDismiss = { selectedHistory = null },
                    onCopy = {
                        when (item.type) {
                            ClipType.FILE -> viewModel.downloadHistoryFile(item)

                            ClipType.IMAGE -> viewModel.copyHistoryImage(item.id)

                            else -> {
                                AndroidClipboardPlatform.copyWithoutSync(
                                    context,
                                    item.content,
                                    item.html,
                                )
                                Toast.makeText(
                                    context,
                                    "Copied to clipboard",
                                    Toast.LENGTH_SHORT,
                                ).show()
                            }
                        }

                        selectedHistory = null
                    },
                    onDownload = when (item.type) {
                        ClipType.FILE -> {
                            {
                                viewModel.downloadHistoryFile(item)
                                selectedHistory = null
                            }
                        }

                        ClipType.IMAGE -> {
                            {
                                viewModel.saveHistoryImage(item)
                                selectedHistory = null
                            }
                        }

                        else -> null
                    },
                    onOpenLink = if (item.type == ClipType.LINK) {
                        {
                            viewModel.openLink(context, item.content)
                            selectedHistory = null
                        }
                    } else null,
                    onRemove = {
                        viewModel.removeHistory(item.id)
                        selectedHistory = null
                    },
                    onOpenFile = if (item.type == ClipType.FILE && item.fileDownloaded) {
                        { viewModel.openHistoryFile(context, item); selectedHistory = null }
                    } else null,
                    onShowInDownloads = if (item.type == ClipType.FILE && item.fileDownloaded &&
                        item.localFilePath?.startsWith("content://") == true
                    ) {
                        { viewModel.showDownloads(context); selectedHistory = null }
                    } else null,
                )
            }

            forgetDeviceId?.let { deviceId ->
                AlertDialog(
                    onDismissRequest = { forgetDeviceId = null },
                    title = { Text("Forget device?") },
                    text = { Text("This removes the trusted device from Clipx. You will need to pair again to use it.") },
                    confirmButton = {
                        TextButton(
                            onClick = {
                                forgetDeviceId = null
                                viewModel.forget(deviceId)
                                openDevices()
                            },
                        ) { Text("Forget") }
                    },
                    dismissButton = {
                        TextButton(onClick = { forgetDeviceId = null }) { Text("Cancel") }
                    },
                )
            }

            ClipxDecisionSheetHost(clipxSheetController)
        }
    }
}
