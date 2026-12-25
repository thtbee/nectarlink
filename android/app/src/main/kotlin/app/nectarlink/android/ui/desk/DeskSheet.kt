// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.desk

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import androidx.compose.ui.unit.sp
import app.nectarlink.android.ui.theme.LocalReducedMotion

/**
 * A sheet over the dimmed clock (Customize, Tasks): from the bottom in portrait; from the
 * end in landscape, so the clock stays in sight beside it. A tap outside closes it
 * ([closeLabel] says so to TalkBack), and it stays clear of the keyboard.
 */
@Composable
internal fun DeskSheet(
    visible: Boolean,
    landscape: Boolean,
    closeLabel: String,
    onDismiss: () -> Unit,
    content: @Composable ColumnScope.() -> Unit,
) {
    val reduced = LocalReducedMotion.current
    AnimatedVisibility(visible = visible, enter = fadeIn(tween(250)), exit = fadeOut(tween(200))) {
        Box(
            Modifier
                .fillMaxSize()
                .background(Color.Black.copy(alpha = 0.55f))
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClickLabel = closeLabel,
                    onClick = onDismiss,
                ),
        )
    }
    BoxWithConstraints(Modifier.fillMaxSize().imePadding()) {
        val look = LocalDeskLook.current
        val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
        val panelWidth = min(360.dp, maxWidth * 0.56f)
        AnimatedVisibility(
            visible = visible,
            enter = when {
                reduced -> fadeIn(tween(120))
                landscape -> slideInHorizontally(GENTLE) { DeskDirection.customizeSlideOffset(it, rtl) }
                else -> slideInVertically(GENTLE) { it }
            },
            exit = when {
                reduced -> fadeOut(tween(120))
                landscape -> slideOutHorizontally(tween(300)) { DeskDirection.customizeSlideOffset(it, rtl) }
                else -> slideOutVertically(tween(300)) { it }
            },
            modifier = Modifier.align(if (landscape) Alignment.CenterEnd else Alignment.BottomCenter),
        ) {
            val shape = when {
                look.graphite -> RoundedCornerShape(0.dp)
                landscape -> RoundedCornerShape(topStart = 28.dp, bottomStart = 28.dp)
                else -> RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp)
            }
            Column(
                modifier = Modifier
                    .then(
                        if (landscape) {
                            Modifier.width(panelWidth).fillMaxHeight()
                        } else {
                            Modifier.fillMaxWidth().heightIn(max = maxHeight * 0.88f)
                        },
                    )
                    .clip(shape)
                    .background(if (look.graphite) MaterialTheme.colorScheme.surface else MaterialTheme.colorScheme.surfaceContainer)
                    .then(if (look.graphite) Modifier.border(1.dp, MaterialTheme.colorScheme.outlineVariant, shape) else Modifier)
                    // Taps on the sheet stay on the sheet.
                    .pointerInput(Unit) { detectTapGestures { } }
                    .verticalScroll(rememberScrollState())
                    .padding(start = 22.dp, end = 22.dp, top = 24.dp, bottom = 24.dp),
                content = content,
            )
        }
    }
}

/** The gentle spring for panels (docs/design/tokens.json). */
private val GENTLE = spring<IntOffset>(dampingRatio = 0.88f, stiffness = 220f)

/** A sheet's title: Instrument Serif in Graphite. */
@Composable
internal fun DeskSheetTitle(text: String, modifier: Modifier = Modifier) {
    val look = LocalDeskLook.current
    Text(
        text,
        style = if (look.graphite) {
            look.words.copy(fontFamily = look.fonts.serif, fontSize = 28.sp)
        } else {
            look.words.copy(fontFamily = look.fonts.sans, fontSize = 22.sp, fontWeight = FontWeight.SemiBold)
        },
        color = MaterialTheme.colorScheme.onSurface,
        modifier = modifier.semantics { heading() },
    )
}
