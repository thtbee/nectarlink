// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.settings

import android.Manifest
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.core.app.NotificationManagerCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.notifications.BatteryLimits
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.nectarSwitchColors

/** Settings › Background & battery › Battery limit alerts (#1219). */
@Composable
internal fun BatteryLimitsSetting() {
    val context = LocalContext.current
    val limits by BatteryLimits.flow(context).collectAsStateWithLifecycle()
    BatteryLimitsControls(limits = limits, onChange = { BatteryLimits.save(context, it) })
}

/**
 * The charging limit alerts' switches and levels, here and in Desk clock's
 * Customize: off, only the main switch shows; on, each limit with its level,
 * then the night and PC switches. Turning them on asks to post notifications
 * when Android needs that asked.
 */
@Composable
internal fun BatteryLimitsControls(limits: BatteryLimits, onChange: (BatteryLimits) -> Unit) {
    val context = LocalContext.current
    // Bumped when the notification permission answer comes back, to look again.
    var asked by remember { mutableIntStateOf(0) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { asked++ }
    val notificationsOff = remember(asked, limits.enabled) {
        !NotificationManagerCompat.from(context).areNotificationsEnabled()
    }
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        LimitSwitchRow(
            title = stringResource(R.string.battery_limits_title),
            hint = stringResource(R.string.battery_limits_hint),
            checked = limits.enabled,
            onChecked = { on ->
                onChange(limits.copy(enabled = on))
                if (on && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    ask.launch(Manifest.permission.POST_NOTIFICATIONS)
                }
            },
        )
        val reduced = LocalReducedMotion.current
        AnimatedVisibility(
            visible = limits.enabled,
            enter = if (reduced) fadeIn() else fadeIn() + expandVertically(),
            exit = if (reduced) fadeOut() else fadeOut() + shrinkVertically(),
        ) {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                if (notificationsOff) {
                    Text(
                        stringResource(R.string.battery_limits_notifications_off),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.error,
                    )
                }
                LimitSwitchRow(
                    title = stringResource(R.string.battery_limits_upper),
                    checked = limits.upperOn,
                    onChecked = { onChange(limits.copy(upperOn = it)) },
                )
                LevelChoice(
                    levels = BatteryLimits.UPPER_CHOICES,
                    selected = limits.upper,
                    enabled = limits.upperOn,
                    onSelect = { onChange(limits.copy(upper = it)) },
                )
                LimitSwitchRow(
                    title = stringResource(R.string.battery_limits_lower),
                    checked = limits.lowerOn,
                    onChecked = { onChange(limits.copy(lowerOn = it)) },
                )
                LevelChoice(
                    levels = BatteryLimits.LOWER_CHOICES,
                    selected = limits.lower,
                    enabled = limits.lowerOn,
                    onSelect = { onChange(limits.copy(lower = it)) },
                )
                LimitSwitchRow(
                    title = stringResource(R.string.battery_limits_silent),
                    hint = stringResource(R.string.battery_limits_silent_hint),
                    checked = limits.silentAtNight,
                    onChecked = { onChange(limits.copy(silentAtNight = it)) },
                )
                LimitSwitchRow(
                    title = stringResource(R.string.battery_limits_pc),
                    hint = stringResource(R.string.battery_limits_pc_hint),
                    checked = limits.alertPc,
                    onChecked = { onChange(limits.copy(alertPc = it)) },
                )
            }
        }
    }
}

@Composable
private fun LimitSwitchRow(title: String, checked: Boolean, onChecked: (Boolean) -> Unit, hint: String? = null) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp),
    ) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(title, style = MaterialTheme.typography.titleSmall)
            if (hint != null) {
                Text(
                    hint,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        Switch(
            checked = checked,
            onCheckedChange = onChecked,
            colors = nectarSwitchColors(),
            modifier = Modifier.semantics { contentDescription = title },
        )
    }
}

/** A row of levels ("80%"), each a full 48 dp target. */
@Composable
private fun LevelChoice(levels: List<Int>, selected: Int, enabled: Boolean, onSelect: (Int) -> Unit) {
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
        levels.forEachIndexed { index, level ->
            SegmentedButton(
                selected = level == selected,
                onClick = { onSelect(level) },
                enabled = enabled,
                shape = SegmentedButtonDefaults.itemShape(index, levels.size),
                icon = {},
                modifier = Modifier.heightIn(min = 48.dp),
            ) {
                Text(stringResource(R.string.battery_limits_level, level), maxLines = 1, softWrap = false)
            }
        }
    }
}
