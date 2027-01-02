package com.godiegh.clipx.ui

import android.content.Context
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.DeleteForever
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.godiegh.clipx.ClipxLog
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream

/** How many recent lines the Diagnostics screen shows. */
object LogLimit {
    val options = listOf(250, 500, 1000, 2000, 5000)
    var value by mutableIntStateOf(1000)
        private set

    private fun prefs(context: Context) =
        context.getSharedPreferences("diagnostics", Context.MODE_PRIVATE)

    fun load(context: Context) {
        value = prefs(context).getInt("limit", 1000)
    }

    fun set(context: Context, limit: Int) {
        value = limit
        prefs(context).edit().putInt("limit", limit).apply()
    }
}

private fun logFiles(context: Context): List<File> =
    File(context.filesDir, "logs").listFiles().orEmpty().sortedByDescending { it.name }

private fun zipLogs(context: Context, target: Uri, days: Int) {
    val stream = context.contentResolver.openOutputStream(target) ?: error("cannot open file")
    ZipOutputStream(stream).use { zip ->
        logFiles(context).take(days).forEach { file ->
            zip.putNextEntry(ZipEntry(file.name))
            file.inputStream().use { it.copyTo(zip) }
            zip.closeEntry()
        }
    }
}

@Composable
private fun Picker(label: String, options: List<String>, onPick: (String) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        TextButton(onClick = { open = true }) { Text(label) }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            options.forEach { option ->
                DropdownMenuItem(
                    text = { Text(option) },
                    onClick = {
                        open = false
                        onPick(option)
                    },
                )
            }
        }
    }
}

@Composable
internal fun LogsHeader(source: String, onSource: (String) -> Unit) {
    val context = LocalContext.current
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text(
            "Live logs",
            style = MaterialTheme.typography.titleMedium,
            color = MaterialTheme.colorScheme.onSurface,
            modifier = Modifier.weight(1f),
        )
        Picker("$source ▾", listOf("Core", "App", "All"), onSource)
        Picker("${LogLimit.value} ▾", LogLimit.options.map { it.toString() }) {
            LogLimit.set(context, it.toInt())
        }
    }
}

@Composable
internal fun LogsMenu(onClear: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var days by rememberSaveable { mutableIntStateOf(7) }
    var open by remember { mutableStateOf(false) }
    val save = rememberLauncherForActivityResult(
        ActivityResultContracts.CreateDocument("application/zip")
    ) { uri ->
        if (uri != null) scope.launch(Dispatchers.IO) {
            runCatching { zipLogs(context, uri, days) }
                .onFailure { ClipxLog.e("Diagnostics", "log export failed", it) }
        }
    }

    fun download(count: Int) {
        open = false
        days = count
        save.launch("clipx-logs.zip")
    }
    Box {
        IconButton(onClick = { open = true }) {
            Icon(
                Icons.Filled.MoreVert,
                contentDescription = "Log files",
                tint = MaterialTheme.colorScheme.onSurface,
            )
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            DropdownMenuItem(text = { Text("Download latest day") }, onClick = { download(1) })
            DropdownMenuItem(text = { Text("Download last 7 days") }, onClick = { download(7) })
            DropdownMenuItem(
                text = { Text("Clear all logs") },
                onClick = {
                    open = false
                    scope.launch {
                        withContext(Dispatchers.IO) { logFiles(context).forEach { it.delete() } }
                        onClear()
                    }
                },
            )
        }
    }
}

@Composable
internal fun FullScreenLogs(
    lines: List<String>,
    onCopy: (List<String>) -> Unit,
    onClear: () -> Unit,
    onClose: () -> Unit,
) {
    Dialog(
        onDismissRequest = onClose,
        properties = DialogProperties(usePlatformDefaultWidth = false)
    ) {
        var searching by rememberSaveable { mutableStateOf(false) }
        var query by rememberSaveable { mutableStateOf("") }
        val focus = remember { FocusRequester() }
        // Closing also clears, so no hidden search keeps filtering the logs.
        val closeSearch = {
            searching = false
            query = ""
        }
        BackHandler(enabled = searching, onBack = closeSearch)
        LaunchedEffect(searching) { if (searching) focus.requestFocus() }
        // Matches the line as it is copied, like the desktop search.
        val needle = query.trim()
        val shown = remember(lines, needle) {
            if (needle.isEmpty()) lines
            else lines.filter { copyLogLine(it).contains(needle, ignoreCase = true) }
        }
        val listState = rememberLazyListState(maxOf(lines.lastIndex, 0))
        // Follow new lines only while the reader is already at the bottom.
        LaunchedEffect(shown.lastOrNull()) {
            val last = listState.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0
            if (shown.isNotEmpty() && last >= shown.size - 4) listState.scrollToItem(shown.lastIndex)
        }
        Column(
            Modifier
                .fillMaxSize()
                .background(MaterialTheme.colorScheme.background)
                .systemBarsPadding()
        ) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                if (searching) {
                    // The box takes the whole bar; only its close button stays.
                    OutlinedTextField(
                        value = query,
                        onValueChange = { query = it },
                        placeholder = { Text("Search logs") },
                        singleLine = true,
                        modifier = Modifier
                            .weight(1f)
                            .padding(start = 12.dp, top = 4.dp, bottom = 4.dp)
                            .focusRequester(focus),
                    )
                    IconButton(onClick = closeSearch) {
                        Icon(
                            Icons.Filled.Close, contentDescription = "Close search",
                            tint = MaterialTheme.colorScheme.onSurface
                        )
                    }
                } else {
                    IconButton(onClick = onClose) {
                        Icon(
                            Icons.AutoMirrored.Filled.ArrowBack,
                            contentDescription = "Close full screen",
                            tint = MaterialTheme.colorScheme.onSurface
                        )
                    }
                    Spacer(Modifier.weight(1f))
                    IconButton(onClick = { searching = true }) {
                        Icon(
                            Icons.Filled.Search, contentDescription = "Search logs",
                            tint = MaterialTheme.colorScheme.onSurface
                        )
                    }
                    IconButton(onClick = { onCopy(shown) }) {
                        Icon(
                            Icons.Filled.ContentCopy, contentDescription = "Copy logs",
                            tint = MaterialTheme.colorScheme.onSurface
                        )
                    }
                    IconButton(onClick = onClear) {
                        Icon(
                            Icons.Filled.DeleteForever, contentDescription = "Clear logs",
                            tint = MaterialTheme.colorScheme.onSurface
                        )
                    }
                }
            }
            LazyColumn(state = listState, modifier = Modifier.padding(horizontal = 8.dp)) {
                items(shown) { LogRow(it) }
            }
        }
    }
}
