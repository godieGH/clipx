package com.godiegh.clipx.ui

import android.app.NotificationManager
import android.app.StatusBarManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.drawable.Icon
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import android.widget.Toast
import androidx.annotation.RequiresApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ChevronRight
import androidx.compose.material.icons.filled.ExpandMore
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.scale
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.LifecycleResumeEffect
import com.godiegh.clipx.Accent
import com.godiegh.clipx.AppPrefs
import com.godiegh.clipx.ClipxApplication
import com.godiegh.clipx.ClipxCoreForegroundService
import com.godiegh.clipx.ClipxFloatingButtonTile
import com.godiegh.clipx.ClipxQuickSettingsTile
import com.godiegh.clipx.FloatingButtonPrefs
import com.godiegh.clipx.JoinMode
import com.godiegh.clipx.JoinModePrefs
import com.godiegh.clipx.NetworkGuidanceModel
import com.godiegh.clipx.NotificationPrefs
import com.godiegh.clipx.P2pPrefs
import com.godiegh.clipx.R
import com.godiegh.clipx.ThemeMode
import com.godiegh.clipx.isWifiDirectP2pSupported
import com.godiegh.clipx.systemSaveSupported
import com.godiegh.clipx.ui.theme.ClipxError
import com.godiegh.clipx.ui.theme.LocalClipxPalette
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

@Composable
fun SettingsScreen(
    onBack: () -> Unit,
    network: NetworkGuidanceModel,
    autoSyncOnResume: Boolean,
    onAutoSyncChange: (Boolean) -> Unit,
    floatingButtonEnabled: Boolean,
    onFloatingButtonChange: (Boolean) -> Unit,
    onCreateGroup: () -> Unit,
    onJoinNetwork: () -> Unit,
    highlightP2p: Boolean = false,
    p2pSupported: Boolean? = null,
    pairedCount: Int,
    onForgetAll: () -> Unit,
    historyCount: Int,
    onClearHistory: () -> Unit,
) {
    val scroll = rememberScrollState()
    val isScrolled by remember { derivedStateOf { scroll.value > 0 } }
    Column(Modifier.fillMaxSize()) {
        ScreenHeader(title = "Settings", onBack = onBack, elevated = isScrolled)
        Column(
            modifier = Modifier
                .weight(1f)
                .verticalScroll(scroll)
                .padding(bottom = 28.dp),
        ) {

            SettingsSection("General") {
                GeneralRows()
            }
            SettingsSection("Appearance") {
                ThemeRow()
                AccentRow()
            }
            SettingsSection("Notifications") {
                NotificationRows()
            }
            SettingsSection("Clipboard") {
                SettingRow(
                    "Automatic sharing",
                    "Pause or resume for all devices",
                    first = true
                ) { SoonSwitch(true) }
                SettingRow("Sync when Clipx opens", "Android reads the clipboard only in front") {
                    RealSwitch(autoSyncOnResume, onCheckedChange = onAutoSyncChange)
                }
                FloatingButtonRow(floatingButtonEnabled, onFloatingButtonChange)
                QuickSettingsTileRow()
                SettingRow("Send images as file offers") { SoonSwitch(false) }
                SettingRow("Inline image limit", "Larger images become file offers") {
                    SoonValue("10 MiB", dropdown = true)
                }
                SettingRow("History limit") { SoonValue("200 items", dropdown = true) }
                SettingRow("Detect links") { SoonSwitch(true) }
            }
            SettingsSection("Transfers") {
                DownloadLocationRow()
                SettingRow("Keep file offers for") { SoonValue("24 hours", dropdown = true) }
                SettingRow("Simultaneous transfers", "The rest wait in a queue") {
                    SoonValue("5", dropdown = true)
                }
                SettingRow("Upload window", "1 MiB chunks in flight") {
                    SoonValue("8", dropdown = true)
                }
            }
            SettingsSection("Network") {
                NetworkRows(network, onCreateGroup, onJoinNetwork)
                JoinMethodRow()
                P2pRow(highlightP2p, p2pSupported)
            }
            SettingsSection("Privacy & Security") {
                SettingRow(
                    "Reset device identity",
                    "All devices will need to pair again",
                    first = true,
                ) {
                    SoonAction("Reset", critical = true)
                }
                SettingRow("Forget all devices", "Removes every trusted device") {
                    ConfirmAction(
                        "Forget all",
                        "Forget all paired devices? They will need to pair again.",
                        enabled = pairedCount > 0,
                        onConfirm = onForgetAll,
                    )
                }
            }
            SettingsSection("Storage & Data") {
                SettingRow("Storage usage", first = true) { SoonValue("View") }
                SettingRow("Temporary transfer data", "Pending offers and unfinished transfers") {
                    SoonAction("Clear", critical = true)
                }
                SettingRow("Clipboard history") {
                    ConfirmAction(
                        "Clear all",
                        "Clear all clipboard history? This cannot be undone.",
                        enabled = historyCount > 0,
                        onConfirm = onClearHistory,
                    )
                }
            }
        }
    }
}

@Composable
private fun SettingsSection(title: String, content: @Composable ColumnScope.() -> Unit) {
    val palette = LocalClipxPalette.current
    val shape = RoundedCornerShape(12.dp)
    Text(
        title,
        style = MaterialTheme.typography.labelMedium.copy(fontSize = 12.sp),
        fontWeight = FontWeight.SemiBold,
        color = MaterialTheme.colorScheme.primary,
        modifier = Modifier.padding(start = 18.dp, end = 18.dp, top = 16.dp, bottom = 6.dp),
    )
    Column(
        modifier = Modifier
            .padding(horizontal = 14.dp)
            .fillMaxWidth()
            .clip(shape)
            .background(palette.card)
            .border(1.dp, palette.cardBorder, shape),
        content = content,
    )
}

@Composable
private fun SettingRow(
    title: String,
    hint: String? = null,
    first: Boolean = false,
    onClick: (() -> Unit)? = null,
    trailing: @Composable () -> Unit,
) {
    val palette = LocalClipxPalette.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .drawBehind {
                if (!first) {
                    drawLine(
                        color = palette.divider,
                        start = Offset(14.dp.toPx(), 0f),
                        end = Offset(size.width, 0f),
                        strokeWidth = 1.dp.toPx(),
                    )
                }
            }
            .padding(horizontal = 14.dp, vertical = 9.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(
            Modifier
                .weight(1f)
                .alpha(.75f)
        ) {
            Text(
                title,
                style = MaterialTheme.typography.bodyMedium.copy(fontSize = 15.sp),
                color = MaterialTheme.colorScheme.onSurface,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (hint != null) {
                Text(
                    hint,
                    style = MaterialTheme.typography.bodyMedium.copy(fontSize = 12.sp),
                    color = palette.mutedText,
                    maxLines = 2,
                    modifier = Modifier.padding(top = 1.dp),
                )
            }
        }
        Spacer(Modifier.width(10.dp))
        trailing()
    }
}

/** Reads a value again each time the screen comes back, for things changed outside Clipx. */
@Composable
private fun <T> rememberResumed(read: () -> T): MutableState<T> {
    val state = remember { mutableStateOf(read()) }
    LifecycleResumeEffect(Unit) {
        state.value = read()
        onPauseOrDispose { }
    }
    return state
}

/** Opens an Android settings screen, keeping the core alive until the user returns. */
private fun openSystemScreen(context: Context, intent: Intent) {
    (context.applicationContext as ClipxApplication).holdCore("system-settings")
    runCatching { context.startActivity(intent) }.onFailure {
        Toast.makeText(context, "Could not open Android settings", Toast.LENGTH_SHORT).show()
    }
}

/**
 * Opens the closest thing this phone has to Clipx's own battery page: that page
 * itself, else Clipx's app info (Battery is one tap away), else the list of all
 * apps. Android has no public intent for the first, so it can be missing.
 */
private fun openBatterySettings(context: Context) {
    (context.applicationContext as ClipxApplication).holdCore("system-settings")
    val clipx = Uri.fromParts("package", context.packageName, null)
    val screens = listOf(
        Intent("android.settings.VIEW_ADVANCED_POWER_USAGE_DETAIL", clipx),
        Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, clipx),
        Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS),
    )
    // Stops at the first one that opens.
    if (screens.none { runCatching { context.startActivity(it) }.isSuccess }) {
        Toast.makeText(context, "Could not open Android settings", Toast.LENGTH_SHORT).show()
    }
}

@Composable
private fun GeneralRows() {
    val context = LocalContext.current
    var startOnBoot by remember { mutableStateOf(AppPrefs.startOnBoot(context)) }
    var background by rememberResumed {
        ClipxCoreForegroundService.isBackgroundSyncEnabled(context)
    }
    val unrestricted by rememberResumed {
        context.getSystemService(PowerManager::class.java)
            .isIgnoringBatteryOptimizations(context.packageName)
    }
    SettingRow("Start on boot", "Start the core after a restart", first = true) {
        RealSwitch(startOnBoot) {
            AppPrefs.setStartOnBoot(context, it)
            startOnBoot = it
        }
    }
    SettingRow("Keep running in background", "Needed to receive while closed") {
        RealSwitch(background) { on ->
            runCatching {
                if (on) ClipxCoreForegroundService.enableBackgroundSync(context)
                else ClipxCoreForegroundService.disableBackgroundSync(context)
            }
            background = ClipxCoreForegroundService.isBackgroundSyncEnabled(context)
        }
    }
    val openBattery = {
        openBatterySettings(context)
    }
    SettingRow(
        "Battery optimization",
        if (unrestricted) "Unrestricted" else "Set to unrestricted",
        onClick = openBattery,
    ) { LinkValue("Open") }
}

@Composable
private fun ThemeRow() {
    val context = LocalContext.current
    var open by remember { mutableStateOf(false) }
    fun label(mode: ThemeMode) = mode.name.lowercase().replaceFirstChar { it.uppercase() }
    SettingRow("Theme", first = true, onClick = { open = true }) {
        Box {
            LinkValue(label(AppPrefs.themeMode), dropdown = true)
            DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
                ThemeMode.entries.forEach { mode ->
                    DropdownMenuItem(
                        text = { Text(label(mode)) },
                        onClick = {
                            AppPrefs.setThemeMode(context, mode)
                            open = false
                        },
                    )
                }
            }
        }
    }
}

@Composable
private fun AccentRow() {
    val context = LocalContext.current
    var open by remember { mutableStateOf(false) }
    SettingRow("Accent color", "Buttons, switches and highlights", onClick = { open = true }) {
        Box {
            LinkValue(AppPrefs.accent.label, dropdown = true)
            DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
                Accent.entries.forEach { accent ->
                    DropdownMenuItem(
                        leadingIcon = {
                            Box(
                                Modifier
                                    .size(16.dp)
                                    .clip(RoundedCornerShape(8.dp))
                                    .background(Color(accent.argb)),
                            )
                        },
                        text = { Text(accent.label) },
                        onClick = {
                            AppPrefs.setAccent(context, accent)
                            open = false
                        },
                    )
                }
                DropdownMenuItem(
                    text = { Text("Reset to blue") },
                    onClick = {
                        AppPrefs.setAccent(context, Accent.BLUE)
                        open = false
                    },
                )
            }
        }
    }
}

/** A destructive button that asks first. */
@Composable
private fun ConfirmAction(
    text: String,
    question: String,
    enabled: Boolean,
    onConfirm: () -> Unit,
) {
    var asking by rememberSaveable { mutableStateOf(false) }
    Button(
        onClick = { asking = true },
        enabled = enabled,
        shape = RoundedCornerShape(9.dp),
        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 0.dp),
        colors = ButtonDefaults.buttonColors(
            containerColor = ClipxError.copy(alpha = .14f),
            contentColor = ClipxError,
            disabledContainerColor = ClipxError.copy(alpha = .10f),
            disabledContentColor = ClipxError.copy(alpha = .6f),
        ),
        elevation = null,
        modifier = Modifier.heightIn(min = 30.dp),
    ) {
        Text(text, style = MaterialTheme.typography.labelLarge.copy(fontSize = 12.sp), maxLines = 1)
    }
    if (!asking) return
    AlertDialog(
        onDismissRequest = { asking = false },
        title = { Text(text) },
        text = { Text(question) },
        confirmButton = {
            TextButton(onClick = {
                asking = false
                onConfirm()
            }) { Text(text, color = ClipxError) }
        },
        dismissButton = { TextButton(onClick = { asking = false }) { Text("Cancel") } },
    )
}

@Composable
private fun NotificationRows() {
    val context = LocalContext.current
    val app = context.applicationContext as ClipxApplication
    var onlyBackground by remember {
        mutableStateOf(NotificationPrefs.onlyInBackground(context))
    }
    var progress by remember { mutableStateOf(NotificationPrefs.showTransferProgress(context)) }
    var metrics by remember { mutableStateOf(NotificationPrefs.showTransferMetrics(context)) }
    val allowed by rememberResumed {
        context.getSystemService(NotificationManager::class.java).areNotificationsEnabled()
    }

    val openPermission = {
        openSystemScreen(
            context,
            Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                .putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName),
        )
    }
    SettingRow("Notification permission", first = true, onClick = openPermission) {
        LinkValue(if (allowed) "Allowed" else "Off")
    }
    SettingRow(
        "Only when in background",
        "Progress is already on screen while open",
    ) {
        RealSwitch(onlyBackground) {
            NotificationPrefs.setOnlyInBackground(context, it)
            onlyBackground = it
            if (it) app.transferNotifications.hideLiveTransfers()
            else app.transferNotifications.showLiveTransfers()
        }
    }
    SettingRow("Transfer progress", "Live progress with Pause and Cancel") {
        RealSwitch(progress) {
            NotificationPrefs.setShowTransferProgress(context, it)
            progress = it
            // Posting again applies the new choice to transfers already running.
            if (!it) app.transferNotifications.hideLiveTransfers()
            else if (!onlyBackground) app.transferNotifications.showLiveTransfers()
        }
    }
    SettingRow("Transfer speed", "Speed and time left in notifications") {
        RealSwitch(metrics && progress, enabled = progress) {
            NotificationPrefs.setShowTransferMetrics(context, it)
            metrics = it
        }
    }
    val openSounds = {
        openSystemScreen(
            context,
            Intent(Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS)
                .putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName)
                .putExtra(
                    Settings.EXTRA_CHANNEL_ID,
                    ClipxCoreForegroundService.PROMPT_CHANNEL_ID,
                ),
        )
    }
    SettingRow("Notification sounds", "For requests from other devices", onClick = openSounds) {
        LinkValue("Open")
    }
}

@Composable
private fun FloatingButtonRow(enabled: Boolean, onChange: (Boolean) -> Unit) {
    val context = LocalContext.current
    var explain by rememberSaveable { mutableStateOf(false) }
    SettingRow("Floating clip button", "Tap to send what you just copied") {
        RealSwitch(enabled) { wanted ->
            if (!wanted || FloatingButtonPrefs.canDrawOverlays(context)) onChange(wanted)
            else explain = true
        }
    }
    if (explain) OverlayPermissionDialog(onDismiss = { explain = false })
}

@Composable
private fun QuickSettingsTileRow() {
    val context = LocalContext.current
    var choosing by rememberSaveable { mutableStateOf(false) }
    SettingRow("Quick Settings tile", onClick = { choosing = true }) { LinkValue("Add") }
    if (!choosing) return
    AlertDialog(
        onDismissRequest = { choosing = false },
        title = { Text("Add a Quick Settings tile") },
        text = {
            if (Build.VERSION.SDK_INT >= 33) {
                Column {
                    TextButton(onClick = {
                        choosing = false
                        requestTile(context, ClipxQuickSettingsTile::class.java, "Clipx Sync")
                    }) { Text("Background sync") }
                    TextButton(onClick = {
                        choosing = false
                        requestTile(
                            context,
                            ClipxFloatingButtonTile::class.java,
                            "Clipx Floating Button",
                        )
                    }) { Text("Floating button") }
                }
            } else {
                Text(
                    "Pull down Quick Settings, tap the edit button, then drag " +
                            "\"Clipx Sync\" or \"Clipx Floating Button\" into your tiles."
                )
            }
        },
        confirmButton = { TextButton(onClick = { choosing = false }) { Text("Close") } },
    )
}

/** Android shows its own confirmation and decides where the tile goes. */
@RequiresApi(33)
private fun requestTile(context: Context, service: Class<*>, label: String) {
    context.getSystemService(StatusBarManager::class.java).requestAddTileService(
        ComponentName(context, service),
        label,
        Icon.createWithResource(context, R.drawable.ic_notification_clipx),
        context.mainExecutor,
    ) { result ->
        val message = when (result) {
            StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ADDED -> "Tile added"
            StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ALREADY_ADDED -> "Tile is already added"
            StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_NOT_ADDED -> "Tile not added"
            else -> "Android could not add it. Add it from the Quick Settings editor."
        }
        Toast.makeText(context, message, Toast.LENGTH_SHORT).show()
    }
}

@Composable
private fun DownloadLocationRow() {
    val context = LocalContext.current
    SettingRow(
        "Download location",
        "Received files are saved here",
        first = true,
        onClick = { openDownloadsFolder(context) },
    ) { LinkValue("Downloads/Clipx") }
}

@Composable
private fun NetworkRows(
    network: NetworkGuidanceModel,
    onCreateGroup: () -> Unit,
    onJoinNetwork: () -> Unit,
) {
    val guidance = network.guidance
    var open by remember { mutableStateOf(false) }
    val openLinks = { open = true }
    SettingRow(
        "Network links",
        "Status of detected links",
        first = true,
        onClick = if (guidance != null) openLinks else null,
    ) {
        Box {
            LinkValue(guidance?.let { "${it.links.size} ready" } ?: "…", dropdown = true)
            DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
                val links = guidance?.links.orEmpty()
                if (links.isEmpty()) {
                    DropdownMenuItem(
                        text = { Text("No usable network") },
                        onClick = { open = false },
                    )
                }
                links.forEach { link ->
                    val kind = link.kind.name.lowercase().replace('_', ' ')
                    DropdownMenuItem(
                        text = { Text("${link.name} ($kind)") },
                        onClick = { open = false },
                    )
                }
            }
        }
    }
    SettingRow("Port", "Needs core settings") { SoonValue("8080") }
    val sharing = guidance?.groupExists == true
    val creating = network.busy == "start_group" || network.busy == "start_hotspot"
    SettingRow("Wi-Fi Direct group", "Connect without a router") {
        SettingAction(
            if (creating) "Creating…" else if (sharing) "Show" else "Create",
            enabled = !creating && (sharing || network.canShare),
            onClick = onCreateGroup,
        )
    }
    SettingRow("Join another network", "Scan its QR code") {
        SettingAction("Join", enabled = network.canJoin, onClick = onJoinNetwork)
    }
}

@Composable
private fun RealSwitch(
    checked: Boolean,
    enabled: Boolean = true,
    onCheckedChange: (Boolean) -> Unit,
) {
    Box(Modifier.size(width = 40.dp, height = 24.dp), contentAlignment = Alignment.Center) {
        Switch(
            checked = checked,
            enabled = enabled,
            onCheckedChange = onCheckedChange,
            modifier = Modifier
                .wrapContentSize(unbounded = true)
                .scale(.75f),
        )
    }
}

/** A value that leads somewhere: the row or the menu around it does the work. */
@Composable
private fun LinkValue(value: String, dropdown: Boolean = false) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(
            value,
            style = MaterialTheme.typography.bodyMedium.copy(fontSize = 13.sp),
            color = MaterialTheme.colorScheme.onSurface,
            maxLines = 1,
        )
        Icon(
            if (dropdown) Icons.Filled.ExpandMore else Icons.Filled.ChevronRight,
            contentDescription = null,
            tint = MaterialTheme.colorScheme.onSurface,
            modifier = Modifier.size(16.dp),
        )
    }
}

@Composable
private fun SettingAction(text: String, enabled: Boolean, onClick: () -> Unit) {
    val tone = MaterialTheme.colorScheme.primary
    Button(
        onClick = onClick,
        enabled = enabled,
        shape = RoundedCornerShape(9.dp),
        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 0.dp),
        colors = ButtonDefaults.buttonColors(
            containerColor = tone.copy(alpha = .14f),
            contentColor = tone,
            disabledContainerColor = tone.copy(alpha = .10f),
            disabledContentColor = tone.copy(alpha = .6f),
        ),
        elevation = null,
        modifier = Modifier.heightIn(min = 30.dp),
    ) {
        Text(text, style = MaterialTheme.typography.labelLarge.copy(fontSize = 12.sp), maxLines = 1)
    }
}

/** Real setting: turning it off stops the search and leaves the group. */
@Composable
private fun P2pRow(highlight: Boolean, coreSupport: Boolean?) {
    val requester = remember { BringIntoViewRequester() }
    var lit by remember { mutableStateOf(highlight) }
    LaunchedEffect(Unit) {
        if (highlight) {
            // Let the screen lay out before scrolling to the row.
            delay(300)
            requester.bringIntoView()
            delay(2_500)
            lit = false
        }
    }
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var enabled by remember { mutableStateOf(P2pPrefs.isEnabled(context)) }
    // What the core reports; asked directly only until the core is up.
    val supported = coreSupport ?: isWifiDirectP2pSupported(context)
    Box(
        Modifier
            .bringIntoViewRequester(requester)
            .background(
                if (lit) MaterialTheme.colorScheme.primary.copy(alpha = .18f)
                else Color.Transparent,
            ),
    ) {
        SettingRow(
            "Wi-Fi Direct P2P",
            if (supported) "Phone to phone, no network or password"
            else "Not available on this device",
        ) {
            Box(Modifier.size(width = 40.dp, height = 24.dp), contentAlignment = Alignment.Center) {
                Switch(
                    checked = enabled && supported,
                    enabled = supported,
                    onCheckedChange = { on ->
                        P2pPrefs.setEnabled(context, on)
                        enabled = on
                        if (!on) {
                            val app = context.applicationContext as ClipxApplication
                            scope.launch {
                                runCatching {
                                    app.bridgeService?.networkAction("disconnect_p2p", null, null)
                                }
                            }
                        }
                    },
                    modifier = Modifier
                        .wrapContentSize(unbounded = true)
                        .scale(.75f),
                )
            }
        }
    }
}

/** How a scanned network is joined. This setting is real, like the Wi-Fi Direct one. */
@Composable
private fun JoinMethodRow() {
    val context = LocalContext.current
    var mode by remember { mutableStateOf(JoinModePrefs.get(context)) }
    var open by remember { mutableStateOf(false) }
    fun label(m: JoinMode) = when (m) {
        JoinMode.ASK -> "Ask each time"
        JoinMode.CLIPX -> "Join with Clipx"
        JoinMode.ANDROID -> "Join with Android"
    }
    SettingRow(
        "Join method",
        if (systemSaveSupported()) "How a scanned Wi-Fi code is joined"
        else "Android 11 or newer is needed for Join with Android",
    ) {
        Box {
            Row(
                modifier = Modifier.clickable { open = true },
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    label(mode),
                    style = MaterialTheme.typography.bodyMedium.copy(fontSize = 13.sp),
                    color = MaterialTheme.colorScheme.onSurface,
                    maxLines = 1,
                )
                Icon(
                    Icons.Filled.ExpandMore,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurface,
                    modifier = Modifier.size(16.dp),
                )
            }
            DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
                JoinMode.values().forEach { m ->
                    DropdownMenuItem(
                        text = { Text(label(m)) },
                        onClick = {
                            JoinModePrefs.set(context, m)
                            mode = m
                            open = false
                        },
                    )
                }
            }
        }
    }
}

@Composable
private fun SoonSwitch(on: Boolean) {
    Box(Modifier.size(width = 40.dp, height = 24.dp), contentAlignment = Alignment.Center) {
        Switch(
            checked = on,
            onCheckedChange = null,
            enabled = false,
            modifier = Modifier
                .wrapContentSize(unbounded = true)
                .scale(.75f),
        )
    }
}

@Composable
private fun SoonValue(value: String, dropdown: Boolean = false) {
    Row(
        modifier = Modifier.alpha(.55f),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            value,
            style = MaterialTheme.typography.bodyMedium.copy(fontSize = 13.sp),
            color = MaterialTheme.colorScheme.onSurface,
            maxLines = 1,
        )
        Icon(
            if (dropdown) Icons.Filled.ExpandMore else Icons.Filled.ChevronRight,
            contentDescription = null,
            tint = MaterialTheme.colorScheme.onSurface,
            modifier = Modifier.size(16.dp),
        )
    }
}

@Composable
private fun SoonAction(text: String, critical: Boolean = false) {
    val tone = if (critical) ClipxError else MaterialTheme.colorScheme.primary
    Button(
        onClick = {},
        enabled = false,
        shape = RoundedCornerShape(9.dp),
        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 0.dp),
        colors = ButtonDefaults.buttonColors(
            disabledContainerColor = tone.copy(alpha = .10f),
            disabledContentColor = tone.copy(alpha = .6f),
        ),
        elevation = null,
        modifier = Modifier.heightIn(min = 30.dp),
    ) {
        Text(text, style = MaterialTheme.typography.labelLarge.copy(fontSize = 12.sp), maxLines = 1)
    }
}