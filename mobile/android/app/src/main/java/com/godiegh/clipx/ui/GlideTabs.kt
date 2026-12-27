package com.godiegh.clipx.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.core.updateTransition
import androidx.compose.foundation.background
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import com.godiegh.clipx.ui.theme.LocalClipxPalette

/**
 * Segmented tabs with a pill that glides to the selection. The edge facing the
 * destination moves on a stiffer spring than the other, so the pill stretches
 * on the way and settles with a small bounce.
 */
@Composable
fun GlideTabs(
    options: List<String>,
    selected: Int,
    onSelect: (Int) -> Unit,
    modifier: Modifier = Modifier,
    track: Boolean = true,
) {
    val palette = LocalClipxPalette.current
    val accent = MaterialTheme.colorScheme.primary
    val transition = updateTransition(selected, label = "glideTabs")
    val start = transition.animateFloat(
        transitionSpec = {
            spring(
                dampingRatio = 0.75f,
                stiffness = if (targetState > initialState) Spring.StiffnessLow else Spring.StiffnessMedium,
            )
        },
        label = "pillStart",
    ) { it.toFloat() }
    val end = transition.animateFloat(
        transitionSpec = {
            spring(
                dampingRatio = 0.75f,
                stiffness = if (targetState > initialState) Spring.StiffnessMedium else Spring.StiffnessLow,
            )
        },
        label = "pillEnd",
    ) { it + 1f }

    Box(
        modifier
            .fillMaxWidth()
            .background(
                if (track) palette.divider.copy(alpha = 0.35f) else Color.Transparent,
                CircleShape,
            )
            .padding(4.dp),
    ) {
        Row(
            Modifier
                .fillMaxWidth()
                .drawBehind {
                    val segment = size.width / options.size
                    val width = (end.value - start.value) * segment
                    val x = if (layoutDirection == LayoutDirection.Rtl) {
                        size.width - end.value * segment
                    } else {
                        start.value * segment
                    }
                    drawRoundRect(
                        color = accent.copy(alpha = 0.18f),
                        topLeft = Offset(x, 0f),
                        size = Size(width, size.height),
                        cornerRadius = CornerRadius(size.height / 2),
                    )
                },
        ) {
            options.forEachIndexed { index, name ->
                val interaction = remember { MutableInteractionSource() }
                val pressed by interaction.collectIsPressedAsState()
                val color by animateColorAsState(
                    if (index == selected) accent else palette.mutedText,
                    tween(220),
                    label = "tabColor",
                )
                val scale by animateFloatAsState(
                    when {
                        pressed -> 0.92f
                        index == selected -> 1.05f
                        else -> 1f
                    },
                    spring(dampingRatio = 0.5f, stiffness = Spring.StiffnessMediumLow),
                    label = "tabScale",
                )
                Box(
                    Modifier
                        .weight(1f)
                        .selectable(
                            selected = index == selected,
                            interactionSource = interaction,
                            indication = null,
                            role = Role.Tab,
                            onClick = { onSelect(index) },
                        )
                        .padding(vertical = 10.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        name,
                        color = color,
                        maxLines = 1,
                        style = MaterialTheme.typography.labelLarge,
                        fontWeight = FontWeight.SemiBold,
                        modifier = Modifier.graphicsLayer {
                            scaleX = scale
                            scaleY = scale
                        },
                    )
                }
            }
        }
    }
}
