// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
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

/**
 * Top bar replacing the Home header while editing: Undo, Redo, title, Add cards (+),
 * overflow (Reset, and "Use for all" when 2+ devices of that kind exist), and Done.
 */
@Composable
internal fun HomeEditBar(
    deviceName: String,
    deviceKind: HomeDeviceKind,
    sameKindCount: Int,
    canUndo: Boolean,
    canRedo: Boolean,
    onUndo: () -> Unit,
    onRedo: () -> Unit,
    onAddCards: () -> Unit,
    onReset: () -> Unit,
    onUseForAll: () -> Unit,
    onDone: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var overflowOpen by remember { mutableStateOf(false) }

    Column(
        modifier = modifier
            .fillMaxWidth()
            .padding(top = 6.dp, bottom = 2.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            IconButton(
                onClick = onUndo,
                enabled = canUndo,
                modifier = Modifier.size(40.dp),
            ) {
                Icon(
                    painter = painterResource(NectarIcons.Undo),
                    contentDescription = stringResource(R.string.home_undo),
                    modifier = Modifier.size(NectarIconSize.Md),
                )
            }
            IconButton(
                onClick = onRedo,
                enabled = canRedo,
                modifier = Modifier.size(40.dp),
            ) {
                Icon(
                    painter = painterResource(NectarIcons.Redo),
                    contentDescription = stringResource(R.string.home_redo),
                    modifier = Modifier.size(NectarIconSize.Md),
                )
            }
            Text(
                text = stringResource(R.string.home_edit),
                style = MaterialTheme.typography.titleLarge,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier
                    .weight(1f)
                    .padding(horizontal = 4.dp),
            )
            FilledTonalIconButton(
                onClick = onAddCards,
                modifier = Modifier.size(40.dp),
            ) {
                Icon(
                    painter = painterResource(NectarIcons.Add),
                    contentDescription = stringResource(R.string.home_add_cards),
                    modifier = Modifier.size(NectarIconSize.Md),
                )
            }
            Box {
                IconButton(
                    onClick = { overflowOpen = true },
                    modifier = Modifier.size(40.dp),
                ) {
                    Icon(
                        painter = painterResource(NectarIcons.MoreVertical),
                        contentDescription = stringResource(R.string.home_more_options),
                        modifier = Modifier.size(NectarIconSize.Md),
                    )
                }
                DropdownMenu(
                    expanded = overflowOpen,
                    onDismissRequest = { overflowOpen = false },
                    border = cardBorder(),
                ) {
                    DropdownMenuItem(
                        text = { Text(stringResource(R.string.home_reset_layout)) },
                        onClick = {
                            overflowOpen = false
                            onReset()
                        },
                    )
                    if (sameKindCount >= 2) {
                        val useAllRes = if (deviceKind == HomeDeviceKind.PC) {
                            R.string.home_use_for_all_pcs
                        } else {
                            R.string.home_use_for_all_peers
                        }
                        DropdownMenuItem(
                            text = { Text(stringResource(useAllRes)) },
                            onClick = {
                                overflowOpen = false
                                onUseForAll()
                            },
                        )
                    }
                }
            }
            Spacer(Modifier.width(2.dp))
            Button(
                onClick = onDone,
                contentPadding = PaddingValues(horizontal = 14.dp, vertical = 8.dp),
                modifier = Modifier.heightIn(min = 40.dp),
            ) {
                Icon(
                    painter = painterResource(NectarIcons.Check),
                    contentDescription = null,
                    modifier = Modifier.size(NectarIconSize.Xs),
                )
                Spacer(Modifier.width(5.dp))
                Text(
                    text = stringResource(R.string.home_done),
                    style = MaterialTheme.typography.labelLarge,
                    maxLines = 1,
                )
            }
        }
        Text(
            text = stringResource(R.string.home_edit_note, deviceName),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(horizontal = 2.dp),
        )
    }
}
