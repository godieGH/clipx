package com.godiegh.clipx.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Clear
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.lerp
import com.godiegh.clipx.ui.theme.LocalClipxPalette

/**
 * A title bar whose search pill grows leftwards out of the search icon.
 * Shared by clipboard history and the full screen logs, so both behave alike.
 * [leading] sits before the icon, [actions] after it; the pill covers both.
 */
@Composable
internal fun SearchTopBar(
    search: Boolean,
    query: String,
    onQueryChange: (String) -> Unit,
    onSearchChange: (Boolean) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
    leading: @Composable RowScope.() -> Unit,
    actions: @Composable RowScope.() -> Unit,
) {
    val palette = LocalClipxPalette.current
    val accent = MaterialTheme.colorScheme.primary
    val focus = remember { FocusRequester() }
    val focusManager = LocalFocusManager.current
    val density = LocalDensity.current
    var trailingWidth by remember { mutableIntStateOf(0) }
    val progress by animateFloatAsState(
        if (search) 1f else 0f,
        spring(dampingRatio = 0.85f, stiffness = Spring.StiffnessMediumLow),
        label = "topBarSearch",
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
            leading()
            IconButton(onClick = { onSearchChange(true) }, enabled = !search) {
                Icon(
                    Icons.Filled.Search,
                    contentDescription = placeholder,
                    tint = MaterialTheme.colorScheme.onSurface,
                )
            }
            Row(
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier.onSizeChanged { trailingWidth = it.width },
                content = actions,
            )
        }

        if (search || p > 0.01f) {
            val trailingDp = with(density) { trailingWidth.toDp() }
            LaunchedEffect(search) { if (search) focus.requestFocus() }
            Row(
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier
                    .padding(end = lerp(trailingDp, 0.dp, p))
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
                                    placeholder,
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
