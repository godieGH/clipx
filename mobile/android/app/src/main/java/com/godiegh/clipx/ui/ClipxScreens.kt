package com.godiegh.clipx.ui

import android.net.Uri
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.Crossfade
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.expandHorizontally
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkHorizontally
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.InsertDriveFile
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.automirrored.outlined.HelpOutline
import androidx.compose.material.icons.automirrored.outlined.Send
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.ChevronRight
import androidx.compose.material.icons.filled.Clear
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.ContentPaste
import androidx.compose.material.icons.filled.DeleteForever
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.ErrorOutline
import androidx.compose.material.icons.filled.FileDownload
import androidx.compose.material.icons.filled.FileOpen
import androidx.compose.material.icons.filled.Image
import androidx.compose.material.icons.filled.Link
import androidx.compose.material.icons.filled.MoreHoriz
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.QrCodeScanner
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Sensors
import androidx.compose.material.icons.filled.Sync
import androidx.compose.material.icons.filled.TextFields
import androidx.compose.material.icons.filled.TouchApp
import androidx.compose.material.icons.filled.WifiOff
import androidx.compose.material.icons.outlined.PhoneAndroid
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.SwapVert
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DividerDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.godiegh.clipx.CardPhase
import com.godiegh.clipx.ClipType
import com.godiegh.clipx.ClipxApplication
import com.godiegh.clipx.ConnectionStatus
import com.godiegh.clipx.DeviceType
import com.godiegh.clipx.FloatingButtonPrefs
import com.godiegh.clipx.JoinMode
import com.godiegh.clipx.NetworkGuidanceModel
import com.godiegh.clipx.OutgoingFile
import com.godiegh.clipx.PairedDevice
import com.godiegh.clipx.R
import com.godiegh.clipx.SendPhase
import com.godiegh.clipx.SystemClipboardItem
import com.godiegh.clipx.joinNotice
import com.godiegh.clipx.joiningNotice
import com.godiegh.clipx.qrBitmap
import com.godiegh.clipx.shareHint
import com.godiegh.clipx.ui.theme.LocalClipxPalette
import com.godiegh.clipx.wifiQrPayload
import kotlinx.coroutines.delay
import kotlin.time.Duration.Companion.milliseconds

@Composable
fun DevicesScreen(
    pairedDevices: List<PairedDevice>,
    availableDevices: List<AvailableDeviceUi>,
    onOpenPair: () -> Unit,
    onOpenThisDevice: () -> Unit,
    onOpenDiagnostics: () -> Unit,
    onOpenSync: () -> Unit,
    onOpenDetails: (String) -> Unit,
    onPair: (String) -> Unit,
    onConnect: (String) -> Unit,
    activeTransfers: Int = 0,
    onOpenTransfers: () -> Unit = {},
    onOpenSettings: () -> Unit = {},
    networkGuidance: NetworkGuidanceModel,
    onOpenVpnSettings: () -> Unit,
    onScanQrCode: () -> Unit,
) {
    val listState = rememberLazyListState()
    val elevated by remember { derivedStateOf { listState.canScrollBackward } }

    var actionsOpen by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(listState.isScrollInProgress) {
        if (listState.isScrollInProgress) actionsOpen = false
    }
    LaunchedEffect(actionsOpen) {
        if (actionsOpen) {
            delay(5_000.milliseconds)
            actionsOpen = false
        }
    }

    Column(modifier = Modifier.fillMaxSize()) {
        AppTopBar(
            title = "",
            showLogo = true,
            elevated = elevated,
            leftContent = {
                Box(
                    Modifier
                        .width(1.dp)
                        .height(18.dp)
                        .background(LocalClipxPalette.current.cardBorder)
                )
                IconButton(onClick = onOpenSettings, modifier = Modifier.size(42.dp)) {
                    Icon(
                        Icons.Outlined.Settings,
                        contentDescription = "Settings",
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.size(22.dp),
                    )
                }
            },
            rightContent = {
                val borderColor = LocalClipxPalette.current.cardBorder
                AnimatedVisibility(
                    visible = !actionsOpen,
                    enter = expandHorizontally(expandFrom = Alignment.End) + fadeIn(),
                    exit = shrinkHorizontally(shrinkTowards = Alignment.End) + fadeOut(),
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        IconButton(onClick = onOpenSync, modifier = Modifier.size(44.dp)) {
                            Icon(
                                Icons.AutoMirrored.Outlined.Send,
                                contentDescription = "Send",
                                tint = MaterialTheme.colorScheme.primary,
                                modifier = Modifier
                                    .offset(x = (-1).dp, y = 1.dp)
                                    .size(22.dp)
                                    .rotate(-45f),
                            )
                        }
                        Spacer(Modifier.width(4.dp))
                    }
                }
                Row(
                    modifier = Modifier
                        .clip(RoundedCornerShape(50))
                        .background(MaterialTheme.colorScheme.onSurface.copy(alpha = 0.06f))
                        .border(1.dp, borderColor, RoundedCornerShape(50))
                        .padding(2.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    AnimatedVisibility(
                        visible = actionsOpen,
                        enter = expandHorizontally(expandFrom = Alignment.End) + fadeIn(),
                        exit = shrinkHorizontally(shrinkTowards = Alignment.End) + fadeOut(),
                    ) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            IconButton(onClick = onOpenSync, modifier = Modifier.size(44.dp)) {
                                Icon(
                                    Icons.AutoMirrored.Outlined.Send,
                                    contentDescription = "Send",
                                    tint = MaterialTheme.colorScheme.onSurface,
                                    modifier = Modifier
                                        .size(22.dp)
                                        .rotate(-45f),
                                )
                            }
                            IconButton(onClick = onOpenTransfers, modifier = Modifier.size(44.dp)) {
                                BadgedBox(badge = { if (activeTransfers > 0) Badge { Text("$activeTransfers") } }) {
                                    Icon(
                                        Icons.Outlined.SwapVert,
                                        contentDescription = "Transfers",
                                        tint = MaterialTheme.colorScheme.onSurface,
                                        modifier = Modifier.size(22.dp),
                                    )
                                }
                            }
                            Box(
                                Modifier
                                    .width(1.dp)
                                    .height(18.dp)
                                    .background(borderColor)
                            )
                            IconButton(
                                onClick = onOpenDiagnostics,
                                modifier = Modifier.size(44.dp)
                            ) {
                                Icon(
                                    Icons.AutoMirrored.Outlined.HelpOutline,
                                    contentDescription = "Help and diagnostics",
                                    tint = MaterialTheme.colorScheme.onSurface,
                                    modifier = Modifier.size(22.dp),
                                )
                            }
                            IconButton(
                                onClick = onOpenThisDevice,
                                modifier = Modifier.size(44.dp)
                            ) {
                                Icon(
                                    Icons.Outlined.PhoneAndroid,
                                    contentDescription = "Device identity",
                                    tint = MaterialTheme.colorScheme.onSurface,
                                    modifier = Modifier.size(22.dp),
                                )
                            }
                        }
                    }
                    IconButton(
                        onClick = { actionsOpen = !actionsOpen },
                        modifier = Modifier.size(44.dp),
                    ) {
                        BadgedBox(badge = { if (activeTransfers > 0 && !actionsOpen) Badge() }) {
                            Crossfade(targetState = actionsOpen, label = "actions-toggle") { open ->
                                Icon(
                                    if (open) Icons.Filled.ChevronRight else Icons.Filled.MoreHoriz,
                                    contentDescription = if (open) "Hide actions" else "Show actions",
                                    tint = MaterialTheme.colorScheme.onSurface,
                                    modifier = Modifier.size(22.dp),
                                )
                            }
                        }
                    }
                }
            },
        )
        LazyColumn(
            state = listState,
            modifier = Modifier.weight(1f),
            contentPadding = PaddingValues(top = 2.dp, bottom = 10.dp),
        ) {
            item { SectionLabel("PAIRED DEVICES") }
            if (pairedDevices.isEmpty()) {
                item {
                    Text(
                        "No paired devices yet.",
                        color = LocalClipxPalette.current.mutedText,
                        style = MaterialTheme.typography.bodyMedium,
                        modifier = Modifier.padding(horizontal = 18.dp, vertical = 14.dp),
                    )
                }
            } else {
                items(pairedDevices, key = { "paired:${it.id}" }) { device ->
                    DeviceRow(
                        device = device,
                        onClick = { onOpenDetails(device.id) },
                        actionLabel = if (device.status == ConnectionStatus.DISCONNECTED) "Connect" else null,
                        onAction = { onConnect(device.id) },
                    )
                }
            }
            item {
                SectionLabel(
                    text = "AVAILABLE DEVICES",
                    action = {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            modifier = Modifier.padding(vertical = 1.dp),
                        ) {
                            TextButton(onClick = onOpenPair) {
                                Icon(
                                    Icons.Filled.Sensors,
                                    contentDescription = null,
                                    tint = MaterialTheme.colorScheme.primary,
                                    modifier = Modifier.size(17.dp)
                                )
                                Spacer(Modifier.width(4.dp))
                                Text(
                                    "Scan",
                                    color = MaterialTheme.colorScheme.primary,
                                    style = MaterialTheme.typography.labelLarge
                                )
                            }
                        }
                    },
                )
            }
            items(availableDevices, key = { "available:${it.model.id}" }) { device ->
                AvailableDeviceRow(
                    device = device,
                    onPair = { onPair(device.model.id) },
                )
            }

            item {
                /*
                * TODO: This feature needs review of the API used, or approach used.
                * Someone can suggest otherwise, and provide the better approach that
                * might achieve the intended behavior
                */
                GuidancePanel(
                    model = networkGuidance,
                    onOpenVpnSettings = onOpenVpnSettings,
                    onScanQrCode = onScanQrCode,
                    scrollToBottom = suspend {
                        // scroll to the end of the lazy-list, which scroll height might not be known
                        // I tried to guard this so it happens when there is scrollableForward but
                        // the value `listState.canScrollForeward` is false until delayed(100.milliseconds)
                        // maybe because the UI has to adjust to that moment for it tp read.
                        listState.animateScrollBy(Int.MAX_VALUE.toFloat())
                    })
            }
        }
    }
}

@Composable
private fun GuidanceSpinner() {
    androidx.compose.material3.CircularProgressIndicator(
        modifier = Modifier.size(20.dp),
        strokeWidth = 2.dp,
    )
}

/** Something that was asked for happened. */
@Composable
private fun CheckedDot() {
    Icon(
        Icons.Filled.CheckCircle,
        contentDescription = "Done",
        tint = MaterialTheme.colorScheme.primary,
        modifier = Modifier.size(22.dp),
    )
}

/**
 * The network guidance cards. What each one shows comes from the facts the
 * core reports and from what the user already did here, both held by
 * [NetworkGuidanceModel], so nothing is lost when the screen changes.
 *
 *  - Turn Wi-Fi On: only if Wi-Fi was found off. A button, a spinner while it
 *    happens, then a checked dot saying how it went.
 *  - Turn Vpn Off (Android only): a chevron that opens the VPN settings. It
 *    becomes a checked dot only after the user used it and the VPN is off.
 *  - Share a network: always there. Create one, or show the one that exists,
 *    or join another device's by scanning its code.
 */
@Composable
private fun GuidancePanel(
    model: NetworkGuidanceModel,
    onOpenVpnSettings: () -> Unit,
    onScanQrCode: () -> Unit,
    scrollToBottom: suspend () -> Float = { 0f },
) {
    val palette = LocalClipxPalette.current
    val g = model.guidance
    val wifi = model.wifiCard
    val vpn = model.vpnCard
    val creating = model.busy == "start_group" || model.busy == "start_hotspot"
    val stopping = model.busy == "stop_group"
    val joining = model.busy == "join"
    val sharing = g?.groupExists == true

    LaunchedEffect(model.shareOpen) {
        if (model.shareOpen) scrollToBottom()
    }

    Column {
        if (wifi.phase != CardPhase.HIDDEN) {
            GuidanceCard("Turn Wi-Fi On", wifi.hint, {
                when (wifi.phase) {
                    CardPhase.WORKING -> GuidanceSpinner()
                    CardPhase.DONE -> CheckedDot()
                    else -> ActionButton("Turn On", onClick = model::enableWifi)
                }
            })
        }

        if (vpn.phase != CardPhase.HIDDEN) {
            GuidanceCard(title = "Turn Vpn Off", hint = vpn.hint, {
                if (vpn.phase == CardPhase.DONE) {
                    CheckedDot()
                } else {
                    Icon(
                        Icons.Filled.ChevronRight,
                        "open the VPN settings",
                        tint = MaterialTheme.colorScheme.primary,
                        modifier = Modifier.clickable(onClick = onOpenVpnSettings),
                    )
                }
            })
        }

        if (g != null && (model.canShare || sharing)) {
            val expand = model.shareOpen
            val hint = shareHint(sharing, expand, g.hostedSsid)
            GuidanceCard(
                title = "Share a network",
                hint = hint,
                action = {
                    when {
                        creating -> GuidanceSpinner()
                        sharing -> if (!expand) {
                            ActionButton("Show Credentials", onClick = { model.shareOpen = true })
                        }

                        else -> ActionButton(
                            "Create",
                            onClick = {
                                // Opening it makes room, and shows the code once it exists.
                                model.shareOpen = true
                                model.startSharing()
                            },
                        )
                    }
                },
                // Joining by scanning is always on offer while nothing is shared.
                expand = expand || (!sharing && model.canJoin),
            ) {
                if (!sharing) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text("Scan QR Code", color = MaterialTheme.colorScheme.onSurface)
                            Text(
                                "Join another device's network",
                                color = palette.mutedText,
                                style = MaterialTheme.typography.bodySmall,
                            )
                            // Android's own confirmation cannot be skipped, so say
                            // beforehand what it will ask and what to tap.
                            Text(
                                if (joining) joiningNotice() else joinNotice(),
                                color = palette.mutedText,
                                style = MaterialTheme.typography.bodySmall,
                                modifier = Modifier.padding(top = 4.dp),
                            )
                        }
                        if (joining) {
                            GuidanceSpinner()
                        } else {
                            IconButton(onClick = onScanQrCode) {
                                Icon(
                                    imageVector = Icons.Filled.QrCodeScanner,
                                    contentDescription = "Scan Qr Code",
                                    tint = MaterialTheme.colorScheme.onSurface,
                                    modifier = Modifier.size(22.dp),
                                )
                            }
                        }
                    }
                    if (g.lastError.isNotEmpty()) {
                        Text(
                            g.lastError,
                            color = MaterialTheme.colorScheme.error,
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                } else {
                    val payload = remember(g.hostedSsid, g.hostedPassphrase) {
                        wifiQrPayload(g.hostedSsid, g.hostedPassphrase)
                    }
                    WifiQrCode(
                        payload = payload,
                        contentDescription = "QR code to join ${g.hostedSsid}",
                    )
                    Spacer(Modifier.height(10.dp))
                    SelectionContainer {
                        Column(
                            horizontalAlignment = Alignment.CenterHorizontally,
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            CredentialLine("Network", g.hostedSsid)
                            CredentialLine("Password", g.hostedPassphrase)
                        }
                    }
                    Spacer(Modifier.height(6.dp))
                    Text(
                        "For the fastest connection, scan this code with your phone's " +
                                "camera or Wi-Fi settings.",
                        style = MaterialTheme.typography.bodySmall,
                        color = palette.mutedText,
                    )
                    if (g.lastError.isNotEmpty()) {
                        Text(
                            g.lastError,
                            color = MaterialTheme.colorScheme.error,
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                    HorizontalDivider(
                        modifier = Modifier.padding(vertical = 10.dp),
                        thickness = DividerDefaults.Thickness,
                        color = palette.divider,
                    )
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        if (stopping) {
                            GuidanceSpinner()
                        } else {
                            ActionButton("Stop Sharing", onClick = model::stopSharing)
                        }
                        Spacer(Modifier.weight(1f))
                        ActionButton("Skip", onClick = { model.shareOpen = false })
                    }
                }
            }
        }

        // Phones that can host a 5 GHz network offer it as its own choice. The
        // new network gets its own QR code in the card above.
        if (model.canShareFast && !sharing) {
            GuidanceCard(
                title = "Fast 5 GHz network",
                hint = "Your phone can share a super-fast 5 GHz network. Turn it on and scan " +
                        "the new QR code from the other device. That device needs 5 GHz Wi-Fi too.",
                action = {
                    if (creating) {
                        GuidanceSpinner()
                    } else {
                        ActionButton(
                            "Turn On",
                            onClick = {
                                model.shareOpen = true
                                model.startFastSharing()
                            },
                        )
                    }
                },
                expand = false,
            )
        }
    }
}

/**
 * The code other devices scan to join the shared network. Drawn like the
 * desktop one: rounded, framed on light themes, with the ClipX mark over the
 * middle (the code's error correction covers it).
 */
@Composable
private fun WifiQrCode(payload: String, contentDescription: String) {
    val qr = remember(payload) { qrBitmap(payload, 600).asImageBitmap() }
    val light = MaterialTheme.colorScheme.surface.luminance() > 0.5f
    val shape = RoundedCornerShape(10.dp)
    Row(horizontalArrangement = Arrangement.Center, modifier = Modifier.fillMaxWidth()) {
        Box(
            modifier = Modifier
                .size(200.dp)
                .clip(shape)
                .background(Color.White)
                .then(
                    if (light) Modifier.border(1.dp, Color(0xFFBEBEBE), shape) else Modifier,
                )
                .padding(12.dp),
            contentAlignment = Alignment.Center,
        ) {
            Image(
                bitmap = qr,
                contentDescription = contentDescription,
                filterQuality = FilterQuality.None,
                modifier = Modifier.fillMaxSize(),
            )
            // A cleared square under the mark keeps the modules from showing through.
            Box(
                modifier = Modifier
                    .size(36.dp)
                    .clip(RoundedCornerShape(8.dp))
                    .background(Color.White),
                contentAlignment = Alignment.Center,
            ) {
                Image(
                    painter = painterResource(id = R.drawable.clipx_brand_mark),
                    contentDescription = null,
                    modifier = Modifier.size(30.dp),
                )
            }
        }
    }
}

/** One labelled value, laid out like the desktop credentials. */
@Composable
private fun CredentialLine(label: String, value: String) {
    val palette = LocalClipxPalette.current
    Row(
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier.padding(vertical = 1.dp),
    ) {
        Text(label, color = palette.mutedText, fontSize = 12.sp)
        Text(
            value,
            color = MaterialTheme.colorScheme.onSurface,
            fontSize = 13.sp,
            fontFamily = FontFamily.Monospace,
        )
    }
}

@Composable
fun GuidanceCard(
    title: String,
    hint: String = "",
    action: @Composable (() -> Unit),
    expand: Boolean = true,
    expanded: @Composable (() -> Unit)? = null,
) {
    val palette = LocalClipxPalette.current

    Card(
        modifier = Modifier
            .padding(horizontal = 18.dp, vertical = 4.dp)
            .fillMaxWidth()
            .animateContentSize(),
        shape = RoundedCornerShape(18.dp),
        colors = CardDefaults.cardColors(
            containerColor = MaterialTheme.colorScheme.surfaceVariant
                .copy(alpha = 0.45f),
        ),
        border = BorderStroke(
            1.dp,
            MaterialTheme.colorScheme.outlineVariant.copy(
                alpha = 0.45f,
            ),
        ),
        elevation = CardDefaults.cardElevation(
            defaultElevation = 0.dp,
        ),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(16.dp),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(
                    modifier = Modifier.weight(1f),
                ) {
                    Text(
                        text = title,
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                        color = MaterialTheme.colorScheme.onSurface,
                    )


                    if (hint.isNotEmpty()) {
                        Spacer(Modifier.height(4.dp))
                        Text(
                            text = hint,
                            style = MaterialTheme.typography.bodySmall,
                            color = palette.mutedText,
                        )
                    }

                }

                Spacer(Modifier.width(8.dp))

                action.invoke()
            }
            if (expanded != null) {
                if (expand) {
                    HorizontalDivider(
                        modifier = Modifier.padding(vertical = 10.dp),
                        thickness = DividerDefaults.Thickness,
                        color = palette.divider
                    )
                    expanded.invoke()
                }
            }
        }
    }
}

/** Picks which connected devices the next send goes to; none picked = all of them. */
@Composable
private fun SendRecipientsCard(
    devices: List<PairedDevice>,
    selected: Set<String>,
    onToggle: (String) -> Unit,
    onClear: () -> Unit,
) {
    val palette = LocalClipxPalette.current
    GlassCard(modifier = Modifier.padding(horizontal = 18.dp, vertical = 4.dp)) {
        Column(modifier = Modifier.fillMaxWidth()) {
            Text("Send to", style = MaterialTheme.typography.titleSmall)
            Spacer(Modifier.height(2.dp))
            Text(
                if (selected.isEmpty()) "Every connected device" else "Only the selected devices",
                color = palette.mutedText,
                style = MaterialTheme.typography.bodySmall,
            )
            Spacer(Modifier.height(8.dp))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                CompactChip(
                    label = "All",
                    selected = selected.isEmpty(),
                    onClick = onClear,
                )
                devices.forEach { device ->
                    CompactChip(
                        label = device.name,
                        selected = device.id in selected,
                        onClick = { onToggle(device.id) },
                        modifier = Modifier.widthIn(max = 160.dp),
                    )
                }
            }
        }
    }
}

private val SEND_KIND_CHIPS = listOf(
    Triple("Text", 1, Icons.Filled.TextFields),
    Triple("Images", 2, Icons.Filled.Image),
    Triple("Files", 4, Icons.AutoMirrored.Filled.InsertDriveFile),
    Triple("Links", 8, Icons.Filled.Link),
)

/**
 * Small pill toggle in the style of the desktop filter chips: [icon] [label].
 * About 28dp tall, so four short chips fit one row on a 360dp-wide phone
 * (e.g. Galaxy S10e) and a FlowRow wraps them onto more rows on narrower ones.
 */
@Composable
private fun CompactChip(
    label: String,
    selected: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    icon: ImageVector? = null,
    enabled: Boolean = true,
) {
    val palette = LocalClipxPalette.current
    val accent = MaterialTheme.colorScheme.primary
    val shape = RoundedCornerShape(50)
    Row(
        modifier = modifier
            .alpha(if (enabled) 1f else 0.45f)
            .clip(shape)
            .background(if (selected) accent.copy(alpha = 0.16f) else Color.Transparent)
            .border(1.dp, if (selected) accent.copy(alpha = 0.7f) else palette.divider, shape)
            .clickable(enabled = enabled, role = Role.Checkbox, onClick = onClick)
            .padding(horizontal = 8.dp, vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterHorizontally),
    ) {
        if (icon != null) {
            Icon(
                imageVector = icon,
                contentDescription = null,
                modifier = Modifier.size(12.dp),
                tint = if (selected) accent else palette.mutedText,
            )
        }
        Text(
            text = label,
            fontSize = 11.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            color = if (selected) accent else palette.mutedText,
        )
    }
}

/** Which content types auto-send may send to a device (bits match clipx-core SEND_*). */
@Composable
private fun SendKindChips(mask: Int, enabled: Boolean, onMaskChange: (Int) -> Unit) {
    val palette = LocalClipxPalette.current
    Column(modifier = Modifier.padding(horizontal = 4.dp, vertical = 4.dp)) {
        Text(
            "Only these types are sent automatically",
            color = palette.mutedText,
            style = MaterialTheme.typography.bodyMedium,
        )
        Spacer(Modifier.height(6.dp))
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            SEND_KIND_CHIPS.forEach { (label, bit, icon) ->
                val on = mask and bit != 0
                CompactChip(
                    label = label,
                    icon = icon,
                    selected = on,
                    enabled = enabled,
                    // Share each row's width equally; a row that can't hold them all wraps.
                    modifier = Modifier.weight(1f),
                    onClick = { onMaskChange(if (on) mask and bit.inv() else mask or bit) },
                )
            }
        }
    }
}

@Composable
fun DeviceDetailsScreen(
    device: PairedDevice?,
    onBack: () -> Unit,
    onAutoConnectChange: (Boolean) -> Unit,
    onDisconnect: () -> Unit,
    onForget: () -> Unit,
    onAutoSendChange: (Boolean) -> Unit = {},
    onSendKindsChange: (Int) -> Unit = {},
) {
    val palette = LocalClipxPalette.current
    if (device == null) {
        Column(modifier = Modifier.fillMaxSize()) {
            ScreenHeader("Device Details", onBack)
            Text(
                "Device no longer exists.",
                color = palette.mutedText,
                style = MaterialTheme.typography.bodyMedium,
                modifier = Modifier.padding(18.dp)
            )
        }
        return
    }

    val listState = rememberLazyListState()
    val elevated by remember { derivedStateOf { listState.canScrollBackward } }

    Column(modifier = Modifier.fillMaxSize()) {
        ScreenHeader("Device Details", onBack, elevated = elevated)
        LazyColumn(
            state = listState,
            modifier = Modifier.weight(1f),
            contentPadding = PaddingValues(bottom = 20.dp)
        ) {
            item {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 18.dp, vertical = 7.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    DeviceAvatar(device.type, size = 50.dp)
                    Spacer(Modifier.width(13.dp))
                    Column(Modifier.weight(1f)) {
                        Text(
                            device.name,
                            style = MaterialTheme.typography.titleLarge,
                            color = MaterialTheme.colorScheme.onSurface,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            StatusDot(device.status)
                            Spacer(Modifier.width(7.dp))
                            Text(
                                connectionLabel(device.status),
                                color = palette.mutedText,
                                style = MaterialTheme.typography.bodyMedium
                            )
                        }
                    }
                }
            }
            item {
                GlassCard(modifier = Modifier.padding(horizontal = 18.dp, vertical = 4.dp)) {
                    Row(
                        horizontalArrangement = Arrangement.spacedBy(14.dp),
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        InfoPair("IP Address", device.ipAddress, Modifier.weight(1f))
                        InfoPair("Port", device.wsPort.toString(), Modifier.weight(1f))
                    }
                    HorizontalDivider(
                        modifier = Modifier.padding(vertical = 10.dp),
                        thickness = DividerDefaults.Thickness,
                        color = palette.divider
                    )
                    InfoPair("Fingerprint", formatFingerprint(device.id), Modifier.fillMaxWidth())
                }
            }
            item {
                GlassCard(modifier = Modifier.padding(horizontal = 18.dp, vertical = 4.dp)) {
                    ToggleRow(
                        label = "Auto-connect",
                        description = "Connect automatically when device is available",
                        checked = device.autoConnect,
                        onCheckedChange = onAutoConnectChange,
                    )
                    HorizontalDivider(
                        modifier = Modifier.padding(vertical = 6.dp),
                        thickness = DividerDefaults.Thickness,
                        color = palette.divider
                    )
                    ToggleRow(
                        label = "Auto-send",
                        description = "Send to this device automatically when clipboard changes",
                        checked = device.autoSend,
                        onCheckedChange = onAutoSendChange,
                    )
                    SendKindChips(
                        mask = device.sendKinds,
                        enabled = device.autoSend,
                        onMaskChange = onSendKindsChange,
                    )
                }
            }
            item {
                GlassCard(modifier = Modifier.padding(horizontal = 18.dp, vertical = 4.dp)) {
                    if (device.status == ConnectionStatus.CONNECTED) {
                        DangerRow("Disconnect", Icons.Filled.WifiOff, onDisconnect)
                        HorizontalDivider(
                            Modifier,
                            DividerDefaults.Thickness,
                            color = palette.divider
                        )
                    }
                    DangerRow("Forget Device", Icons.Filled.DeleteForever, onForget)
                }
            }
        }
    }
}

@Composable
fun PairNewDeviceScreen(
    availableDevices: List<AvailableDeviceUi>,
    onBack: () -> Unit,
    requestId: String?,
    onPair: (String) -> Unit,
    onCantSeeDevice: () -> Unit,
    onScanQrCode: () -> Unit,
) {
    val palette = LocalClipxPalette.current
    val listState = rememberLazyListState()
    val elevated by remember { derivedStateOf { listState.canScrollBackward } }

    Column(modifier = Modifier.fillMaxSize()) {
        ScreenHeader("Nearby Devices", onBack, elevated = elevated) {
            IconButton(onClick = onScanQrCode) {
                Icon(
                    imageVector = Icons.Filled.QrCodeScanner,
                    contentDescription = "Scan Qr Code",
                    tint = MaterialTheme.colorScheme.onSurface,
                    modifier = Modifier.size(22.dp)
                )
            }
        }
        LazyColumn(
            state = listState,
            modifier = Modifier.weight(1f),
            contentPadding = PaddingValues(bottom = 18.dp)
        ) {
            item {
                Column(
                    horizontalAlignment = Alignment.CenterHorizontally,
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(top = 2.dp),
                ) {
                    ScanRadar()
                    Text(
                        "Discovered Nearby Devices",
                        style = MaterialTheme.typography.titleMedium,
                        color = MaterialTheme.colorScheme.onBackground,
                        modifier = Modifier.padding(top = 1.dp)
                    )
                    Text(
                        "Make sure the other device has Clipx app open and is reachable.",
                        color = palette.mutedText,
                        style = MaterialTheme.typography.bodyMedium,
                        textAlign = TextAlign.Center,
                        modifier = Modifier.padding(horizontal = 48.dp, vertical = 5.dp),
                    )
                }
            }
            item { Spacer(Modifier.height(14.dp)) }
            item { SectionLabel("FOUND DEVICES") }
            items(availableDevices, key = { it.model.id }) { device ->
                AvailableDeviceRow(
                    device = device.copy(requesting = requestId == device.model.id),
                    onPair = { onPair(device.model.id) },
                )
            }
            item {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.Center,
                ) {
                    TextButton(onClick = onCantSeeDevice) {
                        Text(
                            "Can’t see your device?",
                            color = MaterialTheme.colorScheme.primary,
                            style = MaterialTheme.typography.labelLarge,
                        )
                    }
                }
            }
        }
    }
}

@Composable
fun ThisDeviceScreen(identity: com.godiegh.clipx.ThisDeviceInfo?, onBack: () -> Unit) {
    val palette = LocalClipxPalette.current
    val listState = rememberLazyListState()
    val elevated by remember { derivedStateOf { listState.canScrollBackward } }

    Column(modifier = Modifier.fillMaxSize()) {
        ScreenHeader("Device Identity", onBack, elevated = elevated)
        LazyColumn(
            state = listState,
            modifier = Modifier.weight(1f),
            contentPadding = PaddingValues(bottom = 20.dp)
        ) {
            item {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier.padding(horizontal = 18.dp, vertical = 7.dp),
                ) {
                    DeviceAvatar(identity?.deviceType ?: DeviceType.ANDROID, size = 66.dp)
                    Spacer(Modifier.width(14.dp))
                    Column(Modifier.weight(1f)) {
                        Text(
                            identity?.name ?: "This device",
                            style = MaterialTheme.typography.titleLarge,
                            color = MaterialTheme.colorScheme.onSurface,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            "${
                                (identity?.deviceType ?: DeviceType.ANDROID).name.lowercase()
                                    .replaceFirstChar { it.uppercase() }
                            } • ${identity?.name ?: "Unknown"}",
                            color = palette.mutedText,
                            style = MaterialTheme.typography.bodyMedium,
                            maxLines = 1,
                        )
                    }
                }
            }
            item {
                GlassCard(modifier = Modifier.padding(horizontal = 18.dp, vertical = 4.dp)) {
                    InfoPair("Device Name", identity?.name ?: "Unknown", Modifier.fillMaxWidth())
                    HorizontalDivider(
                        modifier = Modifier.padding(vertical = 10.dp),
                        thickness = DividerDefaults.Thickness,
                        color = palette.divider
                    )
                    Row(
                        horizontalArrangement = Arrangement.spacedBy(18.dp),
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        InfoPair(
                            "IP Address",
                            identity?.ipAddress ?: "Unknown",
                            Modifier.weight(1f)
                        )
                        InfoPair(
                            "Port",
                            identity?.wsPort?.toString() ?: "Unknown",
                            Modifier.weight(1f)
                        )
                    }
                    HorizontalDivider(
                        modifier = Modifier.padding(vertical = 10.dp),
                        thickness = DividerDefaults.Thickness,
                        color = palette.divider
                    )
                    InfoPair("Fingerprint", formatFingerprint(identity?.fingerprint.orEmpty()))
                }
            }
        }
    }
}

private data class DiscoveryGuideStep(
    val number: Int,
    val title: String,
    val summary: String,
    val details: String,
)

private val discoveryGuideSteps = listOf(
    DiscoveryGuideStep(
        number = 1,
        title = "Connect both devices",
        summary = "Use the same Wi-Fi network for normal discovery.",
        details = "Connect this phone and the other device to the same Wi-Fi network. Both devices need to be able to communicate over that network."
    ),
    DiscoveryGuideStep(
        number = 2,
        title = "Keep ClipX running",
        summary = "Discovery happens automatically. There is no Scan button.",
        details = "ClipX automatically announces its presence and listens for other ClipX devices. Keep ClipX running on both devices while you wait for them to discover each other."
    ),
    DiscoveryGuideStep(
        number = 3,
        title = "Devices discover each other",
        summary = "Reachable devices are detected automatically.",
        details = "When this phone receives an announcement from another ClipX device, the core identifies it and records it as an available device."
    ),
    DiscoveryGuideStep(
        number = 4,
        title = "The list updates automatically",
        summary = "The discovered device appears under Available Devices.",
        details = "When the available-device list changes, ClipX notifies the app. The app fetches the latest list and displays the device. You don't need to scan or manually refresh."
    ),
    DiscoveryGuideStep(
        number = 5,
        title = "Pair your device",
        summary = "Tap Pair beside the device you want to connect.",
        details = "Follow the pairing prompts to establish trust between the two devices. Once pairing succeeds, the device moves into your Paired Devices list."
    ),
    DiscoveryGuideStep(
        number = 6,
        title = "Availability stays up to date",
        summary = "Devices can disappear and return automatically.",
        details = "If a device stops announcing its presence for long enough, ClipX treats it as unavailable and removes it from the nearby list. When it becomes reachable and announces itself again, it will appear in the list."
    ),
)

@Composable
fun CantSeeDeviceScreen(onBack: () -> Unit) {
    val palette = LocalClipxPalette.current
    val listState = rememberLazyListState()
    val elevated by remember {
        derivedStateOf { listState.canScrollBackward }
    }

    Column(modifier = Modifier.fillMaxSize()) {
        ScreenHeader(
            "Can’t see your device?",
            onBack,
            elevated = elevated,
        )

        LazyColumn(
            state = listState,
            modifier = Modifier.weight(1f),
            contentPadding = PaddingValues(
                horizontal = 18.dp,
                vertical = 16.dp,
            ),
        ) {
            // Introduction
            item {
                GlassCard {
                    Column {
                        Text(
                            text = "Devices appear automatically",
                            style = MaterialTheme.typography.titleLarge,
                            fontWeight = FontWeight.SemiBold,
                            color = MaterialTheme.colorScheme.onSurface,
                        )

                        Spacer(Modifier.height(8.dp))

                        Text(
                            text = "ClipX continuously discovers other running ClipX devices on your local network. You don't need to start a scan.",
                            style = MaterialTheme.typography.bodyMedium,
                            color = palette.mutedText,
                        )

                        Spacer(Modifier.height(12.dp))

                        Text(
                            text = "Make sure both devices are connected to the same Wi-Fi network and keep ClipX running. Follow the steps below to understand what happens next.",
                            style = MaterialTheme.typography.bodySmall,
                            color = palette.mutedText,
                        )
                    }
                }

                Spacer(Modifier.height(24.dp))
            }

            // Automatic discovery lifecycle
            item {
                Text(
                    text = "How automatic discovery works",
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold,
                    color = MaterialTheme.colorScheme.onSurface,
                )

                Spacer(Modifier.height(6.dp))

                Text(
                    text = "Expand any step to see what happens.",
                    style = MaterialTheme.typography.bodySmall,
                    color = palette.mutedText,
                )

                Spacer(Modifier.height(16.dp))
            }

            itemsIndexed(
                items = discoveryGuideSteps,
                key = { _, step -> step.number },
            ) { index, step ->
                DiscoveryTimelineStep(
                    step = step,
                    isLast = index == discoveryGuideSteps.lastIndex,
                    initiallyExpanded = index == 0,
                    mutedText = palette.mutedText,
                )
            }

            // Experimental Wi-Fi Direct information
            item {
                Spacer(Modifier.height(12.dp))

                ExperimentalWifiDirectCard(
                    mutedText = palette.mutedText,
                )

                Spacer(Modifier.height(16.dp))
            }
        }
    }
}

@Composable
private fun DiscoveryTimelineStep(
    step: DiscoveryGuideStep,
    isLast: Boolean,
    initiallyExpanded: Boolean,
    mutedText: Color,
) {
    var expanded by rememberSaveable(step.number) {
        mutableStateOf(initiallyExpanded)
    }

    val lineColor = MaterialTheme.colorScheme.outlineVariant
    val numberColor = MaterialTheme.colorScheme.primary

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .height(IntrinsicSize.Min),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.Top,
    ) {

        // Number and connecting line
        Column(
            modifier = Modifier
                .width(32.dp)
                .fillMaxHeight(),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Box(
                modifier = Modifier
                    .size(30.dp)
                    .border(1.5.dp, numberColor, CircleShape),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = step.number.toString(),
                    style = MaterialTheme.typography.labelLarge,
                    fontWeight = FontWeight.SemiBold,
                    color = numberColor,
                )
            }

            if (!isLast) {
                Spacer(Modifier.height(4.dp))
                Spacer(
                    modifier = Modifier
                        .width(1.5.dp)
                        .weight(1f)
                        .background(lineColor),
                )
                Spacer(Modifier.height(4.dp))
            }
        }

        // Expandable content
        Column(
            modifier = Modifier.weight(1f),
        ) {
            Card(
                modifier = Modifier
                    .fillMaxWidth()
                    .animateContentSize()
                    .clickable(
                        role = Role.Button,
                        onClickLabel = if (expanded) {
                            "Collapse ${step.title}"
                        } else {
                            "Expand ${step.title}"
                        },
                    ) {
                        expanded = !expanded
                    },
                shape = RoundedCornerShape(18.dp),
                colors = CardDefaults.cardColors(
                    containerColor = MaterialTheme.colorScheme.surfaceVariant
                        .copy(alpha = 0.45f),
                ),
                border = BorderStroke(
                    1.dp,
                    MaterialTheme.colorScheme.outlineVariant.copy(
                        alpha = 0.45f,
                    ),
                ),
                elevation = CardDefaults.cardElevation(
                    defaultElevation = 0.dp,
                ),
            ) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(16.dp),
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(
                            modifier = Modifier.weight(1f),
                        ) {
                            Text(
                                text = step.title,
                                style = MaterialTheme.typography.titleSmall,
                                fontWeight = FontWeight.SemiBold,
                                color = MaterialTheme.colorScheme.onSurface,
                            )

                            Spacer(Modifier.height(4.dp))

                            Text(
                                text = step.summary,
                                style = MaterialTheme.typography.bodySmall,
                                color = mutedText,
                            )
                        }

                        Spacer(Modifier.width(8.dp))

                        ExpandChevron(expanded = expanded)
                    }

                    if (expanded) {
                        Spacer(Modifier.height(14.dp))

                        HorizontalDivider(
                            color = MaterialTheme.colorScheme.outlineVariant
                                .copy(alpha = 0.5f),
                        )

                        Spacer(Modifier.height(12.dp))

                        Text(
                            text = step.details,
                            style = MaterialTheme.typography.bodyMedium,
                            color = mutedText,
                        )
                    }
                }
            }

            // This space is also occupied by the connecting line.
            if (!isLast) {
                Spacer(Modifier.height(12.dp))
            }
        }
    }
}

@Composable
private fun ExpandChevron(expanded: Boolean) {
    val color = MaterialTheme.colorScheme.onSurfaceVariant

    Canvas(
        modifier = Modifier.size(22.dp),
    ) {
        val path = Path().apply {
            if (expanded) {
                moveTo(size.width * 0.25f, size.height * 0.60f)
                lineTo(size.width * 0.50f, size.height * 0.40f)
                lineTo(size.width * 0.75f, size.height * 0.60f)
            } else {
                moveTo(size.width * 0.25f, size.height * 0.40f)
                lineTo(size.width * 0.50f, size.height * 0.60f)
                lineTo(size.width * 0.75f, size.height * 0.40f)
            }
        }

        drawPath(
            path = path,
            color = color,
            style = Stroke(
                width = 2.dp.toPx(),
                cap = StrokeCap.Round,
                join = StrokeJoin.Round,
            ),
        )
    }
}

@Composable
private fun ExperimentalWifiDirectCard(
    mutedText: Color,
) {
    var expanded by rememberSaveable {
        mutableStateOf(false)
    }

    GlassCard {
        Column(
            modifier = Modifier.fillMaxWidth(),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable(
                        role = Role.Button,
                        onClickLabel = if (expanded) {
                            "Collapse Wi-Fi Direct information"
                        } else {
                            "Expand Wi-Fi Direct information"
                        },
                    ) {
                        expanded = !expanded
                    },
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(
                    modifier = Modifier.weight(1f),
                ) {
                    Text(
                        text = "Wi-Fi Direct",
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.SemiBold,
                        color = MaterialTheme.colorScheme.onSurface,
                    )

                    Spacer(Modifier.height(4.dp))

                    Text(
                        text = "An experimental connection option",
                        style = MaterialTheme.typography.bodySmall,
                        color = mutedText,
                    )
                }

                ExpandChevron(expanded = expanded)
            }

            if (expanded) {
                Spacer(Modifier.height(12.dp))

                Text(
                    text = "Some ClipX builds also support an experimental Wi-Fi Direct link. You can try it as an alternative when normal local-network connectivity is unavailable. However, support and reliability can vary between devices.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = mutedText,
                )
            }
        }
    }
}

@Composable
fun SendScreen(
    item: SystemClipboardItem?,
    writtenText: String?,
    pendingFiles: List<OutgoingFile>,
    connectedDeviceCount: Int,
    autoSyncOnResume: Boolean,
    onAutoSyncChange: (Boolean) -> Unit,
    floatingButtonEnabled: Boolean,
    onFloatingButtonChange: (Boolean) -> Unit,
    onRefresh: () -> Unit,
    onSaveWrittenText: (String) -> Unit,
    onClearWrittenText: () -> Unit,
    onSendText: (String) -> Unit,
    canSendAsLink: (String) -> Boolean = { false },
    onSendLink: (String) -> Unit = {},
    onPickFiles: () -> Unit,
    onRemovePendingFile: (Uri) -> Unit,
    onRetryFile: (Uri) -> Unit,
    onSend: (SystemClipboardItem?) -> Unit,
    onSendFiles: () -> Unit,
    sendingFiles: Boolean,
    onBack: () -> Unit,
    onClearClipboard: () -> Unit,
    connectedDevices: List<PairedDevice> = emptyList(),
    selectedTargets: Set<String> = emptySet(),
    onToggleTarget: (String) -> Unit = {},
    onClearTargets: () -> Unit = {},
) {
    val listState = rememberLazyListState()
    val elevated by remember {
        derivedStateOf { listState.canScrollBackward }
    }

    var editingText by rememberSaveable {
        mutableStateOf(false)
    }

    var textDraft by rememberSaveable {
        mutableStateOf("")
    }

    val clipboardReady = item?.canSend == true
    val writtenTextReady = writtenText != null
    val contentReady = clipboardReady || writtenTextReady

    val sendableFiles = pendingFiles.count { it.phase == null || it.phase == SendPhase.FAILED }
    val readyCount = (if (contentReady) 1 else 0) + sendableFiles
    // Devices were picked, but none of them is connected anymore.
    val targetsUnavailable =
        selectedTargets.isNotEmpty() && connectedDevices.none { it.id in selectedTargets }
    val canSend =
        connectedDeviceCount > 0 && !targetsUnavailable && readyCount > 0 && !editingText

    val palette = LocalClipxPalette.current

    // "Send as link": the receiving device shows the text as a link with an
    // Open action instead of copying it. Only offered for plain text that the
    // core accepts as a web link.
    var sendAsLink by rememberSaveable { mutableStateOf(false) }
    val linkText: String? = when {
        writtenTextReady -> writtenText
        item != null && clipboardReady && item.isText && !item.isImage && !item.isFile -> item.text
        else -> null
    }
    val linkable = linkText != null && canSendAsLink(linkText)
    LaunchedEffect(linkable) { if (!linkable) sendAsLink = false }

    Column(modifier = Modifier.fillMaxSize()) {
        AppTopBar(
            title = "Send",
            onBack = onBack,
            elevated = elevated,
        )

        LazyColumn(
            state = listState,
            modifier = Modifier.weight(1f),
            contentPadding = PaddingValues(bottom = 20.dp),
        ) {
            item {
                GlassCard(modifier = Modifier.padding(horizontal = 18.dp, vertical = 4.dp)) {
                    Column(modifier = Modifier.fillMaxWidth()) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            modifier = Modifier.fillMaxWidth()
                        ) {
                            Icon(
                                Icons.Filled.Sync,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.primary,
                                modifier = Modifier.size(20.dp)
                            )
                            Spacer(Modifier.width(12.dp))
                            Text(
                                "Auto send when ClipX opens",
                                modifier = Modifier.weight(1f),
                                style = MaterialTheme.typography.titleSmall,
                                color = MaterialTheme.colorScheme.onSurface
                            )
                            Spacer(Modifier.width(10.dp))
                            Switch(
                                checked = autoSyncOnResume,
                                onCheckedChange = onAutoSyncChange,
                                colors = SwitchDefaults.colors(
                                    uncheckedThumbColor = Color(
                                        0xFF5F6875
                                    )
                                ),
                            )
                        }
                        Text(
                            "Sends your copied text when you open ClipX.",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(top = 6.dp),
                        )
                    }
                }
                var showOverlayExplainer by rememberSaveable { mutableStateOf(false) }
                val uiContext = androidx.compose.ui.platform.LocalContext.current
                GlassCard(modifier = Modifier.padding(horizontal = 18.dp, vertical = 4.dp)) {
                    Column(modifier = Modifier.fillMaxWidth()) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            modifier = Modifier.fillMaxWidth()
                        ) {
                            Icon(
                                Icons.Filled.TouchApp,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.primary,
                                modifier = Modifier.size(20.dp)
                            )
                            Spacer(Modifier.width(12.dp))
                            Text(
                                "Floating send button",
                                modifier = Modifier.weight(1f),
                                style = MaterialTheme.typography.titleSmall,
                                color = MaterialTheme.colorScheme.onSurface
                            )
                            Spacer(Modifier.width(10.dp))
                            Switch(
                                checked = floatingButtonEnabled,
                                onCheckedChange = { wanted ->
                                    if (!wanted) onFloatingButtonChange(false)
                                    else if (FloatingButtonPrefs.canDrawOverlays(uiContext)) onFloatingButtonChange(
                                        true
                                    )
                                    else showOverlayExplainer = true
                                },
                                colors = SwitchDefaults.colors(
                                    uncheckedThumbColor = Color(
                                        0xFF5F6875
                                    )
                                ),
                            )
                        }
                        Text(
                            "Copy something in any app, then tap the ClipX button to send it. " +
                                    "Clipx only reads the clipboard when you tap.",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(top = 6.dp),
                        )
                    }
                }
                if (showOverlayExplainer) {
                    AlertDialog(
                        onDismissRequest = { showOverlayExplainer = false },
                        title = { Text("Allow display over other apps") },
                        text = {
                            Text(
                                "The floating button needs Android's \"Display over other apps\" " +
                                        "permission so it can stay on screen while you use other apps. " +
                                        "Clipx will not read your clipboard in the background; it only " +
                                        "reads it when you tap the button."
                            )
                        },
                        confirmButton = {
                            TextButton(onClick = {
                                showOverlayExplainer = false
                                FloatingButtonPrefs.markPendingEnable(uiContext, true)
                                (uiContext.applicationContext as ClipxApplication).holdCore("overlay-settings")
                                uiContext.startActivity(
                                    FloatingButtonPrefs.overlayPermissionIntent(
                                        uiContext
                                    )
                                )
                            }) { Text("Open settings") }
                        },
                        dismissButton = {
                            TextButton(onClick = {
                                showOverlayExplainer = false
                            }) { Text("Cancel") }
                        },
                    )
                }
            }

            item {
                GlassCard(
                    modifier = Modifier.padding(
                        horizontal = 18.dp,
                        vertical = 4.dp,
                    )
                ) {
                    Column(modifier = Modifier.fillMaxWidth()) {

                        // Header and content actions
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(
                                "Content to send",
                                style = MaterialTheme.typography.titleSmall,
                                color = MaterialTheme.colorScheme.onSurface,
                                modifier = Modifier.weight(1f),
                            )

                            if (contentReady) {
                                Text(
                                    when {
                                        sendAsLink -> "Link"
                                        writtenTextReady -> "Written text"
                                        item?.isImage == true -> "Image"
                                        item?.isFile == true -> "File"
                                        item?.isRichText == true -> "Rich text"
                                        else -> "Text"
                                    },
                                    color = MaterialTheme.colorScheme.primary,
                                    style = MaterialTheme.typography.labelSmall,
                                )
                            }

                            IconButton(
                                onClick = onRefresh,
                                enabled = !editingText,
                            ) {
                                Icon(
                                    Icons.Filled.ContentPaste,
                                    contentDescription = "Paste from system clipboard",
                                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }

                            IconButton(
                                onClick = {
                                    textDraft = writtenText
                                        ?: item?.let {
                                            if (it.isText) it.text.orEmpty() else ""
                                        }
                                                ?: ""

                                    editingText = true
                                },
                                enabled = !editingText,
                            ) {
                                Icon(
                                    Icons.Filled.Edit,
                                    contentDescription = "Write your own text",
                                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                        }

                        when {
                            // Text editor
                            editingText -> {
                                OutlinedTextField(
                                    value = textDraft,
                                    onValueChange = { textDraft = it },
                                    modifier = Modifier.fillMaxWidth(),
                                    placeholder = {
                                        Text("Write a message or paste text here...")
                                    },
                                    label = { Text("Message") },
                                    minLines = 4,
                                    maxLines = 8,
                                    shape = RoundedCornerShape(12.dp),
                                )

                                Spacer(Modifier.height(10.dp))

                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.End,
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    TextButton(
                                        onClick = {
                                            editingText = false
                                        },
                                    ) {
                                        Text("Cancel")
                                    }

                                    Spacer(Modifier.width(8.dp))

                                    Button(
                                        onClick = {
                                            onSaveWrittenText(textDraft)
                                            editingText = false
                                        },
                                        enabled = textDraft.isNotBlank(),
                                        shape = RoundedCornerShape(10.dp),
                                    ) {
                                        Text("Save text")
                                    }
                                }
                            }

                            // Manually written content
                            writtenTextReady -> {
                                SendContentPreview(
                                    icon = Icons.Filled.Edit,
                                    preview = writtenText,
                                    metadata = "Written text",
                                    onClear = onClearWrittenText,
                                )
                            }

                            // Actual system clipboard content
                            clipboardReady -> {

                                SendContentPreview(
                                    icon = when {
                                        item.isImage -> Icons.Filled.Image
                                        item.isFile ->
                                            Icons.AutoMirrored.Filled.InsertDriveFile

                                        else -> Icons.Filled.ContentCopy
                                    },
                                    preview = item.fileName
                                        ?: item.text
                                        ?: if (item.isImage) {
                                            "Image clipboard content"
                                        } else {
                                            "Unsupported clipboard content"
                                        },
                                    metadata = "From system clipboard",
                                    onClear = onClearClipboard,
                                )
                            }

                            // Nothing selected
                            else -> {
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .clickable(onClick = onRefresh)
                                        .padding(vertical = 8.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Icon(
                                        Icons.Filled.ContentPaste,
                                        contentDescription = null,
                                        tint = palette.mutedText,
                                        modifier = Modifier.size(21.dp),
                                    )

                                    Spacer(Modifier.width(10.dp))

                                    Column {
                                        Text(
                                            "Nothing selected",
                                            style = MaterialTheme.typography.bodyMedium,
                                            color = MaterialTheme.colorScheme.onSurface,
                                        )

                                        Text(
                                            "Paste from your clipboard or write your own message.",
                                            style = MaterialTheme.typography.bodySmall,
                                            color = palette.mutedText,
                                        )
                                    }
                                }
                            }
                        }

                        if (linkText != null && !editingText) {
                            Spacer(Modifier.height(8.dp))

                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Icon(
                                    Icons.Filled.Link,
                                    contentDescription = null,
                                    tint = if (linkable) {
                                        MaterialTheme.colorScheme.primary
                                    } else {
                                        palette.mutedText
                                    },
                                    modifier = Modifier.size(20.dp),
                                )

                                Spacer(Modifier.width(12.dp))

                                Column(Modifier.weight(1f)) {
                                    Text(
                                        "Send as link",
                                        style = MaterialTheme.typography.titleSmall,
                                        color = MaterialTheme.colorScheme.onSurface,
                                    )

                                    Text(
                                        if (linkable) {
                                            "Opens on the other device"
                                        } else {
                                            "Needs a web address (http or https)"
                                        },
                                        style = MaterialTheme.typography.bodySmall,
                                        color = palette.mutedText,
                                    )
                                }

                                Spacer(Modifier.width(10.dp))

                                Switch(
                                    checked = sendAsLink,
                                    onCheckedChange = { sendAsLink = it },
                                    enabled = linkable,
                                    colors = SwitchDefaults.colors(
                                        uncheckedThumbColor = Color(
                                            0xFF5F6875
                                        )
                                    ),
                                )
                            }
                        }
                    }
                }
            }

            item {
                SectionLabel(
                    "FILES",
                    action = {
                        TextButton(onClick = onPickFiles) {
                            Icon(
                                Icons.Filled.FileOpen,
                                contentDescription = null,
                                modifier = Modifier.size(17.dp)
                            )
                            Spacer(Modifier.width(4.dp))
                            Text("Add files", style = MaterialTheme.typography.labelMedium)
                        }
                    },
                )
            }
            if (pendingFiles.isEmpty()) {
                item {
                    GlassCard(modifier = Modifier.padding(horizontal = 18.dp, vertical = 4.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Icon(
                                Icons.AutoMirrored.Filled.InsertDriveFile,
                                contentDescription = null,
                                tint = palette.mutedText,
                                modifier = Modifier.size(20.dp)
                            )
                            Spacer(Modifier.width(10.dp))
                            Text(
                                "No files selected",
                                style = MaterialTheme.typography.bodyMedium,
                                color = palette.mutedText
                            )
                        }
                    }
                }
            } else {
                items(
                    pendingFiles,
                    key = { it.uri.toString() }) { file ->   // stable keys: rows leave out of order
                    PendingFileRow(
                        file = file,
                        onRemove = { onRemovePendingFile(file.uri) },
                        onRetry = { onRetryFile(file.uri) },
                    )
                }
            }

            if (connectedDevices.isNotEmpty()) {
                item {
                    SendRecipientsCard(
                        devices = connectedDevices,
                        selected = selectedTargets,
                        onToggle = onToggleTarget,
                        onClear = onClearTargets,
                    )
                }
            }

            item {
                Spacer(Modifier.height(6.dp))
            }
        }

        Surface(
            modifier = Modifier.fillMaxWidth(),
            color = palette.navigationSurface,
            tonalElevation = 2.dp,
            border = BorderStroke(1.dp, palette.cardBorder),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 18.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f)) {
                    Text(
                        when {
                            connectedDeviceCount == 0 -> "Connect a device to send"
                            targetsUnavailable -> "Selected device is not connected"
                            readyCount == 0 -> "Nothing selected"
                            else -> "$readyCount ready to send"
                        },
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.onSurface,
                    )
                    Text(
                        when {
                            pendingFiles.isNotEmpty() && contentReady ->
                                "${pendingFiles.size} file${if (pendingFiles.size == 1) "" else "s"} + ${
                                    if (writtenTextReady) "written text" else "clipboard"
                                }"

                            pendingFiles.isNotEmpty() ->
                                "${pendingFiles.size} selected file${if (pendingFiles.size == 1) "" else "s"}"

                            writtenTextReady ->
                                "Written text selected"

                            clipboardReady ->
                                "Current clipboard selected"

                            else ->
                                "Choose content above"
                        },
                        style = MaterialTheme.typography.labelSmall,
                        color = palette.mutedText,
                    )
                }
                Spacer(Modifier.width(12.dp))
                Button(
                    onClick = {
                        when {
                            sendAsLink && linkText != null -> onSendLink(linkText)
                            writtenTextReady -> onSendText(writtenText)
                            clipboardReady -> onSend(item)
                        }

                        if (pendingFiles.isNotEmpty()) {
                            onSendFiles()
                        }
                    },
                    enabled = canSend && !sendingFiles,
                    shape = RoundedCornerShape(12.dp),
                ) {
                    if (sendingFiles) {
                        androidx.compose.material3.CircularProgressIndicator(
                            modifier = Modifier.size(
                                17.dp
                            ), strokeWidth = 2.dp
                        )
                    } else {
                        Icon(
                            Icons.AutoMirrored.Filled.Send,
                            contentDescription = null,
                            modifier = Modifier.size(18.dp)
                        )
                    }
                    Spacer(Modifier.width(7.dp))
                    Text(if (sendingFiles) "Preparing…" else "Send")
                }
            }
        }
    }
}

@Composable
private fun PendingFileRow(file: OutgoingFile, onRemove: () -> Unit, onRetry: () -> Unit) {
    val palette = LocalClipxPalette.current
    val failed = file.phase == SendPhase.FAILED
    val big =
        file.size > 20L * 1024 * 1024          // small files finish too fast to be worth a bar
    val accent = if (failed) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary
    val busy = file.phase != null && !failed

    GlassCard(modifier = Modifier.padding(horizontal = 18.dp, vertical = 4.dp)) {
        Column(Modifier.fillMaxWidth()) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier.fillMaxWidth()
            ) {
                Icon(
                    if (failed) Icons.Filled.ErrorOutline else Icons.AutoMirrored.Filled.InsertDriveFile,
                    contentDescription = null, tint = accent, modifier = Modifier.size(21.dp),
                )
                Spacer(Modifier.width(11.dp))
                Column(Modifier.weight(1f)) {
                    Text(
                        file.name, maxLines = 1, overflow = TextOverflow.Ellipsis,
                        color = MaterialTheme.colorScheme.onSurface,
                        style = MaterialTheme.typography.bodyMedium,
                    )
                    Text(
                        when (file.phase) {
                            null -> "${file.mimeType}  ·  ${formatFileSize(file.size)}"
                            SendPhase.QUEUED -> "Waiting for its turn…"
                            SendPhase.PREPARING ->
                                if (big) "Getting ready… ${((file.progress ?: 0f) * 100).toInt()}%  ·  large files take a moment"
                                else "Getting ready…"

                            SendPhase.OFFERING -> "Sending offer…"
                            SendPhase.FAILED -> file.error ?: "Couldn't prepare this file"
                        },
                        color = if (failed) MaterialTheme.colorScheme.error else palette.mutedText,
                        style = MaterialTheme.typography.labelSmall,
                    )
                }
                if (failed) TextButton(onClick = onRetry) { Text("Retry") }
                IconButton(onClick = onRemove, enabled = file.phase != SendPhase.OFFERING) {
                    Icon(
                        Icons.Filled.Clear,
                        contentDescription = if (busy) "Cancel ${file.name}" else "Remove ${file.name}",
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            if (file.phase == SendPhase.PREPARING && big) {
                Spacer(Modifier.height(8.dp))
                val p = file.progress
                if (p != null) LinearProgressIndicator(
                    progress = { p },
                    modifier = Modifier.fillMaxWidth()
                )
                else LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
            }
        }
    }
}

@Composable
fun DiagnosticsScreen(
    logs: List<String>,
    onBack: () -> Unit,
    onRefresh: () -> Unit,
    onClear: () -> Unit,
) {
    val palette = LocalClipxPalette.current
    val clipboardManager = LocalClipboardManager.current
    val listState = rememberLazyListState()
    val elevated by remember { derivedStateOf { listState.canScrollBackward } }
    LaunchedEffect(Unit) {
        while (true) {
            onRefresh(); delay(1_000.milliseconds)
        }
    }
    LaunchedEffect(logs.lastOrNull()) { if (logs.isNotEmpty()) listState.animateScrollToItem(logs.lastIndex) }
    Column(modifier = Modifier.fillMaxSize()) {
        ScreenHeader(
            "Help & diagnostics",
            onBack,
            elevated = elevated,
            rightContent = {
                IconButton(onClick = onRefresh) {
                    Icon(
                        Icons.Filled.Refresh,
                        contentDescription = "Refresh diagnostics",
                        tint = MaterialTheme.colorScheme.onSurface
                    )
                }
                IconButton(
                    onClick = { clipboardManager.setText(AnnotatedString(logs.joinToString("\n"))) },
                    enabled = logs.isNotEmpty()
                ) {
                    Icon(
                        Icons.Filled.ContentCopy,
                        contentDescription = "Copy diagnostic logs",
                        tint = MaterialTheme.colorScheme.onSurface
                    )
                }
                IconButton(onClick = onClear, enabled = logs.isNotEmpty()) {
                    Icon(
                        Icons.Filled.DeleteForever,
                        contentDescription = "Clear diagnostic logs",
                        tint = MaterialTheme.colorScheme.onSurface
                    )
                }
            },
        )
        GlassCard(modifier = Modifier.padding(horizontal = 18.dp, vertical = 5.dp)) {
            Text(
                "Live diagnostic logs",
                style = MaterialTheme.typography.titleMedium,
                color = MaterialTheme.colorScheme.onSurface
            )
            Spacer(Modifier.height(5.dp))
            Text(
                "This in-memory feed keeps up to 250 recent ClipX core/bridge events while the app process is running. It is not the full Android system log. Review entries before sharing them.",
                style = MaterialTheme.typography.bodySmall,
                color = palette.mutedText
            )
        }
        LazyColumn(
            state = listState,
            modifier = Modifier
                .weight(1f)
                .fillMaxWidth(),
            contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 4.dp, bottom = 16.dp)
        ) {
            if (logs.isEmpty()) item {
                Text(
                    "Waiting for ClipX events…",
                    style = MaterialTheme.typography.bodyMedium,
                    color = palette.mutedText,
                    modifier = Modifier.padding(horizontal = 8.dp, vertical = 16.dp)
                )
            } else items(logs) { line ->
                SelectionContainer {
                    Text(
                        line,
                        style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace),
                        color = MaterialTheme.colorScheme.onSurface,
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 6.dp, vertical = 3.dp)
                    )
                }
            }
        }
    }
}


@Composable
private fun CurrentClipboardItem(
    item: SystemClipboardItem,
    onClear: () -> Unit,
) {
    val palette = LocalClipxPalette.current

    GlassCard(
        modifier = Modifier
            .padding(horizontal = 18.dp, vertical = 4.dp)
            .border(
                1.dp,
                MaterialTheme.colorScheme.primary,
                RoundedCornerShape(12.dp),
            )
            .clickable(onClick = onClear),
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Icon(
                when {
                    item.isImage -> Icons.Filled.Image
                    item.isFile -> Icons.AutoMirrored.Filled.InsertDriveFile
                    else -> Icons.Filled.ContentCopy
                },
                contentDescription = null,
                tint = MaterialTheme.colorScheme.primary,
                modifier = Modifier.size(22.dp),
            )

            Spacer(Modifier.width(12.dp))

            Column(Modifier.weight(1f)) {
                Text(
                    item.fileName
                        ?: item.text
                        ?: if (item.isImage) {
                            "Image clipboard content"
                        } else {
                            "Unsupported clipboard content"
                        },
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurface,
                    maxLines = 3,
                    overflow = TextOverflow.Ellipsis,
                )

                Spacer(Modifier.height(4.dp))

                Text(
                    when {
                        item.isFile -> "File • ${formatFileSize(item.fileSize)}"
                        item.isImage -> "Image • sendable"
                        item.isRichText -> "Rich text • sendable"
                        item.isText -> "Text • sendable"
                        else -> item.mimeTypes.joinToString().ifBlank { "Unsupported" }
                    },
                    style = MaterialTheme.typography.labelSmall,
                    color = palette.mutedText,
                )
            }

            if (item.canSend) {
                Icon(
                    Icons.Filled.Clear,
                    contentDescription = "Remove clipboard",
                    tint = MaterialTheme.colorScheme.primary,
                    modifier = Modifier
                        .padding(start = 10.dp)
                        .size(20.dp),
                )
            }
        }
    }
}

private fun formatFileSize(size: Long): String = when {
    size >= 1L shl 30 -> "%.1f GB".format(size.toDouble() / (1L shl 30))
    size >= 1L shl 20 -> "%.1f MB".format(size.toDouble() / (1L shl 20))
    size >= 1L shl 10 -> "%.0f KB".format(size.toDouble() / (1L shl 10))
    else -> "$size B"
}

@Suppress("UNUSED")
@Composable
fun HistoryScreen(
    items: List<ClipxHistoryItem>,
    search: Boolean,
    fileTransfers: Map<String, com.godiegh.clipx.FileTransferUi>,
    onSearchChange: (Boolean) -> Unit,
    onBack: () -> Unit,
    onClearAll: () -> Unit,
    onItemActions: (ClipxHistoryItem) -> Unit,
    onCopyItem: (ClipxHistoryItem) -> Unit,
    onPauseTransfer: (ClipxHistoryItem) -> Unit = {},
    onResumeTransfer: (ClipxHistoryItem) -> Unit = {},
    onCancelTransfer: (ClipxHistoryItem) -> Unit = {},
) {
    var query by remember { mutableStateOf("") }
    val palette = LocalClipxPalette.current
    val filtered = items.filter {
        query.isBlank() || it.content.contains(
            query,
            ignoreCase = true
        ) || it.sourceDevice.contains(query, ignoreCase = true)
    }
    val listState = rememberLazyListState()
    val elevated by remember { derivedStateOf { listState.canScrollBackward } }

    Column(modifier = Modifier.fillMaxSize()) {
        if (search) {
            TopBarSurface(elevated = elevated) {
                IconButton(onClick = { query = ""; onSearchChange(false) }) {
                    Icon(
                        Icons.Filled.Clear,
                        contentDescription = "Close search",
                        tint = MaterialTheme.colorScheme.onSurface
                    )
                }
                OutlinedTextField(
                    value = query,
                    onValueChange = { query = it },
                    modifier = Modifier.weight(1f),
                    singleLine = true,
                    shape = RoundedCornerShape(50),
                    placeholder = {
                        Text(
                            "Search history",
                            color = palette.mutedText,
                            style = MaterialTheme.typography.bodyMedium
                        )
                    },
                    trailingIcon = if (query.isNotEmpty()) {
                        {
                            IconButton(onClick = { query = "" }) {
                                Icon(
                                    Icons.Filled.Clear,
                                    contentDescription = "Clear search",
                                    tint = palette.mutedText
                                )
                            }
                        }
                    } else null,
                    colors = OutlinedTextFieldDefaults.colors(
                        focusedTextColor = MaterialTheme.colorScheme.onBackground,
                        unfocusedTextColor = MaterialTheme.colorScheme.onBackground,
                        cursorColor = MaterialTheme.colorScheme.primary,
                        focusedBorderColor = MaterialTheme.colorScheme.primary,
                        unfocusedBorderColor = palette.cardBorder,
                        focusedContainerColor = palette.surface,
                        unfocusedContainerColor = palette.surface,
                    ),
                    textStyle = MaterialTheme.typography.bodyMedium,
                )
            }
        } else {
            AppTopBar(
                title = "Clipboard History",
                onBack = null,
                elevated = elevated,
                rightContent = {
                    IconButton(onClick = { onSearchChange(true) }) {
                        Icon(
                            Icons.Filled.Search,
                            contentDescription = "Search history",
                            tint = MaterialTheme.colorScheme.onSurface
                        )
                    }
                    TextButton(onClick = onClearAll, enabled = items.isNotEmpty()) {
                        Text(
                            "Clear all",
                            style = MaterialTheme.typography.labelLarge,
                            color = MaterialTheme.colorScheme.onSurface
                        )
                    }
                },
            )
        }
        LazyColumn(
            state = listState,
            modifier = Modifier.weight(1f),
            contentPadding = PaddingValues(bottom = 18.dp)
        ) {
            item {
                Text(
                    "${filtered.size} items",
                    color = palette.mutedText,
                    style = MaterialTheme.typography.bodyMedium,
                    modifier = Modifier.padding(horizontal = 18.dp, vertical = 2.dp)
                )
            }
            items(filtered, key = { it.id }) { item ->
                HistoryListItem(
                    item,
                    transfer = fileTransfers[item.id],
                    onCopy = { onCopyItem(item) },
                    onActions = { onItemActions(item) },
                    onPause = { onPauseTransfer(item) },
                    onResume = { onResumeTransfer(item) },
                    onCancel = { onCancelTransfer(item) },
                )
            }
        }
    }
}

@Composable
private fun HistoryListItem(
    item: ClipxHistoryItem,
    transfer: com.godiegh.clipx.FileTransferUi?,
    onCopy: () -> Unit,
    onActions: () -> Unit,
    onPause: () -> Unit = {},
    onResume: () -> Unit = {},
    onCancel: () -> Unit = {},
) {
    val palette = LocalClipxPalette.current
    // A running download can be paused or canceled; a paused or interrupted one
    // can be resumed or canceled. "saving" has no controls: all bytes arrived.
    val transferRunning =
        transfer?.state == "requesting" || transfer?.state == "receiving" || transfer?.state == "sending"
    val transferPaused = transfer?.state == "paused" || transfer?.state == "interrupted"
    val transferActive =
        transfer?.state == "requesting" || transfer?.state == "receiving" || transfer?.state == "sending" || transfer?.state == "saving"
    val transferPercent = transfer?.let {
        if (it.total > 0) ((it.done.toFloat() / it.total.toFloat()).coerceIn(
            0f,
            1f
        )) else 0f
    } ?: 0f
    val downloadDisabled = item.fileDownloaded || transferActive
    var offerExpired by remember(item.id, item.fileExpiresAtMs, item.fileDownloaded) {
        mutableStateOf(item.type == ClipType.FILE && !item.fileDownloaded && item.fileExpiresAtMs > 0L && System.currentTimeMillis() >= item.fileExpiresAtMs)
    }
    LaunchedEffect(item.id, item.fileExpiresAtMs, item.fileDownloaded) {
        if (item.type == ClipType.FILE && !item.fileDownloaded && item.fileExpiresAtMs > 0L) {
            val remaining = item.fileExpiresAtMs - System.currentTimeMillis()
            if (remaining > 0L) delay(remaining.milliseconds)
            offerExpired = true
        }
    }
    GlassCard(modifier = Modifier.padding(horizontal = 18.dp, vertical = 4.dp)) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier
                .fillMaxWidth()
                .height(76.dp),
        ) {
            HistoryTypeBadge(item.type)
            Spacer(Modifier.width(10.dp))
            Column(
                Modifier
                    .weight(1f)
                    .height(54.dp), verticalArrangement = Arrangement.Center
            ) {
                Text(
                    item.preview,
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurface,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    "${item.sourceDevice}  •  ${item.ageLabel}",
                    color = palette.mutedText,
                    style = MaterialTheme.typography.labelSmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.padding(top = 3.dp),
                )
            }
            val downloading = item.type == ClipType.FILE && transferActive
            IconButton(
                onClick = onCopy,
                enabled = !offerExpired && !downloadDisabled,
                modifier = Modifier.size(40.dp)
            ) {
                when {
                    item.type != ClipType.FILE -> Icon(
                        Icons.Filled.ContentCopy,
                        contentDescription = "Copy",
                        tint = MaterialTheme.colorScheme.onSurface
                    )

                    downloading -> androidx.compose.material3.CircularProgressIndicator(
                        modifier = Modifier.size(
                            20.dp
                        ), strokeWidth = 2.dp
                    )

                    item.fileDownloaded -> Icon(
                        Icons.Filled.FileOpen,
                        contentDescription = "Downloaded",
                        tint = MaterialTheme.colorScheme.primary
                    )

                    else -> Icon(
                        Icons.Filled.FileDownload,
                        contentDescription = "Download file",
                        tint = MaterialTheme.colorScheme.onSurface
                    )
                }
            }
            IconButton(onClick = onActions, modifier = Modifier.size(36.dp)) {
                Icon(
                    Icons.Filled.MoreVert,
                    contentDescription = "Item actions",
                    tint = MaterialTheme.colorScheme.onSurfaceVariant
                )
            }
        }
        if (item.type == ClipType.FILE) {
            when {
                transfer?.state == "requesting" || transfer?.state == "saving" -> {
                    LinearProgressIndicator(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 4.dp, vertical = 5.dp),
                    )
                }

                else -> {
                    LinearProgressIndicator(
                        progress = { if (item.fileDownloaded || transfer?.state == "complete") 1f else transferPercent },
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 4.dp, vertical = 5.dp),
                    )
                }
            }
            Text(
                when {
                    transfer?.state == "requesting" -> "Starting download…"
                    transfer?.state == "receiving" -> "Downloading · ${"%.0f".format(transferPercent * 100)}%"
                    transfer?.state == "saving" -> "Saving file…"
                    transfer?.state == "paused" -> "Paused · ${"%.0f".format(transferPercent * 100)}% · tap to resume"
                    transfer?.state == "interrupted" -> "Interrupted · ${
                        "%.0f".format(
                            transferPercent * 100
                        )
                    }% · tap to resume"

                    transfer?.state == "cancelled" -> "Download cancelled · tap to download again"
                    transfer?.state == "expired" -> "Offer expired"
                    item.fileDownloaded -> "Download finished"
                    transfer?.state == "complete" -> "Download finished"
                    transfer?.state == "failed" -> "Download failed · tap to retry"
                    else -> "Available for download for up to 24 hours"
                },
                style = MaterialTheme.typography.labelSmall,
                color = palette.mutedText,
                modifier = Modifier.padding(horizontal = 4.dp, vertical = 2.dp),
            )
            if (!item.fileDownloaded && (transferRunning || transferPaused)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.End,
                ) {
                    if (transferPaused) {
                        TextButton(onClick = onResume) { Text("Resume") }
                    } else {
                        TextButton(onClick = onPause) { Text("Pause") }
                    }
                    TextButton(onClick = onCancel) { Text("Cancel") }
                }
            }
        }
    }
}

private fun connectionLabel(status: ConnectionStatus): String = when (status) {
    ConnectionStatus.CONNECTED -> "Connected"
    ConnectionStatus.CONNECTING -> "Connecting…"
    ConnectionStatus.DISCONNECTED -> "Disconnected"
    ConnectionStatus.UNAVAILABLE -> "Unavailable"
}

/**
 * The questions a scanned network can raise. They live above every screen,
 * because a code can be scanned from more than one of them.
 */
@Composable
fun JoinDialogs(model: NetworkGuidanceModel, onOpenVpnSettings: () -> Unit) {
    // A VPN is on: it can block the connection, and only the user can turn it off.
    model.vpnWarning?.let {
        AlertDialog(
            onDismissRequest = model::cancelVpnWarning,
            title = { Text("A VPN is on") },
            text = {
                Text(
                    "A VPN can stop Clipx from reaching the other device. " +
                            "Turn it off first, then scan the code again."
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    model.cancelVpnWarning()
                    onOpenVpnSettings()
                }) { Text("Open VPN settings") }
            },
            dismissButton = { TextButton(onClick = model::confirmVpnWarning) { Text("Join anyway") } },
        )
    }

    // A join that would replace the Wi-Fi connection the phone has now.
    model.pendingJoin?.let { (ssid, _) ->
        AlertDialog(
            onDismissRequest = model::cancelJoin,
            title = { Text("Leave your current network?") },
            text = {
                Text("Joining \"$ssid\" can disconnect this phone from the Wi-Fi network it is on now.")
            },
            confirmButton = { TextButton(onClick = model::confirmJoin) { Text("Join anyway") } },
            dismissButton = { TextButton(onClick = model::cancelJoin) { Text("Cancel") } },
        )
    }

    // How to join the scanned network.
    model.joinChoice?.let { (ssid, _) ->
        var rememberChoice by remember { mutableStateOf(false) }
        AlertDialog(
            onDismissRequest = model::cancelJoinChoice,
            title = { Text("Join this network") },
            text = {
                Column {
                    Text(
                        "How should this phone join \"$ssid\"?\n\nJoin with Android saves it like a " +
                                "normal Wi-Fi network, which can be faster on some phones."
                    )
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier
                            .padding(top = 8.dp)
                            .clickable { rememberChoice = !rememberChoice },
                    ) {
                        Checkbox(
                            checked = rememberChoice,
                            onCheckedChange = { rememberChoice = it })
                        Text("Remember my choice")
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { model.chooseJoin(JoinMode.ANDROID, rememberChoice) }) {
                    Text("Join with Android")
                }
            },
            dismissButton = {
                TextButton(onClick = { model.chooseJoin(JoinMode.CLIPX, rememberChoice) }) {
                    Text("Join with ClipX")
                }
            },
        )
    }
}
