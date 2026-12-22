// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.ui.semantics.Role
import app.nectarlink.android.ui.kit.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.cardBorder
import app.nectarlink.android.ui.kit.tileRadius
import app.nectarlink.android.ui.theme.glassModalContainerColor
import app.nectarlink.android.ui.theme.glassModalScrimColor

/**
 * Sheet for "Choose what it shows": lets the user toggle and reorder the actions on the PC's
 * own card, Control, Send, System & power, or a phone or tablet's card. At least one item always stays on.
 * Items the device can't do ([blockOf]) are listed last, greyed out with the reason.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun HomeChooseSheet(
    cardId: String,
    spec: CardSpec,
    activeItems: List<String>,
    onUpdateItems: (List<String>) -> Unit,
    onDismiss: () -> Unit,
    blockOf: (String) -> ItemBlock? = { null },
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val order = tickedOrder(spec, activeItems)
    val rows = chooseRows(spec, activeItems, blockOf)
    val shown = rows.filter { it.checked }.map { it.itemId }.toSet()
    val cardTitle = stringResource(homeCardTitleRes(cardId))

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = glassModalContainerColor(),
        contentColor = MaterialTheme.colorScheme.onSurface,
        scrimColor = glassModalScrimColor(),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 18.dp)
                .padding(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = stringResource(R.string.home_choose_title, cardTitle),
                    style = MaterialTheme.typography.titleLarge,
                    modifier = Modifier.weight(1f),
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                TextButton(onClick = onDismiss) {
                    Text(stringResource(R.string.home_done))
                }
            }

            LazyColumn(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(max = 460.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                items(rows, key = { it.itemId }) { row ->
                    val itemId = row.itemId
                    val label = stringResource(homeCardItemLabelRes(cardId, itemId))
                    Surface(
                        shape = RoundedCornerShape(tileRadius()),
                        color = MaterialTheme.colorScheme.surfaceContainer,
                        border = cardBorder(),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Row(
                            // The whole row ticks it, so TalkBack reads what the box is for.
                            modifier = Modifier
                                .fillMaxWidth()
                                .toggleable(
                                    value = row.checked,
                                    enabled = row.block == null && !row.lastOne,
                                    role = Role.Checkbox,
                                ) { nowChecked ->
                                    val next = if (nowChecked) order + itemId else order.filter { it != itemId }
                                    if (next.isNotEmpty()) onUpdateItems(next)
                                }
                                .heightIn(min = 56.dp)
                                .padding(start = 14.dp, end = 8.dp, top = 4.dp, bottom = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Checkbox(
                                checked = row.checked,
                                enabled = row.block == null && !row.lastOne,
                                onCheckedChange = null,
                            )
                            Column(
                                modifier = Modifier
                                    .weight(1f)
                                    .padding(start = 14.dp, end = 4.dp),
                            ) {
                                Text(
                                    text = label,
                                    style = MaterialTheme.typography.bodyLarge,
                                    color = if (row.checked) {
                                        MaterialTheme.colorScheme.onSurface
                                    } else {
                                        MaterialTheme.colorScheme.onSurfaceVariant
                                    },
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                row.block?.let { block ->
                                    Text(
                                        text = stringResource(block.reason),
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        maxLines = 2,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                            }
                            if (row.checked) {
                                IconButton(
                                    onClick = { if (row.canUp) onUpdateItems(moveAmongShown(order, itemId, up = true, shown)) },
                                    enabled = row.canUp,
                                    modifier = Modifier.size(40.dp),
                                ) {
                                    Icon(
                                        painter = painterResource(NectarIcons.ArrowUp),
                                        contentDescription = stringResource(R.string.home_move_card_up, label),
                                        modifier = Modifier.size(NectarIconSize.Md),
                                    )
                                }
                                IconButton(
                                    onClick = { if (row.canDown) onUpdateItems(moveAmongShown(order, itemId, up = false, shown)) },
                                    enabled = row.canDown,
                                    modifier = Modifier.size(40.dp),
                                ) {
                                    Icon(
                                        painter = painterResource(NectarIcons.ArrowDown),
                                        contentDescription = stringResource(R.string.home_move_card_down, label),
                                        modifier = Modifier.size(NectarIconSize.Md),
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
