// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.remote

import android.view.Surface
import android.view.TextureView
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.isSpecified
import androidx.annotation.DrawableRes
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.isSpecified
import androidx.compose.ui.unit.sp
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons

/**
 * Live PC-to-Phone Reverse Mirroring viewer ("View Your PC").
 * Decodes the PC's low-latency H.264/H.265/AV1 stream onto a single persistent [TextureView]
 * across portrait and immersive landscape full-screen modes, mapping touch, Mouse pointer,
 * drag, two-finger scroll, pinch zoom, right-click, and keyboard input back to the PC.
 *
 * With [watch] (Play on phone), it shows what that PC player plays instead, full screen,
 * and sends the PC nothing: a tap calls [onTap].
 *
 * [touchpadSensitivity] sets the pointer speed in full-screen Mouse mode (defaults to `1f`).
 */
internal val COMPACT_APP_RAIL_WIDTH = PcMirrorMath.MIN_RAIL_WIDTH_DP.dp

/** The tallest and shortest a full-screen control gets. */
private val RAIL_TILE_MAX = 56.dp

private val RAIL_TILE_MIN = 40.dp

internal val RAIL_TILE_MAX_WIDTH = 132.dp

private val RAIL_GAP = 6.dp

private val RAIL_SHAPE = RoundedCornerShape(12.dp)

internal data class ViewerButton(
    val label: String,
    val description: String = label,
    @DrawableRes val icon: Int? = null,
    val selected: Boolean? = null,
    val enabled: Boolean = true,
    val onClick: () -> Unit,
)

/**
 * A column of full-screen controls in the space beside the picture. Both
 * columns share one tile size ([tiles] is the longer one's count), so the two
 * sides line up and every control has the same shape.
 */
@Composable
internal fun FullScreenRail(
    width: Dp,
    tiles: Int,
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.(tileHeight: Dp) -> Unit,
) {
    BoxWithConstraints(
        modifier = modifier
            .fillMaxHeight()
            .width(width)
            // Taps between the buttons stay here instead of reaching the picture.
            .pointerInput(Unit) { detectTapGestures { } },
    ) {
        val vertical = 12.dp
        val horizontal = if (width < PcMirrorMath.ICON_RAIL_WIDTH_DP.dp) 4.dp else 6.dp
        val fits = (maxHeight - vertical * 2 - RAIL_GAP * (tiles - 1)) / tiles.coerceAtLeast(1)
        val tileHeight = fits.coerceIn(RAIL_TILE_MIN, RAIL_TILE_MAX)
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = horizontal, vertical = vertical),
            verticalArrangement = Arrangement.spacedBy(RAIL_GAP, Alignment.CenterVertically),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            content(tileHeight)
        }
    }
}

@Composable
internal fun RailButton(
    button: ViewerButton,
    height: Dp,
    iconOnly: Boolean = false,
    floating: Boolean = false,
    onClick: () -> Unit = button.onClick,
) {
    RailTile(
        height = height,
        selected = button.selected == true,
        description = button.description,
        onClick = onClick,
        floating = floating,
        enabled = button.enabled,
    ) {
        if (iconOnly && button.icon != null) {
            Icon(
                painter = painterResource(button.icon),
                contentDescription = null,
                modifier = Modifier.size(NectarIconSize.Md),
            )
        } else {
            // One word stays whole on one line and shrinks to fit; two words may
            // take two lines, broken between them.
            val words = button.label.trim().split(' ').count { it.isNotEmpty() }
            Text(
                button.label,
                style = MaterialTheme.typography.labelLarge,
                textAlign = TextAlign.Center,
                maxLines = if (words > 1) 2 else 1,
                softWrap = words > 1,
                autoSize = TextAutoSize.StepBased(
                    minFontSize = 9.sp,
                    maxFontSize = MaterialTheme.typography.labelLarge.fontSize,
                    stepSize = 0.5.sp,
                ),
            )
        }
    }
}

/**
 * Small top-edge handle that reveals the full-screen overlay controls without covering the taskbar.
 * It keeps inside [insets] at the top and sides, so a camera cutout never covers it, upright or sideways.
 */
@Composable
internal fun OverlayHandle(
    description: String,
    onClick: () -> Unit,
    insets: WindowInsets,
    modifier: Modifier = Modifier,
) {
    Box(
        contentAlignment = Alignment.TopCenter,
        modifier = modifier
            .windowInsetsPadding(insets.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
            .size(width = 64.dp, height = 48.dp)
            .clip(RoundedCornerShape(bottomStart = 12.dp, bottomEnd = 12.dp))
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { contentDescription = description }
            .padding(top = 6.dp),
    ) {
        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier
                .background(Color.Black.copy(alpha = 0.40f), RoundedCornerShape(percent = 50))
                .padding(horizontal = 6.dp, vertical = 4.dp),
        ) {
            Box(
                modifier = Modifier
                    .size(width = 36.dp, height = 5.dp)
                    .background(Color.White.copy(alpha = 0.50f), RoundedCornerShape(percent = 50)),
            )
        }
    }
}

@Composable
internal fun OverlayKey(button: ViewerButton, showIcon: Boolean, onClick: () -> Unit) {
    TextButton(
        onClick = onClick,
        enabled = button.enabled,
        colors = ButtonDefaults.textButtonColors(
            contentColor = if (button.selected == true) MaterialTheme.colorScheme.primary else Color.White,
        ),
        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
        modifier = Modifier
            .height(36.dp)
            .then(if (showIcon) Modifier.widthIn(max = 220.dp) else Modifier)
            .semantics {
                contentDescription = button.description
                button.selected?.let { selected = it }
            },
    ) {
        if (showIcon) ViewerButtonIcon(button)
        Text(button.label, style = MaterialTheme.typography.labelLarge, maxLines = 1)
    }
}

@Composable
private fun ViewerButtonIcon(button: ViewerButton) {
    if (button.icon != null) {
        Icon(painterResource(button.icon), contentDescription = null, modifier = Modifier.size(NectarIconSize.Sm))
        Spacer(Modifier.width(6.dp))
    }
}

/**
 * The ⋮ button and its menu of [buttons]. Over the picture it's a dark circle; [inCard], in the
 * light bar under the picture in the card, it's shaped and coloured like the bar's other buttons.
 */
@Composable
internal fun HiddenScreenControls(buttons: List<ViewerButton>, size: Dp = 38.dp, inCard: Boolean = false) {
    var expanded by remember { mutableStateOf(false) }
    val label = stringResource(R.string.remote_more_controls)
    val colors = moreButtonColors(MaterialTheme.colorScheme, inCard)
    Box {
        if (inCard) {
            Surface(
                onClick = { expanded = true },
                shape = ICON_BAR_SHAPE,
                color = colors.container,
                contentColor = colors.content,
                modifier = Modifier.size(size).semantics { contentDescription = label },
            ) {
                Box(contentAlignment = Alignment.Center) {
                    Icon(painterResource(NectarIcons.MoreVertical), contentDescription = null, modifier = Modifier.size(NectarIconSize.Md))
                }
            }
        } else {
            IconButton(
                onClick = { expanded = true },
                colors = IconButtonDefaults.iconButtonColors(containerColor = colors.container, contentColor = colors.content),
                modifier = Modifier.size(size),
            ) {
                Icon(painterResource(NectarIcons.MoreVertical), label)
            }
        }
        DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
            for (button in buttons) {
                DropdownMenuItem(
                    text = { Text(button.label) },
                    enabled = button.enabled,
                    modifier = Modifier.semantics {
                        contentDescription = button.description
                        button.selected?.let { selected = it }
                    },
                    trailingIcon = {
                        if (button.selected == true) Icon(painterResource(NectarIcons.Check), contentDescription = null)
                    },
                    onClick = {
                        expanded = false
                        button.onClick()
                    },
                )
            }
        }
    }
}

/**
 * A bar of icon buttons that wraps onto more rows as needed, with the ⋮ menu for [menu]
 * last. A button without an icon shows its short label (Esc, the stream quality).
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun IconBar(
    buttons: List<ViewerButton>,
    menu: List<ViewerButton>,
    dark: Boolean,
    modifier: Modifier = Modifier,
) {
    FlowRow(
        // In a very short window the rows that don't fit scroll rather than hide under the touchpad.
        modifier = modifier.verticalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(ICON_BAR_GAP, Alignment.CenterHorizontally),
        verticalArrangement = Arrangement.spacedBy(ICON_BAR_GAP),
    ) {
        for (button in buttons) IconBarButton(button, dark)
        if (menu.isNotEmpty()) HiddenScreenControls(menu, size = ICON_BAR_BUTTON, inCard = !dark)
    }
}

internal val ICON_BAR_BUTTON = 44.dp
private val ICON_BAR_GAP = 4.dp
private val ICON_BAR_SHAPE = RoundedCornerShape(12.dp)

internal data class IconBarColors(val container: Color, val content: Color)

/** A button's colours in the bar of icons: light in the card, faint white in the dark full-screen bar. */
internal fun iconBarColors(scheme: ColorScheme, selected: Boolean, dark: Boolean): IconBarColors = when {
    selected -> IconBarColors(scheme.secondaryContainer, scheme.onSecondaryContainer)
    dark -> IconBarColors(Color.White.copy(alpha = 0.10f), Color.White)
    else -> IconBarColors(scheme.surfaceContainerHigh, scheme.onSurface)
}

/** The ⋮ button's colours: the card's own button colours [inCard], the dark overlay's otherwise. */
internal fun moreButtonColors(scheme: ColorScheme, inCard: Boolean): IconBarColors =
    if (inCard) iconBarColors(scheme, selected = false, dark = false) else IconBarColors(Color.Black.copy(alpha = 0.58f), Color.White)

@Composable
private fun IconBarButton(button: ViewerButton, dark: Boolean) {
    val colors = iconBarColors(MaterialTheme.colorScheme, button.selected == true, dark)
    Surface(
        onClick = button.onClick,
        enabled = button.enabled,
        shape = ICON_BAR_SHAPE,
        color = colors.container,
        contentColor = colors.content.copy(alpha = if (button.enabled) 1f else 0.38f),
        modifier = Modifier.size(ICON_BAR_BUTTON).semantics {
            contentDescription = button.description
            button.selected?.let { this.selected = it }
        },
    ) {
        Box(contentAlignment = Alignment.Center, modifier = Modifier.padding(horizontal = 4.dp)) {
            if (button.icon != null) {
                Icon(painterResource(button.icon), contentDescription = null, modifier = Modifier.size(NectarIconSize.Md))
            } else {
                ProvideTextStyle(MaterialTheme.typography.labelMedium) { FitLabel(button.label) }
            }
        }
    }
}

/** A button label on one line that shrinks to fit, rather than cut a word off, on narrow phones or with large fonts. */
@Composable
internal fun FitLabel(text: String, overflow: TextOverflow = TextOverflow.Clip) {
    val size = LocalTextStyle.current.fontSize.takeIf { it.isSpecified } ?: 14.sp
    Text(
        text,
        maxLines = 1,
        softWrap = false,
        overflow = overflow,
        autoSize = TextAutoSize.StepBased(minFontSize = 9.sp, maxFontSize = size, stepSize = 0.5.sp),
    )
}

/** The one shape and size every full-screen control has. */
@Composable
internal fun RailTile(
    height: Dp,
    selected: Boolean,
    description: String,
    onClick: () -> Unit,
    emphasizeSelection: Boolean = false,
    floating: Boolean = false,
    enabled: Boolean = true,
    content: @Composable () -> Unit,
) {
    Surface(
        onClick = onClick,
        enabled = enabled,
        shape = RAIL_SHAPE,
        color = when {
            !selected && floating -> Color(0xCC14161B)
            !selected -> Color.White.copy(alpha = 0.08f)
            emphasizeSelection -> Color.White
            else -> MaterialTheme.colorScheme.secondaryContainer
        },
        contentColor = when {
            !enabled -> Color.White.copy(alpha = 0.5f)
            !selected -> Color.White
            emphasizeSelection -> Color.Black
            else -> MaterialTheme.colorScheme.onSecondaryContainer
        },
        modifier = Modifier
            // A wide black margin (a tablet, a narrow PC screen) doesn't stretch them into slabs.
            .widthIn(max = RAIL_TILE_MAX_WIDTH)
            .fillMaxWidth()
            .height(height)
            .semantics {
                contentDescription = description
                this.selected = selected
            },
    ) {
        Box(contentAlignment = Alignment.Center, modifier = Modifier.padding(horizontal = 4.dp)) {
            content()
        }
    }
}

internal fun screenControlRowSizes(count: Int, capacity: Int): List<Int> {
    if (count == 0) return emptyList()
    val rows = (count - 1) / capacity + 1
    val base = count / rows
    val remainder = count % rows
    return List(rows) { if (it < remainder) base + 1 else base }
}

@Composable
internal fun ZoomInIcon() {
    val color = LocalContentColor.current
    Canvas(Modifier.size(28.dp).padding(3.dp)) {
        val center = Offset(size.width * 0.42f, size.height * 0.42f)
        val radius = size.minDimension * 0.28f
        val strokeWidth = 1.8.dp.toPx()
        drawCircle(color, radius, center, style = Stroke(strokeWidth))
        val handleStart = center + Offset(radius * 0.71f, radius * 0.71f)
        drawLine(color, handleStart, Offset(size.width * 0.87f, size.height * 0.87f), strokeWidth, StrokeCap.Round)
        val half = radius * 0.48f
        drawLine(color, center - Offset(half, 0f), center + Offset(half, 0f), strokeWidth, StrokeCap.Round)
        drawLine(color, center - Offset(0f, half), center + Offset(0f, half), strokeWidth, StrokeCap.Round)
    }
}

@Composable
internal fun ExpandCollapseIcon(
    isFullScreen: Boolean,
    modifier: Modifier = Modifier,
) {
    Icon(
        painter = painterResource(NectarIcons.forFullScreen(isFullScreen)),
        contentDescription = null,
        tint = Color.White,
        modifier = modifier.size(NectarIconSize.Md),
    )
}
