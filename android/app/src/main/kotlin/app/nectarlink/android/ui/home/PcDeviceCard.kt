// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.ButtonColors
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.Device
import app.nectarlink.android.core.WakeState
import app.nectarlink.android.ui.theme.LocalGlassTheme
import app.nectarlink.android.ui.theme.LocalHomeCardColors
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.bentoWell

/**
 * PC identity and connection card (cannot be hidden; holds Disconnect, Wake, Reconnect).
 * - S: compact one-row strip with status dot, name, link/battery summary and primary connection action.
 * - M: name, model, status line, battery badge and header actions.
 * - L: M plus a calm details strip (OS, connection, battery).
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun PcDeviceCardBody(
    device: Device,
    size: CardSize,
    onWake: (String) -> Unit,
    onSetReconnect: (String, Boolean) -> Unit,
) {
    val isGlass = LocalGlassTheme.current
    val cardColors = LocalHomeCardColors.current
    val ink = LocalContentColor.current
    val fillInk = cardColors?.fillInk ?: ink
    val statusDotColor = if (device.online) {
        cardColors?.active ?: MaterialTheme.colorScheme.primary
    } else {
        cardColors?.inactive ?: MaterialTheme.colorScheme.outline
    }
    val tonal = ButtonDefaults.filledTonalButtonColors(
        containerColor = fillInk.copy(alpha = if (isGlass) 0.14f else 0.10f),
        contentColor = ink,
        disabledContainerColor = ink.copy(alpha = 0.05f),
        disabledContentColor = ink.copy(alpha = 0.38f),
    )

    val statusText = when {
        !device.online && device.wakeState == WakeState.Waking -> stringResource(R.string.wake_waking, device.name)
        !device.online && !device.reconnect -> stringResource(R.string.link_not_reconnecting)
        !device.online && device.removedByPeer -> stringResource(R.string.link_removed_there, device.name)
        !device.online && (device.bluetoothOnly || device.bluetoothOnlyThere) -> stringResource(R.string.settings_bluetooth_only_title)
        else -> linkText(device.link)
    }

    if (size == CardSize.S) {
        Row(
            modifier = Modifier.fillMaxWidth().heightIn(min = 44.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Spacer(
                modifier = Modifier
                    .size(9.dp)
                    .drawBehind { drawCircle(statusDotColor) },
            )
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = device.name,
                    style = MaterialTheme.typography.titleLarge,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.semantics { heading() },
                )
                val batteryText = device.battery?.let { b ->
                    if (b.charging) stringResource(R.string.battery_charging, b.level.toInt())
                    else stringResource(R.string.battery_level, b.level.toInt())
                }
                val summary = listOfNotNull(statusText, batteryText).joinToString(" · ")
                Text(
                    text = summary,
                    style = MaterialTheme.typography.bodySmall,
                    color = ink.copy(alpha = 0.80f),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            PcConnectionActionButtons(
                device = device,
                ink = ink,
                tonal = tonal,
                onWake = onWake,
                onSetReconnect = onSetReconnect,
            )
        }
        return
    }

    // Two rows on one grid: name and battery, then the link and its button, both ending on
    // the card's right edge.
    Column(modifier = Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    device.name,
                    style = MaterialTheme.typography.headlineMedium,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.semantics { heading() },
                )
                device.model?.takeIf { it.isNotBlank() && it != device.name }?.let {
                    Text(
                        it,
                        style = MaterialTheme.typography.bodyMedium,
                        color = ink.copy(alpha = 0.80f),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            device.battery?.let { battery ->
                Text(
                    text = if (battery.charging) {
                        stringResource(R.string.battery_charging, battery.level.toInt())
                    } else {
                        stringResource(R.string.battery_level, battery.level.toInt())
                    },
                    style = MaterialTheme.typography.labelMedium,
                    color = ink,
                    modifier = Modifier
                        .bentoWell(
                            cornerRadius = 14.dp,
                            fillColor = fillInk.copy(alpha = 0.10f),
                        )
                        .padding(horizontal = 10.dp, vertical = 5.dp),
                )
            }
        }
        Spacer(Modifier.height(8.dp))
        FlowRow(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
            verticalArrangement = Arrangement.spacedBy(6.dp),
            itemVerticalAlignment = Alignment.CenterVertically,
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier
                    .weight(1f)
                    .widthIn(min = 128.dp),
            ) {
                Spacer(
                    modifier = Modifier
                        .size(10.dp)
                        .padding(1.dp)
                        .drawBehind { drawCircle(statusDotColor) },
                )
                Spacer(Modifier.width(8.dp))
                Text(
                    text = statusText,
                    style = MaterialTheme.typography.labelLarge,
                )
            }
            PcConnectionActionButtons(
                device = device,
                ink = ink,
                tonal = tonal,
                onWake = onWake,
                onSetReconnect = onSetReconnect,
            )
        }
        if (size == CardSize.L) {
            Spacer(Modifier.height(12.dp))
            val osLabel = when (device.os.lowercase()) {
                "windows" -> "Windows"
                "macos", "darwin" -> "macOS"
                "linux" -> "Linux"
                else -> device.os.ifBlank { stringResource(R.string.home_card_pc) }
            }
            val batteryDetail = device.battery?.let { b ->
                if (b.charging) stringResource(R.string.battery_charging, b.level.toInt())
                else stringResource(R.string.battery_level, b.level.toInt())
            }
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .bentoWell(cornerRadius = 16.dp, fillColor = fillInk.copy(alpha = 0.08f))
                    .padding(horizontal = 12.dp, vertical = 10.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                PcDetailStat(
                    label = stringResource(R.string.home_pc_detail_system),
                    value = osLabel,
                    ink = ink,
                    modifier = Modifier.weight(1f),
                )
                PcDetailStat(
                    label = stringResource(R.string.home_pc_detail_connection),
                    value = statusText,
                    ink = ink,
                    modifier = Modifier.weight(1f),
                )
                if (batteryDetail != null) {
                    PcDetailStat(
                        label = stringResource(R.string.home_pc_detail_battery),
                        value = batteryDetail,
                        ink = ink,
                        modifier = Modifier.weight(1f),
                    )
                }
            }
        }
        if (!device.online && device.wakeState == WakeState.Waking) {
            // With reduced motion the status says it, and nothing pretends to know how far it is.
            if (!LocalReducedMotion.current) {
                Spacer(Modifier.height(12.dp))
                LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
            }
        } else if (!device.online && device.wakeState == WakeState.TimedOut) {
            Spacer(Modifier.height(12.dp))
            Column(
                Modifier
                    .fillMaxWidth()
                    .bentoWell(cornerRadius = 18.dp, fillColor = fillInk.copy(alpha = 0.08f))
                    .padding(14.dp),
            ) {
                Text(
                    stringResource(R.string.wake_not_connected_title, device.name),
                    style = MaterialTheme.typography.titleSmall,
                    color = ink,
                )
                Spacer(Modifier.height(4.dp))
                // Nothing on the PC answers before the first sign-in, so this can only be a "may" (#1291).
                Text(
                    stringResource(R.string.wake_sign_in_text),
                    style = MaterialTheme.typography.bodySmall,
                    color = ink,
                )
                Spacer(Modifier.height(4.dp))
                Text(
                    stringResource(R.string.wake_timeout_text, device.name),
                    style = MaterialTheme.typography.bodySmall,
                    color = ink,
                )
            }
        }
    }
}

@Composable
private fun PcDetailStat(label: String, value: String, ink: Color, modifier: Modifier = Modifier) {
    Column(modifier.semantics(mergeDescendants = true) {}, verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Text(
            text = label,
            style = MaterialTheme.typography.labelSmall,
            color = ink.copy(alpha = 0.70f),
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            text = value,
            style = MaterialTheme.typography.labelLarge,
            color = ink,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun PcConnectionActionButtons(
    device: Device,
    ink: Color,
    tonal: ButtonColors,
    onWake: (String) -> Unit,
    onSetReconnect: (String, Boolean) -> Unit,
) {
    if (!device.online && !device.reconnect) {
        FilledTonalButton(
            colors = tonal,
            onClick = { onSetReconnect(device.id, true) },
            contentPadding = PaddingValues(horizontal = 14.dp, vertical = 4.dp),
            modifier = Modifier.heightIn(min = 32.dp),
        ) {
            Text(
                stringResource(R.string.action_reconnect),
                style = MaterialTheme.typography.labelMedium,
                maxLines = 1,
            )
        }
    } else if (!device.online && device.canWake && device.wakeState != WakeState.Waking) {
        FilledTonalButton(
            colors = tonal,
            onClick = { onWake(device.id) },
            contentPadding = PaddingValues(horizontal = 14.dp, vertical = 4.dp),
            modifier = Modifier.heightIn(min = 32.dp),
        ) {
            Text(
                stringResource(R.string.action_wake_pc),
                style = MaterialTheme.typography.labelMedium,
                maxLines = 1,
            )
        }
    }
    if (device.reconnect && device.wakeState != WakeState.Waking) {
        OutlinedButton(
            onClick = { onSetReconnect(device.id, false) },
            border = BorderStroke(1.dp, ink.copy(alpha = 0.35f)),
            colors = ButtonDefaults.outlinedButtonColors(contentColor = ink),
            contentPadding = PaddingValues(horizontal = 14.dp, vertical = 4.dp),
            modifier = Modifier.heightIn(min = 32.dp),
        ) {
            Text(
                stringResource(if (device.online) R.string.action_disconnect else R.string.action_stop_reconnecting),
                style = MaterialTheme.typography.labelMedium,
                maxLines = 1,
            )
        }
    }
}
