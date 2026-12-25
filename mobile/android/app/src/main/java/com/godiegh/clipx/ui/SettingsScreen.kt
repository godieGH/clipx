package com.godiegh.clipx.ui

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
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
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
import com.godiegh.clipx.ClipxApplication
import com.godiegh.clipx.JoinMode
import com.godiegh.clipx.JoinModePrefs
import com.godiegh.clipx.NotificationPrefs
import com.godiegh.clipx.P2pPrefs
import com.godiegh.clipx.isWifiDirectP2pSupported
import com.godiegh.clipx.systemSaveSupported
import com.godiegh.clipx.ui.theme.ClipxError
import com.godiegh.clipx.ui.theme.LocalClipxPalette
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

@Composable
fun SettingsScreen(
    onBack: () -> Unit,
    highlightP2p: Boolean = false,
    p2pSupported: Boolean? = null,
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
                SettingRow(
                    "Start on boot",
                    "Start the core after a restart",
                    first = true
                ) { SoonSwitch(true) }
                SettingRow(
                    "Keep running in background",
                    "Needed to receive while closed"
                ) { SoonSwitch(true) }
                SettingRow("Battery optimization", "Set to unrestricted") { SoonValue("Open") }
            }
            SettingsSection("Appearance") {
                SettingRow("Theme", first = true) { SoonValue("System", dropdown = true) }
                SettingRow("Accent color") { SoonValue("Blue") }
            }
            SettingsSection("Notifications") {
                SettingRow(
                    "Only when in background",
                    "Progress is already on screen while open",
                    first = true,
                ) { SoonSwitch(true) }
                SettingRow("Transfer progress") { SoonSwitch(true) }
                TransferMetricsRow()
                SettingRow("Notification sounds") { SoonSwitch(true) }
                SettingRow("Notification permission") { SoonValue("Open") }
            }
            SettingsSection("Clipboard") {
                SettingRow(
                    "Automatic sharing",
                    "Pause or resume for all devices",
                    first = true
                ) { SoonSwitch(true) }
                SettingRow("Sync when Clipx opens", "Android reads the clipboard only in front") {
                    SoonSwitch(false)
                }
                SettingRow("Floating clip button", "Tap to send what you just copied") {
                    SoonSwitch(
                        false
                    )
                }
                SettingRow("Quick Settings tile") { SoonValue("Add") }
                SettingRow("Send images as file offers") { SoonSwitch(false) }
                SettingRow("Inline image limit", "Larger images become file offers") {
                    SoonValue("8 MiB", dropdown = true)
                }
                SettingRow("History limit") { SoonValue("200 items", dropdown = true) }
                SettingRow("Detect links") { SoonSwitch(true) }
            }
            SettingsSection("Transfers") {
                SettingRow("Download location", "Received files are saved here", first = true) {
                    Text(
                        "Downloads/Clipx",
                        style = MaterialTheme.typography.bodyMedium.copy(fontSize = 13.sp),
                        color = MaterialTheme.colorScheme.onSurface,
                    )
                }
                SettingRow("Keep file offers for") { SoonValue("24 hours", dropdown = true) }
                SettingRow("Simultaneous transfers", "The rest wait in a queue") {
                    SoonValue("5", dropdown = true)
                }
            }
            SettingsSection("Network") {
                SettingRow(
                    "Network links",
                    "Status of detected links",
                    first = true
                ) { SoonValue("View") }
                SettingRow(
                    "Wi-Fi Direct group",
                    "Connect without a router"
                ) { SoonAction("Create") }
                SettingRow("Join another network") { SoonAction("Join") }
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
                    SoonAction("Forget all", critical = true)
                }
            }
            SettingsSection("Storage & Data") {
                SettingRow("Storage usage", first = true) { SoonValue("View") }
                SettingRow("Temporary transfer data", "Pending offers and unfinished transfers") {
                    SoonAction("Clear", critical = true)
                }
                SettingRow("Clipboard history") { SoonAction("Clear all", critical = true) }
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
    trailing: @Composable () -> Unit,
) {
    val palette = LocalClipxPalette.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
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

/** Real setting: only affects notifications, the Transfers screen always shows both. */
@Composable
private fun TransferMetricsRow() {
    val context = LocalContext.current
    var enabled by remember { mutableStateOf(NotificationPrefs.showTransferMetrics(context)) }
    SettingRow("Transfer speed", "Speed and time left in notifications") {
        Box(Modifier.size(width = 40.dp, height = 24.dp), contentAlignment = Alignment.Center) {
            Switch(
                checked = enabled,
                onCheckedChange = { on ->
                    NotificationPrefs.setShowTransferMetrics(context, on)
                    enabled = on
                },
                modifier = Modifier
                    .wrapContentSize(unbounded = true)
                    .scale(.75f),
            )
        }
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