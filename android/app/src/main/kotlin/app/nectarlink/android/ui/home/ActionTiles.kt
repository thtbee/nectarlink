// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import androidx.annotation.DrawableRes
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.Hyphens
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.kit.UNAVAILABLE_ALPHA
import app.nectarlink.android.ui.kit.cardBorder
import app.nectarlink.android.ui.kit.onTileColor
import app.nectarlink.android.ui.kit.pressScale
import app.nectarlink.android.ui.kit.tileColor
import app.nectarlink.android.ui.kit.tileRadius
import app.nectarlink.android.ui.kit.unavailableBorder
import app.nectarlink.android.ui.kit.unavailableOutline
import kotlin.math.ceil

/** Something a card on Home does. */
@Immutable
internal data class HomeTile(
    val id: String,
    val label: String,
    @DrawableRes val icon: Int,
    val enabled: Boolean,
    val onClick: () -> Unit,
)

private const val TILE_GAP_DP = 8f

/** The narrowest a tile gets at normal text size: four fit in a card on a 360 dp phone. */
private const val TILE_MIN_DP = 68f

/** From this width a card has room for more than four tiles in a row. */
private const val WIDE_CARD_DP = 520f

/**
 * How many tiles go in a row for [count] tiles in [widthDp]: up to four (six on a wide
 * card), fewer with large text, and evened out so a last row is never one lonely tile
 * (five are three and two).
 */
internal fun tileColumns(count: Int, widthDp: Float, fontScale: Float): Int {
    if (count <= 0) return 1
    val min = TILE_MIN_DP * fontScale.coerceAtLeast(1f)
    val fit = ((widthDp + TILE_GAP_DP) / (min + TILE_GAP_DP)).toInt()
        .coerceIn(2, if (widthDp >= WIDE_CARD_DP) 6 else 4)
    val rows = ceil(count / fit.toFloat()).toInt()
    return ceil(count / rows.toFloat()).toInt().coerceIn(2, fit)
}

/** A card's actions: tiles with the icon over the label, or at Small a row of icons. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun ActionTiles(tiles: List<HomeTile>, size: CardSize, modifier: Modifier = Modifier) {
    if (tiles.isEmpty()) return
    if (size == CardSize.S) {
        FlowRow(
            modifier = modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(TILE_GAP_DP.dp),
            verticalArrangement = Arrangement.spacedBy(TILE_GAP_DP.dp),
        ) {
            tiles.forEach { TileIcon(it) }
        }
        return
    }
    val fontScale = LocalDensity.current.fontScale
    BoxWithConstraints(modifier.fillMaxWidth()) {
        val columns = tileColumns(tiles.size, maxWidth.value, fontScale)
        Column(verticalArrangement = Arrangement.spacedBy(TILE_GAP_DP.dp)) {
            tiles.chunked(columns).forEach { row ->
                // Every tile in a row is as high as the one whose label needs the most lines.
                Row(
                    modifier = Modifier.fillMaxWidth().height(IntrinsicSize.Min),
                    horizontalArrangement = Arrangement.spacedBy(TILE_GAP_DP.dp),
                ) {
                    row.forEach { Tile(it, Modifier.weight(1f).fillMaxHeight()) }
                    repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
                }
            }
        }
    }
}

@Composable
private fun Tile(tile: HomeTile, modifier: Modifier) {
    val ink = onTileColor()
    val source = remember { MutableInteractionSource() }
    Surface(
        onClick = tile.onClick,
        enabled = tile.enabled,
        shape = RoundedCornerShape(tileRadius()),
        color = if (tile.enabled) tileColor() else Color.Transparent,
        contentColor = if (tile.enabled) ink else ink.copy(alpha = UNAVAILABLE_ALPHA),
        border = if (tile.enabled) cardBorder() else unavailableBorder(),
        interactionSource = source,
        modifier = modifier.pressScale(source).semantics { role = Role.Button },
    ) {
        Column(
            modifier = Modifier.heightIn(min = 76.dp).padding(horizontal = 4.dp, vertical = 10.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterVertically),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Icon(painterResource(tile.icon), contentDescription = null, modifier = Modifier.size(NectarIconSize.Md))
            Text(
                tile.label,
                style = MaterialTheme.typography.labelMedium.copy(hyphens = Hyphens.Auto),
                textAlign = TextAlign.Center,
                maxLines = 3,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun TileIcon(tile: HomeTile) {
    val ink = onTileColor()
    FilledTonalIconButton(
        onClick = tile.onClick,
        enabled = tile.enabled,
        shape = RoundedCornerShape(tileRadius()),
        colors = IconButtonDefaults.filledTonalIconButtonColors(
            containerColor = tileColor(),
            contentColor = ink,
            disabledContainerColor = Color.Transparent,
            disabledContentColor = ink.copy(alpha = UNAVAILABLE_ALPHA),
        ),
        modifier = Modifier.size(48.dp).then(if (tile.enabled) Modifier else Modifier.unavailableOutline()),
    ) {
        Icon(painterResource(tile.icon), contentDescription = tile.label, modifier = Modifier.size(NectarIconSize.Md))
    }
}
