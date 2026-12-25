// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.provider.Settings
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
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.MaterialTheme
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
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.core.app.NotificationManagerCompat
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.notifications.BatteryLimits
import app.nectarlink.android.notifications.PcBatteryAlerts
import app.nectarlink.android.ui.rememberPermissionRequest
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.nectarSwitchColors

/** Settings › Battery and background › Battery limit alerts (#1219), a page of its own. */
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
            key = "lim.on",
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
                    key = SettingRow.LIMIT_UPPER.key,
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
                    key = SettingRow.LIMIT_LOWER.key,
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
                    key = SettingRow.LIMIT_SILENT.key,
                    title = stringResource(R.string.battery_limits_silent),
                    hint = stringResource(R.string.battery_limits_silent_hint),
                    checked = limits.silentAtNight,
                    onChecked = { onChange(limits.copy(silentAtNight = it)) },
                )
                LimitSwitchRow(
                    key = SettingRow.LIMIT_PC.key,
                    title = stringResource(R.string.battery_limits_pc),
                    hint = stringResource(R.string.battery_limits_pc_hint),
                    checked = limits.alertPc,
                    onChecked = { onChange(limits.copy(alertPc = it)) },
                )
            }
        }
    }
}

/**
 * Settings › Battery and background › Other devices' battery alerts (#1693): whether this phone
 * says when a paired PC, phone or tablet is low or fully charged. Turning it on asks to post
 * notifications when Android needs that asked; while Android keeps them off, the row says so,
 * with a button to allow them.
 */
@Composable
internal fun SettingsCardScope.DeviceBatteryAlertsRow() {
    val context = LocalContext.current
    val on by PcBatteryAlerts.enabled(context).collectAsStateWithLifecycle()
    // Looked at again on the way back from Android's prompt and pages.
    var looks by remember { mutableIntStateOf(0) }
    LifecycleResumeEffect(Unit) {
        looks++
        onPauseOrDispose { }
    }
    val allowed = remember(looks) { PcBatteryAlerts.allowedByAndroid(context) }
    val request = rememberPermissionRequest { looks++ }
    val allow = {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            request.ask(Manifest.permission.POST_NOTIFICATIONS)
        } else {
            openNotificationSettings(context)
        }
    }
    SwitchRow(
        key = SettingRow.DEVICE_BATTERY.key,
        title = stringResource(R.string.device_battery_alerts_title),
        hint = stringResource(R.string.device_battery_alerts_hint),
        checked = on,
        onCheckedChange = { checked ->
            PcBatteryAlerts.setEnabled(context, checked)
            if (checked && !allowed) allow()
        },
        action = if (on && !allowed) RowAction(stringResource(R.string.action_allow), allow) else null,
        note = if (on && !allowed) {
            {
                Text(
                    stringResource(R.string.device_battery_alerts_blocked),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.error,
                    modifier = Modifier.padding(vertical = 4.dp),
                )
            }
        } else {
            null
        },
    )
}

/** Android's page for these alerts: their channel's when that is what's off, else NectarLink's notifications. */
private fun openNotificationSettings(context: Context) {
    val channelOff = NotificationManagerCompat.from(context).areNotificationsEnabled()
    val intent = Intent(if (channelOff) Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS else Settings.ACTION_APP_NOTIFICATION_SETTINGS)
        .putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    if (channelOff) intent.putExtra(Settings.EXTRA_CHANNEL_ID, PcBatteryAlerts.CHANNEL)
    runCatching { context.startActivity(intent) }.onFailure { openAppInfoSettings(context) }
}

/** One alert's switch: the whole row toggles it, for touch and for TalkBack. */
@Composable
private fun LimitSwitchRow(key: String, title: String, checked: Boolean, onChecked: (Boolean) -> Unit, hint: String? = null) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier
            .fillMaxWidth()
            .settingsRow(key)
            .heightIn(min = 56.dp)
            .toggleable(value = checked, role = Role.Switch, onValueChange = onChecked),
    ) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(title, style = MaterialTheme.typography.bodyLarge)
            if (hint != null) {
                Text(
                    hint,
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        Switch(checked = checked, onCheckedChange = null, colors = nectarSwitchColors())
    }
}

/** The levels ("80%") as chips that wrap rather than squeeze, each a full 48 dp target. */
@Composable
private fun LevelChoice(levels: List<Int>, selected: Int, enabled: Boolean, onSelect: (Int) -> Unit) {
    ChoiceChips(
        options = levels.map { it.toString() to stringResource(R.string.battery_limits_level, it) },
        selected = selected.toString(),
        enabled = enabled,
        contentLabel = stringResource(R.string.battery_limits_title),
        onSelect = { value -> value.toIntOrNull()?.let(onSelect) },
    )
}
