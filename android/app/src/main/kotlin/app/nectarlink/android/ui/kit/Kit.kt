// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.kit

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import app.nectarlink.android.ui.theme.LocalAppFonts
import app.nectarlink.android.ui.theme.LocalGlassTheme
import app.nectarlink.android.ui.theme.LocalGraphiteTheme
import app.nectarlink.android.ui.theme.LocalHiveTheme
import app.nectarlink.android.ui.theme.hiveAmoledEdge
import app.nectarlink.android.ui.theme.liquidGlassCard
import java.util.Locale

// The parts every screen is built from, so each look keeps its own rules everywhere: Bloom's
// soft filled cards and pills, Graphite's 1 px borders, square corners and mono labels.

/** The widest a page's content gets: on a tablet or an open foldable it stays in the middle. */
val PAGE_MAX_WIDTH: Dp = 720.dp

/** Corners of a list card (Settings). */
@Composable
fun cardRadius(): Dp = when {
    LocalGraphiteTheme.current -> 4.dp
    LocalGlassTheme.current -> 24.dp
    LocalHiveTheme.current -> 18.dp
    else -> 20.dp
}

/** Corners of a card that stands by itself (the guide, first run). */
@Composable
fun panelRadius(): Dp = when {
    LocalGraphiteTheme.current -> 4.dp
    LocalHiveTheme.current -> 24.dp
    else -> 28.dp
}

/** Corners of a tile or a block inside a card. */
@Composable
fun tileRadius(): Dp = when {
    LocalGraphiteTheme.current -> 4.dp
    LocalHiveTheme.current -> 14.dp
    else -> 16.dp
}

/** A button's shape: a pill, or Graphite's nearly square one. */
@Composable
fun buttonShape(): Shape = if (LocalGraphiteTheme.current) RoundedCornerShape(3.dp) else CircleShape

/** The shape of part [index] of [count] in a row of choices. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun segmentShape(index: Int, count: Int): Shape =
    if (LocalGraphiteTheme.current) {
        SegmentedButtonDefaults.itemShape(index, count, RoundedCornerShape(3.dp))
    } else {
        SegmentedButtonDefaults.itemShape(index, count)
    }

/** The line around a card: Graphite's cards share the page's colour and are seen by it. */
@Composable
fun cardLine(): Color =
    if (LocalGraphiteTheme.current || LocalGlassTheme.current) MaterialTheme.colorScheme.outlineVariant else hiveAmoledEdge()

/** [cardLine] as a border, or none where a card is seen by its fill. */
@Composable
fun cardBorder(): BorderStroke? = cardLine().takeIf { it.alpha > 0f }?.let { BorderStroke(1.dp, it) }

/** A card's background, with the corners and the line of the look in use. */
@Composable
fun Modifier.nectarCard(
    radius: Dp = panelRadius(),
    color: Color = MaterialTheme.colorScheme.surfaceContainer,
    line: Color = cardLine(),
): Modifier = liquidGlassCard(
    cornerRadius = radius,
    isGlass = LocalGlassTheme.current,
    baseColor = color,
    outlineColor = line,
)

/** What a tile or a quiet button on a card is filled with. */
@Composable
fun tileColor(): Color {
    val scheme = MaterialTheme.colorScheme
    val dark = scheme.surface.luminance() < 0.5f
    return when {
        LocalGraphiteTheme.current -> scheme.secondaryContainer
        LocalGlassTheme.current -> scheme.surfaceContainerHigh
        LocalHiveTheme.current -> scheme.surfaceContainerHighest
        dark -> scheme.surfaceContainerHighest
        else -> scheme.secondaryContainer
    }
}

@Composable
fun onTileColor(): Color = MaterialTheme.colorScheme.onSurface

/** How strong the words on something that can't be used now are. */
const val UNAVAILABLE_ALPHA = 0.45f

/** The longest label Graphite sets in capitals, in words: a longer one is a sentence, and hard to read so. */
private const val CAPITALS_WORDS = 3

/** Whether Graphite writes [text] in capitals: a label of up to three words, never a sentence or a name. */
fun inCapitals(text: String): Boolean = text.trim().split(Regex("\\s+")).size <= CAPITALS_WORDS

/** A section's label as the look writes it: Graphite in mono, a short one in capitals. */
@Composable
fun labelText(text: String): String {
    if (!LocalGraphiteTheme.current || !inCapitals(text)) return text
    return text.uppercase(LocalConfiguration.current.locales[0] ?: Locale.ROOT)
}

/** The style that goes with [labelText]; [other] is what the other looks use. */
@Composable
fun labelStyle(text: String, other: TextStyle): TextStyle {
    if (!LocalGraphiteTheme.current) return other
    val short = inCapitals(text)
    return MaterialTheme.typography.labelSmall.copy(
        fontFamily = LocalAppFonts.current.mono,
        fontWeight = FontWeight.Normal,
        fontSize = if (short) 10.5.sp else 12.sp,
        lineHeight = 16.sp,
        letterSpacing = if (short) 0.12.em else 0.em,
    )
}

/** A ring drawn just inside the edge, for what a guide or a tap points at. */
fun Modifier.ring(color: Color, radius: Dp, alpha: () -> Float): Modifier = drawBehind {
    val shown = alpha()
    if (shown <= 0.01f) return@drawBehind
    val stroke = 2.5.dp.toPx()
    drawRoundRect(
        color = color.copy(alpha = shown),
        topLeft = Offset(stroke / 2, stroke / 2),
        size = Size((size.width - stroke).coerceAtLeast(0f), (size.height - stroke).coerceAtLeast(0f)),
        cornerRadius = CornerRadius(radius.toPx()),
        style = Stroke(stroke),
    )
}

/**
 * The message bar, with the look's corners. [clearOfBars]: on a page that goes under the system's
 * bars, whose Scaffold leaves no room for them, it stays above the navigation buttons and the
 * keyboard by itself.
 */
@Composable
fun NectarSnackbarHost(state: SnackbarHostState, modifier: Modifier = Modifier, clearOfBars: Boolean = false) {
    SnackbarHost(state, modifier) { data ->
        val room = if (clearOfBars) {
            Modifier.windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Bottom))
        } else {
            Modifier
        }
        androidx.compose.material3.Snackbar(snackbarData = data, modifier = room, shape = MaterialTheme.shapes.medium)
    }
}
