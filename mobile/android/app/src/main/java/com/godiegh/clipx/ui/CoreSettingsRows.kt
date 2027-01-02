package com.godiegh.clipx.ui

import android.text.format.Formatter
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import com.godiegh.clipx.CoreSettingsModel

@Composable
internal fun CoreSwitchRow(
    model: CoreSettingsModel,
    title: String,
    key: String,
    checked: Boolean?,
    hint: String? = null,
    first: Boolean = false,
) {
    SettingRow(title, hint, first = first) {
        RealSwitch(checked == true, enabled = checked != null) { model.set(key, it) }
    }
}

@Composable
internal fun CoreChoiceRow(
    model: CoreSettingsModel,
    title: String,
    key: String,
    current: Int?,
    choices: List<Int>,
    unit: String = "",
    hint: String? = null,
    first: Boolean = false,
) {
    var open by remember { mutableStateOf(false) }
    SettingRow(title, hint, first = first, onClick = { if (current != null) open = true }) {
        Box {
            LinkValue(current?.let { "$it$unit" } ?: "…", dropdown = true)
            DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
                choices.forEach { choice ->
                    DropdownMenuItem(
                        text = { Text("$choice$unit") },
                        onClick = {
                            open = false
                            model.set(key, choice)
                        },
                    )
                }
            }
        }
    }
}

@Composable
internal fun PortRows(model: CoreSettingsModel) {
    val values = model.values
    var editing by rememberSaveable { mutableStateOf(false) }
    var text by rememberSaveable { mutableStateOf("") }
    SettingRow(
        "Port",
        "Applies after a restart",
        onClick = {
            if (values != null) {
                text = values.port.toString()
                editing = true
            }
        },
    ) {
        LinkValue(values?.port?.toString() ?: "…")
    }
    if (values?.restartRequired == true) {
        SettingRow("Restart to apply", "Disconnects for a moment") {
            SettingAction("Restart", enabled = true, onClick = model::restart)
        }
    }
    if (!editing) return
    val port = text.toIntOrNull()?.takeIf { it in 1024..65535 }
    AlertDialog(
        onDismissRequest = { editing = false },
        title = { Text("Port") },
        text = {
            OutlinedTextField(
                value = text,
                onValueChange = { text = it.filter(Char::isDigit).take(5) },
                label = { Text("1024 to 65535") },
                singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
            )
        },
        confirmButton = {
            TextButton(
                enabled = port != null,
                onClick = {
                    editing = false
                    port?.let { model.set("port", it) }
                },
            ) { Text("Save") }
        },
        dismissButton = { TextButton(onClick = { editing = false }) { Text("Cancel") } },
    )
}

@Composable
internal fun StorageUsageRow(model: CoreSettingsModel, historyCount: Int) {
    val context = LocalContext.current
    var showing by rememberSaveable { mutableStateOf(false) }
    // Read on opening the screen and after history is cleared.
    LaunchedEffect(model.values != null, historyCount) { model.loadStorage() }
    val usage = model.storage
    val logDir = java.io.File(context.filesDir, "logs")
    fun logBytes() = logDir.listFiles().orEmpty().sumOf { it.length() }
    var logs by androidx.compose.runtime.remember {
        androidx.compose.runtime.mutableLongStateOf(logBytes())
    }
    LaunchedEffect(showing) { logs = logBytes() }
    fun size(bytes: Long) = Formatter.formatShortFileSize(context, bytes)
    SettingRow("Storage usage", first = true, onClick = { if (usage != null) showing = true }) {
        LinkValue(usage?.let { size(it.total + logs) } ?: "…")
    }
    if (!showing || usage == null) return
    AlertDialog(
        onDismissRequest = { showing = false },
        title = { Text("Storage usage") },
        text = {
            Column {
                Text("Clipboard history: ${size(usage.history)}")
                Text("Offered files: ${size(usage.offers)}")
                Text("Unfinished downloads: ${size(usage.incoming)}")
                Text("Logs: ${size(logs)}")
                TextButton(onClick = {
                    logDir.listFiles().orEmpty().forEach { it.delete() }
                    com.godiegh.clipx.ffi.clearLogEntries()
                    logs = logBytes()
                }) { Text("Clear logs") }
            }
        },
        confirmButton = { TextButton(onClick = { showing = false }) { Text("Close") } },
    )
}
