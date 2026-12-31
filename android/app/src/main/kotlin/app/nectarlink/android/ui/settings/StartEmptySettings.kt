// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import android.content.Context
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.StartEmptyKind
import app.nectarlink.android.ui.Preferences
import app.nectarlink.android.ui.kit.ConfirmDialog

/**
 * Start empty (#1810): a switch and, while it's on, what goes at each start. Turning it on asks,
 * as it deletes from then on, and begins with every kind; with none left it's off again.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun SettingsCardScope.StartEmptyRows(context: Context) {
    var kinds by remember { mutableStateOf(Preferences.startEmpty(context)) }
    var asking by remember { mutableStateOf(false) }
    val choose = { chosen: Set<StartEmptyKind> ->
        kinds = chosen
        Preferences.setStartEmpty(context, chosen)
    }
    SwitchRow(
        key = SettingRow.START_EMPTY.key,
        title = stringResource(R.string.start_empty_title),
        hint = stringResource(R.string.start_empty_hint),
        checked = kinds.isNotEmpty(),
        onCheckedChange = { on -> if (on) asking = true else choose(emptySet()) },
    )
    if (kinds.isNotEmpty()) {
        Column(
            verticalArrangement = Arrangement.spacedBy(4.dp),
            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp),
        ) {
            Text(stringResource(R.string.start_empty_kinds), style = MaterialTheme.typography.bodyLarge)
            Text(
                stringResource(R.string.start_empty_kinds_hint),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for (kind in StartEmptyKind.entries) {
                    FilterChip(
                        selected = kind in kinds,
                        onClick = { choose(if (kind in kinds) kinds - kind else kinds + kind) },
                        label = { Text(stringResource(kind.label)) },
                        colors = FilterChipDefaults.filterChipColors(
                            selectedContainerColor = MaterialTheme.colorScheme.secondaryContainer,
                            selectedLabelColor = MaterialTheme.colorScheme.onSecondaryContainer,
                        ),
                        modifier = Modifier.heightIn(min = 48.dp),
                    )
                }
            }
        }
    }
    if (asking) {
        ConfirmDialog(
            title = stringResource(R.string.start_empty_ask_title),
            text = stringResource(R.string.start_empty_ask_text),
            confirm = stringResource(R.string.action_turn_on),
            onConfirm = {
                asking = false
                choose(StartEmptyKind.entries.toSet())
            },
            onDismiss = { asking = false },
        )
    }
}

private val StartEmptyKind.label: Int
    get() = when (this) {
        StartEmptyKind.CLIPBOARD -> R.string.data_clipboard_title
        StartEmptyKind.TRANSFERS -> R.string.start_empty_transfers
        StartEmptyKind.CHATS -> R.string.start_empty_chats
        StartEmptyKind.TIMELINE -> R.string.data_timeline_title
    }
