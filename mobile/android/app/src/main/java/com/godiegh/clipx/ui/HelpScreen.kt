package com.godiegh.clipx.ui

import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ExpandLess
import androidx.compose.material.icons.filled.ExpandMore
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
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
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.godiegh.clipx.ui.theme.LocalClipxPalette

private data class HelpTopic(
    val title: String,
    val summary: String,
    /** Heading to text, shown when the topic is open. */
    val parts: List<Pair<String, String>>,
    /** Stable name Diagnostics links to; shared with the desktop Help. */
    val id: String = "",
)

private data class HelpSection(val title: String, val topics: List<HelpTopic>)

private fun way(title: String, summary: String, gives: String, setup: String, limits: String) =
    HelpTopic(
        title,
        summary,
        listOf("What you get" to gives, "Set up" to setup, "Limits" to limits),
    )

private fun problem(title: String, steps: String, id: String = "") =
    HelpTopic(title, "What to do", listOf("Try this" to steps), id)

private val helpSections = listOf(
    HelpSection(
        "START HERE",
        listOf(
            HelpTopic(
                "Get two devices talking",
                "Connect, find, pair.",
                listOf(
                    "1. Connect" to "Put both devices on the same network, or use one of the ways below.",
                    "2. Find" to "Keep Clipx running on both. Devices appear by themselves under Nearby Devices.",
                    "3. Pair" to "Tap Pair, check that both show the same code, and confirm on both.",
                ),
            ),
        ),
    ),
    HelpSection(
        "WAYS TO CONNECT",
        listOf(
            way(
                "Same Wi-Fi or wired network",
                "The usual way. Best when you have a router.",
                "Phones and computers find each other automatically, and you keep your Internet. A computer may use a cable to the same router.",
                "Join both devices to the same network. The Windows installer asks to let devices on your local network reach Clipx.",
                "Guest, office, hotel and public networks often stop devices from seeing each other. Speed depends on the router.",
            ),
            way(
                "Hotspot",
                "One device makes the network. No router needed.",
                "The other device joins it like any Wi-Fi network.",
                "Turn on Android's own hotspot, or use Share a network on the home screen and scan the QR code from the other device.",
                "A network made by Clipx has no Internet, and Android picks its name and password. Some phones refuse while connected to Wi-Fi.",
            ),
            way(
                "Fast 5 GHz network (Wi-Fi Direct group)",
                "A password network for large files.",
                "Much faster than a 2.4 GHz link. Any device with 5 GHz Wi-Fi can join, computers included.",
                "Tap Turn On under Fast 5 GHz network, then scan the new QR code on the other device or type the name and password.",
                "Both devices need 5 GHz Wi-Fi. No Internet through it. Some phones drop their router Wi-Fi while it runs.",
            ),
            way(
                "Join with a QR code",
                "Join a network another device is sharing.",
                "No typing of names or passwords.",
                "Tap the QR icon and scan the code. Then tap Connect when Android asks. You can pick how to join in Settings, under Join method.",
                "When Clipx joins, the connection is for Clipx only, so the Wi-Fi icon may not change. Joining can disconnect your current Wi-Fi.",
            ),
            way(
                "Wi-Fi Direct P2P",
                "Phone to phone. No router, name or password.",
                "Two Android phones connect directly. This is not the Wi-Fi Direct group above: that one is a password network that devices join.",
                "Turn on Wi-Fi Direct P2P in Settings and Wi-Fi on both phones. Open Nearby Devices on both and accept the Android prompt if one appears. The moving radar means it is searching.",
                "Android phones only. Both must have Nearby Devices open to connect. Support varies between phones. Android 12 and older also need Location on. It does not run while you share a network.",
            ),
        ),
    ),
    HelpSection(
        "WHEN SOMETHING HAPPENS",
        listOf(
            problem(
                "The other device does not appear",
                "Check both are on the same network and Clipx is running on both. Turn off any VPN. If the network blocks devices, use a hotspot.",
                "discovery",
            ),
            problem(
                "The computer’s firewall blocks Clipx",
                "Other devices on your network must be allowed to reach the computer. On Windows, run the Clipx installer again and accept the firewall request, and remove any rule that blocks Clipx. On Linux or macOS, open Diagnostics on the computer for the steps.",
                "firewall",
            ),
            problem(
                "No local network",
                "Turn Wi-Fi on and join the same network as the other device, or share a hotspot from one of them. Internet access is not needed.",
                "no-network",
            ),
            problem(
                "A VPN is on",
                "A VPN can send traffic away from your local network. Turn it off while you use Clipx.",
                "vpn",
            ),
            problem(
                "Permissions",
                "Wi-Fi Direct and network sharing need permission to find nearby devices (Location on Android 12 and older). Tap Allow on Nearby Devices, or enable it under Android’s app settings for Clipx. Notifications are optional: without them you may miss transfers and requests.",
                "permissions",
            ),
            problem(
                "No radar on Nearby Devices",
                "The radar shows only while Wi-Fi Direct P2P is searching. Read the line under it: turn it on in Settings, turn Wi-Fi on, allow the permission, or tap Try again. Devices on your network still appear without it.",
            ),
            problem(
                "Wi-Fi Direct P2P does not connect",
                "Keep the phones close, with Nearby Devices open on both. Accept the Android prompt. Stop any hotspot. Leave the screen and open it again, or turn Wi-Fi off and on. A connection stays after you leave the screen; turning the setting off ends it.",
                "p2p",
            ),
            problem(
                "Pairing does not finish",
                "A request expires after about 90 seconds, so start again. Look for the approval on the other device. Both must confirm the same code.",
            ),
            problem(
                "A paired device shows as unavailable",
                "Open Clipx on it and check it is still on the same network. Devices come back by themselves. On a computer, closing the window leaves Clipx running in the tray, but Quit stops it.",
            ),
            problem(
                "Copied text does not arrive",
                "Android lets an app read the clipboard only while it is in front. Open Clipx, or use the floating clip button.",
            ),
            problem(
                "Sending is slow",
                "Move closer to the router, or use the Fast 5 GHz network.",
            ),
        ),
    ),
    HelpSection(
        "STAY SAFE",
        listOf(
            HelpTopic(
                "Use networks you trust",
                "Encrypted between devices, but stick to networks you know.",
                listOf(
                    "What is protected" to "Connections between your devices are encrypted with TLS, and only paired devices receive your clipboard.",
                    "What is not" to "The messages devices use to find each other are not encrypted, so others on the network can see that Clipx is running.",
                    "Stay safe" to "Do not use Clipx on a network you do not know or trust.",
                ),
            ),
        ),
    ),
)

@Composable
fun HelpScreen(
    onBack: () -> Unit,
    onOpenP2pSettings: () -> Unit,
    onOpenDiagnostics: () -> Unit,
    initialTopic: String? = null,
) {
    val palette = LocalClipxPalette.current
    val listState = rememberLazyListState()
    LaunchedEffect(initialTopic) {
        // Each section is a header item followed by its topics.
        var index = 0
        for (section in helpSections) {
            index++
            val at = section.topics.indexOfFirst { it.id.isNotEmpty() && it.id == initialTopic }
            if (at >= 0) {
                listState.scrollToItem(index + at)
                return@LaunchedEffect
            }
            index += section.topics.size
        }
    }
    val elevated by remember { derivedStateOf { listState.canScrollBackward } }

    Column(Modifier.fillMaxSize()) {
        ScreenHeader("Help", onBack, elevated = elevated)
        LazyColumn(
            state = listState,
            modifier = Modifier.weight(1f),
            contentPadding = PaddingValues(horizontal = 18.dp, vertical = 12.dp),
        ) {
            helpSections.forEach { section ->
                item {
                    Text(
                        section.title,
                        style = MaterialTheme.typography.labelMedium,
                        fontWeight = FontWeight.SemiBold,
                        color = MaterialTheme.colorScheme.primary,
                        modifier = Modifier.padding(top = 8.dp, bottom = 8.dp),
                    )
                }
                items(section.topics) { topic ->
                    HelpCard(
                        topic,
                        palette.mutedText,
                        topic.id.isNotEmpty() && topic.id == initialTopic
                    )
                    Spacer(Modifier.height(10.dp))
                }
            }
            item {
                TextButton(onClick = onOpenDiagnostics) { Text("Open Diagnostics") }
                TextButton(onClick = onOpenP2pSettings) { Text("Open Wi-Fi Direct P2P setting") }
            }
        }
    }
}

@Composable
private fun HelpCard(
    topic: HelpTopic,
    muted: androidx.compose.ui.graphics.Color,
    startOpen: Boolean,
) {
    var open by rememberSaveable(topic.title, startOpen) { mutableStateOf(startOpen) }
    GlassCard {
        Column(
            Modifier
                .fillMaxWidth()
                .animateContentSize()
                .clickable(role = Role.Button) { open = !open },
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(
                        topic.title,
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                        color = MaterialTheme.colorScheme.onSurface,
                    )
                    Text(topic.summary, style = MaterialTheme.typography.bodySmall, color = muted)
                }
                Icon(
                    if (open) Icons.Filled.ExpandLess else Icons.Filled.ExpandMore,
                    contentDescription = if (open) "Collapse" else "Expand",
                    tint = muted,
                )
            }
            if (open) {
                topic.parts.forEach { (heading, text) ->
                    Spacer(Modifier.height(10.dp))
                    Text(
                        heading,
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.onSurface,
                    )
                    Text(text, style = MaterialTheme.typography.bodyMedium, color = muted)
                }
            }
        }
    }
}
