package com.godiegh.clipx.ui

import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.Crossfade
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandHorizontally
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.shrinkHorizontally
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.interaction.collectIsDraggedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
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
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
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
import androidx.compose.material.icons.filled.Fullscreen
import androidx.compose.material.icons.filled.Image
import androidx.compose.material.icons.filled.Link
import androidx.compose.material.icons.filled.MoreHoriz
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.QrCodeScanner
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
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.lerp
import androidx.compose.ui.unit.sp
import androidx.core.content.edit
import com.godiegh.clipx.CardPhase
import com.godiegh.clipx.ClipType
import com.godiegh.clipx.ClipxApplication
import com.godiegh.clipx.ClipxLog
import com.godiegh.clipx.ClipxPermissions
import com.godiegh.clipx.ConnectionStatus
import com.godiegh.clipx.DeviceType
import com.godiegh.clipx.FloatingButtonPrefs
import com.godiegh.clipx.JoinMode
import com.godiegh.clipx.NetworkGuidanceModel
import com.godiegh.clipx.OutgoingFile
import com.godiegh.clipx.P2pPhase
import com.godiegh.clipx.P2pPrefs
import com.godiegh.clipx.P2pStatus
import com.godiegh.clipx.PairedDevice
import com.godiegh.clipx.R
import com.godiegh.clipx.SendPhase
import com.godiegh.clipx.SystemClipboardItem
import com.godiegh.clipx.ffi.MobileNetworkGuidance
import com.godiegh.clipx.ffi.MobileWifiRadio
import com.godiegh.clipx.joinNotice
import com.godiegh.clipx.joiningNotice
import com.godiegh.clipx.qrBitmap
import com.godiegh.clipx.shareHint
import com.godiegh.clipx.ui.theme.LocalClipxPalette
import com.godiegh.clipx.wifiQrPayload
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import kotlin.math.abs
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
 * desktop one: rounded, framed on light themes, with the Clipx mark over the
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

/** Keep in step with HINTS in the desktop app (P2pCard.tsx). */
private val P2P_HINTS = listOf(
    "Searching for nearby Clipx devices…",
    "Open Clipx on your other device too.",
    "Keep the Nearby Devices screen open on both devices.",
    "Keep the devices close together.",
)

/** The status under the radar. Each new line rises in as the last one leaves. */
@Composable
private fun P2pStatusLine(status: String) {
    val palette = LocalClipxPalette.current
    val step = P2P_HINTS.indexOf(status)
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        AnimatedContent(
            targetState = status,
            transitionSpec = {
                (slideInVertically(tween(450)) { it / 2 } + fadeIn(tween(450))) togetherWith
                        (slideOutVertically(tween(350)) { -it / 2 } + fadeOut(tween(250)))
            },
            label = "p2pStatus",
        ) { text ->
            Text(
                text,
                color = palette.mutedText,
                style = MaterialTheme.typography.bodySmall,
                textAlign = TextAlign.Center,
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 32.dp, vertical = 4.dp),
            )
        }
        // Dots only while the search hints are rotating.
        if (step >= 0) {
            Row(horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                P2P_HINTS.indices.forEach { index ->
                    val width by animateDpAsState(
                        targetValue = if (index == step) 16.dp else 5.dp,
                        animationSpec = tween(350),
                        label = "p2pDot",
                    )
                    Box(
                        Modifier
                            .size(width = width, height = 5.dp)
                            .background(
                                if (index == step) MaterialTheme.colorScheme.primary
                                else palette.mutedText.copy(alpha = .3f),
                                RoundedCornerShape(3.dp),
                            )
                    )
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
    guidance: MobileNetworkGuidance?,
    onRetryNearby: () -> Unit,
    onOpenP2pSettings: () -> Unit,
) {
    val palette = LocalClipxPalette.current
    val listState = rememberLazyListState()
    val elevated by remember { derivedStateOf { listState.canScrollBackward } }
    val context = LocalContext.current
    val p2pPhase by P2pStatus.phase.collectAsState()
    val p2pError by P2pStatus.error.collectAsState()
    val needsPermission = ClipxPermissions.missingNearby(context).isNotEmpty() &&
            ClipxPermissions.nearbyDeclined(context)
    var p2pHint by remember { mutableStateOf(0) }
    LaunchedEffect(guidance?.p2pActive) {
        p2pHint = 0
        while (guidance?.p2pActive == true) {
            delay(4_000.milliseconds)
            p2pHint = (p2pHint + 1) % P2P_HINTS.size
        }
    }
    val p2pStatus = when {
        guidance == null -> null
        !guidance.canWifiDirectP2p -> "Wi-Fi Direct P2P is not supported on this phone."
        !P2pPrefs.isEnabled(context) -> "Wi-Fi Direct P2P is turned off."
        p2pPhase == P2pPhase.CONNECTED -> "Connected through Wi-Fi Direct P2P."
        p2pPhase == P2pPhase.CONNECTING -> "Connecting over Wi-Fi Direct P2P…"
        p2pPhase == P2pPhase.SETTING_UP -> "Almost there, setting up the connection…"
        p2pPhase == P2pPhase.DISCONNECTING -> "Disconnecting Wi-Fi Direct P2P…"
        needsPermission -> "Wi-Fi Direct needs your permission to find nearby devices."
        p2pError != null -> p2pError
        guidance.wifiRadio == MobileWifiRadio.OFF -> "Turn on Wi-Fi to use Wi-Fi Direct P2P."
        guidance.p2pActive -> P2P_HINTS[p2pHint]
        guidance.busy == "start_p2p" -> "Starting Wi-Fi Direct P2P…"
        else -> guidance.lastError.ifEmpty { "Wi-Fi Direct P2P is not searching." }
    }
    val canRetry = guidance != null && guidance.canWifiDirectP2p && !guidance.p2pActive &&
            guidance.busy.isEmpty() && p2pPhase == P2pPhase.IDLE &&
            guidance.wifiRadio != MobileWifiRadio.OFF && P2pPrefs.isEnabled(context)

    // The radar means Wi-Fi Direct P2P is on and at work.
    val p2pOff = guidance?.canWifiDirectP2p == true && !P2pPrefs.isEnabled(context)
    val showRadar = guidance?.canWifiDirectP2p == true && !p2pOff &&
            (guidance.p2pActive || p2pPhase == P2pPhase.CONNECTING ||
                    p2pPhase == P2pPhase.SETTING_UP)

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
                    // Grows into place, so the text below slides instead of jumping.
                    AnimatedVisibility(
                        visible = showRadar,
                        enter = expandVertically(tween(450)) + fadeIn(tween(450)) +
                                scaleIn(tween(450), initialScale = .8f),
                        exit = shrinkVertically(tween(300)) + fadeOut(tween(200)) +
                                scaleOut(tween(300), targetScale = .8f),
                    ) {
                        ScanRadar()
                    }
                    AnimatedVisibility(visible = !showRadar) {
                        Spacer(Modifier.height(18.dp))
                    }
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
                    p2pStatus?.let { P2pStatusLine(it) }
                    if (p2pOff) {
                        TextButton(onClick = onOpenP2pSettings) { Text("Open Settings") }
                    }
                    if (canRetry) {
                        TextButton(onClick = {
                            ClipxPermissions.clearNearbyDeclined(context)
                            onRetryNearby()
                        }) { Text(if (needsPermission) "Allow" else "Try again") }
                    }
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
                                "Auto send when Clipx opens",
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
                            "Sends your copied text when you open Clipx.",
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
                            "Copy something in any app, then tap the Clipx button to send it. " +
                                    "Clipx only reads the clipboard when you tap.",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(top = 6.dp),
                        )
                    }
                }
                if (showOverlayExplainer) {
                    OverlayPermissionDialog(onDismiss = { showOverlayExplainer = false })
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

private val LogClock = DateTimeFormatter.ofPattern("HH:mm:ss")

private val LogDay = DateTimeFormatter.ofPattern("EEE d MMM yyyy")
private val LogStamp = DateTimeFormatter.ofPattern("yyyy-MM-dd'T'HH:mm:ssxxx")

/** The bridge's leading UTC timestamp in the device's zone, if the line has one. */
private fun logTime(line: String) = runCatching {
    Instant.parse(line.substringBefore(' ')).atZone(ZoneId.systemDefault())
}.getOrNull()

/** For copied reports: keeps the date and the offset. */
internal fun copyLogLine(line: String): String {
    val time = logTime(line) ?: return line
    return LogStamp.format(time) + " " + line.substringAfter(' ')
}

@Composable
internal fun LogRow(line: String) {
    val muted = LocalClipxPalette.current.mutedText
    val accent = MaterialTheme.colorScheme.primary
    val time = logTime(line)
    val rest = if (time != null) line.substringAfter(' ') else line
    val level = rest.substringBefore(' ')
    val body = rest.substringAfter(' ').trimStart()
    val levelColor = when (level) {
        "ERROR" -> com.godiegh.clipx.ui.theme.ClipxError
        "WARN" -> com.godiegh.clipx.ui.theme.ClipxWarning
        "INFO" -> accent
        else -> muted
    }
    val text = buildAnnotatedString {
        if (time != null) withStyle(SpanStyle(color = muted)) { append(LogClock.format(time) + " ") }
        withStyle(SpanStyle(color = levelColor, fontWeight = FontWeight.Bold)) {
            append(level.padEnd(5) + " ")
        }
        withStyle(SpanStyle(color = muted)) { append(body.substringBefore(' ')) }
        if (' ' in body) append(" " + body.substringAfter(' '))
    }
    SelectionContainer {
        Text(
            text,
            style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace),
            color = MaterialTheme.colorScheme.onSurface,
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(6.dp))
                .background(if (level == "ERROR") levelColor.copy(alpha = 0.08f) else Color.Transparent)
                .padding(horizontal = 6.dp, vertical = 3.dp),
        )
    }
}

@Composable
fun DiagnosticsScreen(
    logs: List<String>,
    guidance: MobileNetworkGuidance?,
    vpnActive: Boolean,
    onOpenHelp: (String) -> Unit,
    onBack: () -> Unit,
    onRefresh: () -> Unit,
    onClear: () -> Unit,
) {
    val palette = LocalClipxPalette.current
    val clipboardManager = LocalClipboardManager.current
    val listState = rememberLazyListState()
    val elevated by remember { derivedStateOf { listState.canScrollBackward } }
    val context = LocalContext.current
    val version = remember {
        runCatching {
            context.packageManager.getPackageInfo(context.packageName, 0).versionName
        }.getOrNull() ?: "unknown"
    }
    val coreStatus = if (guidance != null) "running" else "not reachable"
    val levels = listOf("Errors", "Warnings", "Info", "Debug")
    val connectionError by P2pStatus.error.collectAsState()
    val prefs = remember {
        context.getSharedPreferences(
            "diagnostics",
            android.content.Context.MODE_PRIVATE
        )
    }
    var level by remember { mutableStateOf(prefs.getString("level", "Debug") ?: "Debug") }
    var source by remember { mutableStateOf(prefs.getString("source", "Core") ?: "Core") }
    LaunchedEffect(level, source) {
        prefs.edit { putString("level", level).putString("source", source) }
    }
    val shown = remember(logs, level, source) {
        logs.filter { line ->
            val target = line.split(' ').filter { it.isNotEmpty() }.getOrNull(2).orEmpty()
            val fromCore = target.startsWith("clipx_core")
            (source == "All" || (source == "Core") == fromCore) &&
                    // Lines read "<time> <LEVEL> <target> <fields>".
                    run {
                        val rank = when (line.split(' ').getOrNull(1)) {
                            "ERROR" -> 0
                            "WARN" -> 1
                            "INFO" -> 2
                            else -> 3
                        }
                        rank <= levels.indexOf(level)
                    }
        }
    }
    var fullScreen by rememberSaveable { mutableStateOf(false) }
    // -1 or 1 right after a level switch (the side the list comes in from), easing to 0.
    val listShift = remember { Animatable(0f) }
    val scope = rememberCoroutineScope()
    // What is wrong, in the user's terms, and the Help topic that says what to do.
    val problems = buildList {
        if (guidance != null) {
            if (guidance.wifiRadio == MobileWifiRadio.OFF) add("Wi-Fi is off." to "no-network")
            else if (guidance.noNetwork) add("Not connected to a local network." to "no-network")
            if (guidance.quietNetwork) add("No other Clipx device has been heard." to "discovery")
            if (guidance.canWifiDirectP2p && ClipxPermissions.nearbyDeclined(context) &&
                ClipxPermissions.missingNearby(context).isNotEmpty()
            ) add("Wi-Fi Direct is missing a permission." to "permissions")
            if (guidance.lastError.isNotEmpty()) add(guidance.lastError to "discovery")
        }
        if (vpnActive) add("A VPN is on and may hide nearby devices." to "vpn")
        connectionError?.let { add(it to "p2p") }
    }
    LaunchedEffect(Unit) {
        while (true) {
            onRefresh(); delay(1_000.milliseconds)
        }
    }
    LaunchedEffect(shown.lastOrNull()) {
        if (shown.isNotEmpty()) listState.animateScrollToItem(shown.lastIndex)
    }
    val copyLines: (List<String>) -> Unit = { lines ->
        val header = "Clipx diagnostic report\nApplication version: $version\n" +
                "Platform: Android ${android.os.Build.VERSION.RELEASE}\n" +
                "Core status: $coreStatus\n\n"
        val maxBodyChars = 300_000
        val selectedLines = ArrayDeque<String>()
        var totalChars = 0

        for (i in lines.indices.reversed()) {
            val line = copyLogLine(lines[i])
            val separatorChars = if (selectedLines.isEmpty()) 0 else 1
            if (selectedLines.isNotEmpty() && totalChars + separatorChars + line.length > maxBodyChars) {
                break
            }
            selectedLines.addFirst(line)
            totalChars += separatorChars + line.length
        }

        val truncated = selectedLines.size < lines.size
        val marker = if (truncated) "[...truncated earlier lines...]\n" else ""
        val clipText = AnnotatedString(header + marker + selectedLines.joinToString("\n"))

        runCatching { clipboardManager.setText(clipText) }
            .onFailure { ClipxLog.e("Diagnostics", "copy failed", it) }

    }
    val copyLogs: () -> Unit = { copyLines(shown) }
    if (fullScreen) {
        FullScreenLogs(shown, copyLines, onClear) { fullScreen = false }
    }
    Column(modifier = Modifier.fillMaxSize()) {
        ScreenHeader(
            "Diagnostics",
            onBack,
            elevated = elevated,
            rightContent = {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    TextButton(onClick = { onOpenHelp("discovery") }) { Text("Help") }
                    LogsMenu(onClear)
                }
            },
        )
        GlassCard(modifier = Modifier.padding(horizontal = 18.dp, vertical = 5.dp)) {
            Text(
                "Application version $version · Core status: $coreStatus",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurface
            )
            problems.forEach { (text, topic) ->
                Text(
                    "$text  Learn more ›",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.primary,
                    modifier = Modifier
                        .fillMaxWidth()
                        .clickable { onOpenHelp(topic) }
                        .padding(vertical = 6.dp),
                )
            }
        }
        GlassCard(modifier = Modifier.padding(horizontal = 18.dp, vertical = 5.dp)) {
            LogsHeader(
                source = source,
                onSource = { source = it },
            )
            Spacer(Modifier.height(5.dp))
            Text(
                "This in-memory feed keeps the number of recent Clipx events chosen above; the last 7 days are also saved on this device. It is not the full Android system log. Review entries before sharing them.",
                style = MaterialTheme.typography.bodySmall,
                color = palette.mutedText
            )
        }
        val logShape = RoundedCornerShape(24.dp) // follows the tab pill's curve
        Column(
            modifier = Modifier
                .weight(1f)
                .fillMaxWidth()
                .padding(start = 18.dp, end = 18.dp, top = 5.dp, bottom = 12.dp)
                .clip(logShape)
                .background(palette.card)
                .border(1.dp, palette.cardBorder, logShape),
        ) {
            GlideTabs(
                options = levels,
                selected = levels.indexOf(level),
                onSelect = { index ->
                    val from = levels.indexOf(level)
                    if (index != from) {
                        level = levels[index]
                        scope.launch {
                            listShift.snapTo(if (index > from) 1f else -1f)
                            listShift.animateTo(
                                0f,
                                spring(dampingRatio = 0.8f, stiffness = Spring.StiffnessMediumLow),
                            )
                        }
                    }
                },
                track = false,
            )
            HorizontalDivider(color = palette.divider)
            Box(
                Modifier
                    .weight(1f)
                    .fillMaxWidth()
            ) {
                LazyColumn(
                    state = listState,
                    modifier = Modifier
                        .fillMaxSize()
                        .graphicsLayer {
                            translationX = listShift.value * 48.dp.toPx()
                            alpha = 1f - abs(listShift.value).coerceAtMost(1f)
                        },
                    // Top room so the floating actions never hide the oldest line.
                    contentPadding = PaddingValues(
                        start = 8.dp,
                        end = 8.dp,
                        top = 54.dp,
                        bottom = 14.dp
                    ),
                ) {
                    if (shown.isEmpty()) item {
                        Text(
                            "Waiting for Clipx events…",
                            style = MaterialTheme.typography.bodyMedium,
                            color = palette.mutedText,
                            modifier = Modifier.padding(horizontal = 8.dp, vertical = 16.dp),
                        )
                    } else itemsIndexed(shown) { index, line ->
                        val day = logTime(line)?.toLocalDate()
                        val previous =
                            shown.getOrNull(index - 1)?.let { logTime(it)?.toLocalDate() }
                        Column {
                            if (day != null && day != previous) {
                                Text(
                                    LogDay.format(day),
                                    style = MaterialTheme.typography.labelSmall,
                                    color = palette.mutedText,
                                    textAlign = TextAlign.Center,
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(vertical = 6.dp),
                                )
                            }
                            LogRow(line)
                        }
                    }
                }
                LogActions(
                    listState = listState,
                    clearEnabled = logs.isNotEmpty(),
                    onCopy = copyLogs,
                    onFullScreen = { fullScreen = true },
                    onClear = onClear,
                    modifier = Modifier
                        .align(Alignment.TopEnd)
                        .padding(8.dp),
                )
            }
        }
    }
}


/** The "…" pill over the logs. Folds away after 5s or when the list is dragged. */
@Composable
private fun LogActions(
    listState: androidx.compose.foundation.lazy.LazyListState,
    clearEnabled: Boolean,
    onCopy: () -> Unit,
    onClear: () -> Unit,
    onFullScreen: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalClipxPalette.current
    var open by rememberSaveable { mutableStateOf(false) }
    // Drags only: new lines auto-scroll the list and must not close the menu.
    val dragged by listState.interactionSource.collectIsDraggedAsState()
    LaunchedEffect(dragged) { if (dragged) open = false }
    LaunchedEffect(open) {
        if (open) {
            delay(5_000.milliseconds)
            open = false
        }
    }
    Row(
        modifier = modifier
            .clip(CircleShape)
            .background(palette.surface)
            .border(1.dp, palette.cardBorder, CircleShape)
            .padding(2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        AnimatedVisibility(
            visible = open,
            enter = expandHorizontally(expandFrom = Alignment.End) + fadeIn(),
            exit = shrinkHorizontally(shrinkTowards = Alignment.End) + fadeOut(),
        ) {
            Row {
                IconButton(onClick = onCopy, modifier = Modifier.size(40.dp)) {
                    Icon(
                        Icons.Filled.ContentCopy,
                        contentDescription = "Copy diagnostic logs",
                        tint = MaterialTheme.colorScheme.onSurface,
                        modifier = Modifier.size(20.dp),
                    )
                }
                IconButton(
                    onClick = onClear,
                    enabled = clearEnabled,
                    modifier = Modifier.size(40.dp)
                ) {
                    Icon(
                        Icons.Filled.DeleteForever,
                        contentDescription = "Clear diagnostic logs",
                        tint = MaterialTheme.colorScheme.onSurface.copy(
                            alpha = if (clearEnabled) 1f else 0.4f,
                        ),
                        modifier = Modifier.size(20.dp),
                    )
                }
                IconButton(onClick = onFullScreen, modifier = Modifier.size(40.dp)) {
                    Icon(
                        Icons.Filled.Fullscreen,
                        contentDescription = "Show logs full screen",
                        tint = MaterialTheme.colorScheme.onSurface,
                        modifier = Modifier.size(20.dp),
                    )
                }
            }
        }
        IconButton(onClick = { open = !open }, modifier = Modifier.size(40.dp)) {
            Crossfade(targetState = open, label = "logActions") { expanded ->
                Icon(
                    if (expanded) Icons.Filled.ChevronRight else Icons.Filled.MoreHoriz,
                    contentDescription = if (expanded) "Hide log actions" else "Show log actions",
                    tint = MaterialTheme.colorScheme.onSurface,
                    modifier = Modifier.size(20.dp),
                )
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
        TopBarSurface(elevated = elevated) {
            HistoryTopBar(
                search = search,
                query = query,
                onQueryChange = { query = it },
                onSearchChange = onSearchChange,
                clearEnabled = items.isNotEmpty(),
                onClearAll = onClearAll,
                modifier = Modifier.weight(1f),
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

/** History title bar. The search pill grows leftwards out of the search icon. */
@Composable
private fun HistoryTopBar(
    search: Boolean,
    query: String,
    onQueryChange: (String) -> Unit,
    onSearchChange: (Boolean) -> Unit,
    clearEnabled: Boolean,
    onClearAll: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalClipxPalette.current
    val accent = MaterialTheme.colorScheme.primary
    val focus = remember { FocusRequester() }
    val focusManager = LocalFocusManager.current
    val density = LocalDensity.current
    var clearWidth by remember { mutableIntStateOf(0) }
    val progress by animateFloatAsState(
        if (search) 1f else 0f,
        spring(dampingRatio = 0.85f, stiffness = Spring.StiffnessMediumLow),
        label = "historySearch",
    )
    val p = progress.coerceIn(0f, 1f)
    val close = {
        focusManager.clearFocus()
        onQueryChange("")
        onSearchChange(false)
    }
    BackHandler(enabled = search, onBack = close)

    BoxWithConstraints(modifier.height(48.dp), contentAlignment = Alignment.CenterEnd) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier
                .fillMaxWidth()
                .alpha(1f - p),
        ) {
            Text(
                "Clipboard History",
                style = MaterialTheme.typography.titleMedium,
                fontWeight = FontWeight.Medium,
                color = MaterialTheme.colorScheme.onSurface,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            IconButton(onClick = { onSearchChange(true) }, enabled = !search) {
                Icon(
                    Icons.Filled.Search,
                    contentDescription = "Search history",
                    tint = MaterialTheme.colorScheme.onSurface,
                )
            }
            TextButton(
                onClick = onClearAll,
                enabled = clearEnabled && !search,
                modifier = Modifier.onSizeChanged { clearWidth = it.width },
            ) {
                Text(
                    "Clear all",
                    style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.onSurface,
                )
            }
        }

        if (search || p > 0.01f) {
            val clearDp = with(density) { clearWidth.toDp() }
            LaunchedEffect(search) { if (search) focus.requestFocus() }
            Row(
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier
                    .padding(end = lerp(clearDp, 0.dp, p))
                    .width(lerp(40.dp, maxWidth, p))
                    .height(38.dp)
                    .graphicsLayer { alpha = (p * 3f).coerceAtMost(1f) }
                    .clip(CircleShape)
                    .background(palette.surface)
                    .border(1.dp, accent.copy(alpha = 0.55f), CircleShape),
            ) {
                IconButton(onClick = close, modifier = Modifier.size(38.dp)) {
                    Icon(
                        Icons.AutoMirrored.Filled.ArrowBack,
                        contentDescription = "Close search",
                        tint = MaterialTheme.colorScheme.onSurface,
                        modifier = Modifier.size(19.dp),
                    )
                }
                BasicTextField(
                    value = query,
                    onValueChange = onQueryChange,
                    singleLine = true,
                    textStyle = MaterialTheme.typography.bodyMedium.copy(
                        color = MaterialTheme.colorScheme.onSurface,
                    ),
                    cursorBrush = SolidColor(accent),
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                    keyboardActions = KeyboardActions(onSearch = { focusManager.clearFocus() }),
                    modifier = Modifier
                        .weight(1f)
                        .focusRequester(focus),
                    decorationBox = { field ->
                        Box(contentAlignment = Alignment.CenterStart) {
                            if (query.isEmpty()) {
                                Text(
                                    "Search history",
                                    color = palette.mutedText,
                                    style = MaterialTheme.typography.bodyMedium,
                                    maxLines = 1,
                                )
                            }
                            field()
                        }
                    },
                )
                if (query.isNotEmpty()) {
                    IconButton(onClick = { onQueryChange("") }, modifier = Modifier.size(38.dp)) {
                        Icon(
                            Icons.Filled.Clear,
                            contentDescription = "Clear search",
                            tint = palette.mutedText,
                            modifier = Modifier.size(17.dp),
                        )
                    }
                }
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
                    Text("Join with Clipx")
                }
            },
        )
    }
}

/** Explains "Display over other apps" before sending the user to Android's screen for it. */
@Composable
internal fun OverlayPermissionDialog(onDismiss: () -> Unit) {
    val context = androidx.compose.ui.platform.LocalContext.current
    AlertDialog(
        onDismissRequest = onDismiss,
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
                onDismiss()
                FloatingButtonPrefs.markPendingEnable(context, true)
                (context.applicationContext as ClipxApplication).holdCore("overlay-settings")
                context.startActivity(FloatingButtonPrefs.overlayPermissionIntent(context))
            }) { Text("Open settings") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}
