// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.clipboard

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.Button
import app.nectarlink.android.ui.kit.TextButton
import app.nectarlink.android.ui.kit.nectarCard
import app.nectarlink.android.ui.kit.tileRadius
import app.nectarlink.android.ui.shownNames
import app.nectarlink.android.ui.theme.glassModalContainerColor
import kotlinx.coroutines.launch

/** What the share screen asks: where something goes, or whether it goes at all. */
internal data class ShareAsk(
    val title: String,
    /** What's shared, for text and links: any app can open this screen with some. */
    val preview: String?,
    /** What the button says when there's one device to go to. */
    val action: String,
    /** One: it's a yes or no. Several: a tap on one sends it there. */
    val targets: List<Device>,
    /** Whether it may go to all of them at once. */
    val toAll: Boolean = false,
    /** Null: to all of them. */
    val onPick: (Device?) -> Unit,
)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun SendSheet(ask: ShareAsk, onDismiss: () -> Unit) {
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = rememberCoroutineScope()
    // The first tap decides: the rows still take taps while the sheet slides away.
    var answered by remember(ask) { mutableStateOf(false) }
    val answer: (() -> Unit) -> Unit = { then ->
        if (!answered) {
            answered = true
            scope.launch { sheet.hide() }.invokeOnCompletion { stopped ->
                // Held or dragged back up: nothing was sent, and another tap counts.
                if (stopped == null && !sheet.isVisible) {
                    then()
                } else {
                    answered = false
                }
            }
        }
    }
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheet,
        containerColor = glassModalContainerColor(),
        contentColor = MaterialTheme.colorScheme.onSurface,
    ) {
        SendSheetContent(
            ask = ask,
            onPick = { device -> answer { ask.onPick(device) } },
            onCancel = { answer(onDismiss) },
        )
    }
}

@Composable
internal fun SendSheetContent(ask: ShareAsk, onPick: (Device?) -> Unit, onCancel: () -> Unit) {
    val names = shownNames(ask.targets)
    Column(
        modifier = Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(start = 24.dp, end = 24.dp, bottom = 16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(ask.title, style = MaterialTheme.typography.titleLarge, modifier = Modifier.semantics { heading() })
        if (ask.preview != null) {
            // Long text scrolls in its card, so all that goes can be read first.
            Text(
                ask.preview,
                style = MaterialTheme.typography.bodyMedium,
                modifier = Modifier
                    .fillMaxWidth()
                    .nectarCard(radius = tileRadius(), color = MaterialTheme.colorScheme.surfaceContainerHigh)
                    .heightIn(max = 200.dp)
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 14.dp, vertical = 12.dp),
            )
        }
        val only = ask.targets.singleOrNull()
        if (only != null) {
            FlowRow(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
            ) {
                TextButton(onClick = onCancel) { Text(stringResource(R.string.action_cancel)) }
                Button(onClick = { onPick(only) }, modifier = Modifier.testTag("share-send")) { Text(ask.action) }
            }
        } else {
            Column {
                ask.targets.forEach { device ->
                    TargetRow(
                        icon = if (device.isAndroid) NectarIcons.Pref.Phone else NectarIcons.Desktop,
                        name = names[device.id] ?: device.name,
                        state = if (device.online) null else stringResource(R.string.widget_pc_offline),
                        onClick = { onPick(device) },
                    )
                }
                if (ask.toAll) {
                    TargetRow(NectarIcons.Send, stringResource(R.string.share_to_all), null) { onPick(null) }
                }
            }
        }
    }
}

@Composable
private fun TargetRow(icon: Int, name: String, state: String?, onClick: () -> Unit) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
        modifier = Modifier
            .fillMaxWidth()
            .clip(MaterialTheme.shapes.medium)
            .clickable(role = Role.Button, onClick = onClick)
            .heightIn(min = 56.dp)
            .padding(horizontal = 8.dp, vertical = 8.dp),
    ) {
        Icon(painterResource(icon), contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(NectarIconSize.Md))
        Column(Modifier.weight(1f)) {
            Text(name, style = MaterialTheme.typography.bodyLarge)
            if (state != null) Text(state, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}
