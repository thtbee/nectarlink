// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import androidx.annotation.DrawableRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import app.nectarlink.android.ui.icons.NectarIconSize

/** How much a button on a card stands out. */
internal enum class TileLook { PRIMARY, TONAL, OUTLINED }

/** Something a card on Home does. */
@Immutable
internal data class HomeTile(
    val id: String,
    val label: String,
    @DrawableRes val icon: Int,
    val enabled: Boolean,
    val look: TileLook = TileLook.TONAL,
    val onClick: () -> Unit,
)

/** From this text size on, two buttons side by side leave no room for their words. */
private const val ONE_COLUMN_FONT_SCALE = 1.5f

/** How many buttons go in a row at [fontScale]. */
internal fun tileColumns(fontScale: Float): Int = if (fontScale >= ONE_COLUMN_FONT_SCALE) 1 else 2

/** A card's actions: buttons in two columns, or at Small a row of icons. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun ActionTiles(tiles: List<HomeTile>, size: CardSize) {
    if (tiles.isEmpty()) return
    if (size == CardSize.S) {
        FlowRow(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            tiles.forEach { TileIcon(it) }
        }
        return
    }
    val columns = tileColumns(LocalDensity.current.fontScale)
    Column(modifier = Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        tiles.chunked(columns).forEach { row ->
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                row.forEach { TileButton(it, Modifier.weight(1f).heightIn(min = 46.dp)) }
            }
        }
    }
}

@Composable
private fun TileButton(tile: HomeTile, modifier: Modifier) {
    val label: @Composable () -> Unit = {
        Icon(painterResource(tile.icon), contentDescription = null, modifier = Modifier.size(NectarIconSize.Md))
        Spacer(Modifier.width(6.dp))
        ButtonLabel(tile.label)
    }
    when (tile.look) {
        TileLook.PRIMARY -> Button(
            onClick = tile.onClick,
            enabled = tile.enabled,
            contentPadding = CardButtonPadding,
            modifier = modifier,
        ) { label() }
        TileLook.OUTLINED -> OutlinedButton(
            onClick = tile.onClick,
            enabled = tile.enabled,
            contentPadding = CardButtonPadding,
            modifier = modifier,
        ) { label() }
        TileLook.TONAL -> FilledTonalButton(
            onClick = tile.onClick,
            enabled = tile.enabled,
            colors = ButtonDefaults.filledTonalButtonColors(
                containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                contentColor = MaterialTheme.colorScheme.onSurface,
            ),
            contentPadding = CardButtonPadding,
            modifier = modifier,
        ) { label() }
    }
}

@Composable
private fun TileIcon(tile: HomeTile) {
    FilledTonalIconButton(
        onClick = tile.onClick,
        enabled = tile.enabled,
        colors = if (tile.look == TileLook.PRIMARY) {
            IconButtonDefaults.filledIconButtonColors(
                containerColor = MaterialTheme.colorScheme.primary,
                contentColor = MaterialTheme.colorScheme.onPrimary,
            )
        } else {
            IconButtonDefaults.filledTonalIconButtonColors(
                containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                contentColor = MaterialTheme.colorScheme.onSurface,
            )
        },
        modifier = Modifier.size(44.dp),
    ) {
        Icon(painterResource(tile.icon), contentDescription = tile.label, modifier = Modifier.size(NectarIconSize.Md))
    }
}
