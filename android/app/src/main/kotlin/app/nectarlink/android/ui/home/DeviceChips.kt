// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.minimumInteractiveComponentSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.shownNames

/**
 * Horizontal chip selector for paired devices when 2 or more are paired (#913),
 * replacing the swipe pager so each device keeps its own Home layout below.
 */
@Composable
internal fun DeviceChips(
    devices: List<Device>,
    selectedId: String?,
    onSelect: (String) -> Unit,
    onPairNew: () -> Unit,
    modifier: Modifier = Modifier,
) {
    if (devices.size <= 1) return
    val onlineLabel = stringResource(R.string.home_device_status_online)
    val offlineLabel = stringResource(R.string.home_device_status_offline)
    val scheme = MaterialTheme.colorScheme
    val names = shownNames(devices)
    Row(
        modifier = modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        devices.forEach { device ->
            val selected = device.id == selectedId
            val dotColor = if (device.online) scheme.primary else scheme.outline.copy(alpha = 0.5f)
            val statusWord = if (device.online) onlineLabel else offlineLabel
            Surface(
                shape = MaterialTheme.shapes.small,
                color = if (selected) scheme.secondaryContainer else Color.Transparent,
                contentColor = if (selected) scheme.onSecondaryContainer else scheme.onSurface,
                border = if (selected) null else BorderStroke(1.dp, scheme.outlineVariant),
                modifier = Modifier
                    .minimumInteractiveComponentSize()
                    .heightIn(min = 40.dp)
                    .selectable(
                        selected = selected,
                        role = Role.Tab,
                        onClick = { onSelect(device.id) },
                    )
                    .semantics {
                        contentDescription = "${names[device.id] ?: device.name}, $statusWord"
                    },
            ) {
                Row(
                    modifier = Modifier.padding(start = 10.dp, end = 14.dp, top = 8.dp, bottom = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(7.dp),
                ) {
                    Spacer(
                        modifier = Modifier
                            .size(8.dp)
                            .drawBehind { drawCircle(dotColor) },
                    )
                    Text(
                        text = names[device.id] ?: device.name,
                        style = MaterialTheme.typography.labelLarge,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
        // Another one: last, where the row is going to grow.
        IconButton(onClick = onPairNew, modifier = Modifier.size(48.dp)) {
            Icon(
                painterResource(NectarIcons.Add),
                contentDescription = stringResource(R.string.home_pair_device),
                tint = scheme.onSurfaceVariant,
                modifier = Modifier.size(NectarIconSize.Md),
            )
        }
    }
}
