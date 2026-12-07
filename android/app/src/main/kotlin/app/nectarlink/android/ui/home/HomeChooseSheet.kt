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
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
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
import app.nectarlink.android.ui.theme.glassModalContainerColor
import app.nectarlink.android.ui.theme.glassModalScrimColor

/**
 * Sheet for "Choose what it shows": lets the user toggle and reorder items inside
 * Control, Send, System & power, or Peer cards. At least one item always stays on.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun HomeChooseSheet(
    cardId: String,
    spec: CardSpec,
    activeItems: List<String>,
    onUpdateItems: (List<String>) -> Unit,
    onDismiss: () -> Unit,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val enabledOrder = activeItems.filter { it in spec.defaultItems }.ifEmpty { spec.defaultItems }
    val enabledSet = enabledOrder.toSet()
    val disabledItems = spec.defaultItems.filter { it !in enabledSet }
    val allOrdered = enabledOrder + disabledItems
    val cardTitle = stringResource(homeCardTitleRes(cardId))

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = glassModalContainerColor(),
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
                itemsIndexed(allOrdered, key = { _, itemId -> itemId }) { _, itemId ->
                    val checked = itemId in enabledSet
                    val enabledIdx = enabledOrder.indexOf(itemId)
                    val isLastEnabled = checked && enabledOrder.size <= 1
                    val canUp = checked && enabledIdx > 0
                    val canDown = checked && enabledIdx >= 0 && enabledIdx < enabledOrder.lastIndex

                    Surface(
                        shape = RoundedCornerShape(16.dp),
                        color = MaterialTheme.colorScheme.surfaceContainer,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(start = 6.dp, end = 8.dp, top = 4.dp, bottom = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Checkbox(
                                checked = checked,
                                enabled = !isLastEnabled,
                                onCheckedChange = { nowChecked ->
                                    val next = if (nowChecked) {
                                        enabledOrder + itemId
                                    } else {
                                        enabledOrder.filter { it != itemId }
                                    }
                                    if (next.isNotEmpty()) onUpdateItems(next)
                                },
                            )
                            Text(
                                text = stringResource(homeCardItemLabelRes(cardId, itemId)),
                                style = MaterialTheme.typography.bodyLarge,
                                color = if (checked) {
                                    MaterialTheme.colorScheme.onSurface
                                } else {
                                    MaterialTheme.colorScheme.onSurfaceVariant
                                },
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier
                                    .weight(1f)
                                    .padding(horizontal = 4.dp),
                            )
                            if (checked) {
                                IconButton(
                                    onClick = {
                                        if (canUp) {
                                            val mutable = enabledOrder.toMutableList()
                                            mutable.removeAt(enabledIdx)
                                            mutable.add(enabledIdx - 1, itemId)
                                            onUpdateItems(mutable)
                                        }
                                    },
                                    enabled = canUp,
                                    modifier = Modifier.size(34.dp),
                                ) {
                                    Icon(
                                        painter = painterResource(NectarIcons.ArrowUp),
                                        contentDescription = stringResource(R.string.home_move_up),
                                        modifier = Modifier.size(NectarIconSize.Sm),
                                    )
                                }
                                IconButton(
                                    onClick = {
                                        if (canDown) {
                                            val mutable = enabledOrder.toMutableList()
                                            mutable.removeAt(enabledIdx)
                                            mutable.add(enabledIdx + 1, itemId)
                                            onUpdateItems(mutable)
                                        }
                                    },
                                    enabled = canDown,
                                    modifier = Modifier.size(34.dp),
                                ) {
                                    Icon(
                                        painter = painterResource(NectarIcons.ArrowDown),
                                        contentDescription = stringResource(R.string.home_move_down),
                                        modifier = Modifier.size(NectarIconSize.Sm),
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
