// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.settings

import android.Manifest
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import app.nectarlink.android.ui.kit.Button
import androidx.compose.material3.MaterialTheme
import app.nectarlink.android.ui.kit.OutlinedButton
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import app.nectarlink.android.ui.kit.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.core.Device
import app.nectarlink.android.proximity.BluetoothBlock
import app.nectarlink.android.proximity.ProximityMonitor
import app.nectarlink.android.proximity.STATE_NEAR
import app.nectarlink.android.proximity.StatusArg
import app.nectarlink.android.proximity.anyOn
import app.nectarlink.android.proximity.blockText
import app.nectarlink.android.proximity.counting
import app.nectarlink.android.proximity.levelChoices
import app.nectarlink.android.proximity.levelTurningOn
import app.nectarlink.android.proximity.offersImAt
import app.nectarlink.android.proximity.proximityStatus
import app.nectarlink.android.proximity.shownLevel
import app.nectarlink.core.ProximityLevel
import app.nectarlink.core.ProximitySettings
import app.nectarlink.core.ProximityView
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Settings › <PC> › When you're away (#862). The phone judges nearness and
 * enforces these limits; the PC only shows them. Each row carries its key, so
 * search and a PC's "Ask on phone" land on it. [showTitle] repeats the PC's
 * name above them where the page's title doesn't. [focused] scrolls here.
 */
@Composable
internal fun ProximitySection(
    device: Device,
    settings: ProximitySettings,
    view: ProximityView?,
    focused: Boolean = false,
    onFocused: () -> Unit = {},
    showTitle: Boolean = true,
) {
    val context = LocalContext.current
    val core = remember(context) { (context.applicationContext as NectarlinkApplication).core }
    val scope = rememberCoroutineScope()
    val name = device.name
    var scanAllowed by remember { mutableStateOf(ProximityMonitor.hasScanPermission(context)) }
    // Nearby devices can change in Android's settings while NectarLink is in the background.
    LifecycleResumeEffect(Unit) {
        val now = ProximityMonitor.hasScanPermission(context)
        if (now != scanAllowed) {
            scanAllowed = now
            core.proximityAccessChanged()
        }
        onPauseOrDispose {}
    }
    val askScan = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        scanAllowed = granted
        core.proximityAccessChanged()
    }
    var supportsProximity by remember(device.id, device.online) { mutableStateOf<Boolean?>(null) }
    LaunchedEffect(device.id, device.online) { supportsProximity = core.pcSupportsProximity(device.id) }
    val choices = levelChoices(Build.VERSION.SDK_INT, scanAllowed, view?.pcBeacon, settings.deskEnter != null, supportsProximity ?: return)
    val needsChoice = choices.needsNetworkChoice(settings)
    fun askScanPermission() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) askScan.launch(Manifest.permission.BLUETOOTH_SCAN)
    }

    fun change(next: ProximitySettings) {
        val turningOn = next.anyOn && !settings.anyOn
        val stored = if (turningOn) next.copy(level = levelTurningOn(next.level, choices)) else next
        core.setProximitySettings(device.id, stored)
        if (turningOn && stored.level != ProximityLevel.NETWORK && choices.block == BluetoothBlock.NO_PERMISSION) {
            askScanPermission()
        }
    }

    val bringIntoView = remember { BringIntoViewRequester() }
    LaunchedEffect(focused) {
        if (focused) {
            // After Settings has scrolled to the PCs.
            delay(300)
            runCatching { bringIntoView.bringIntoView() }
            onFocused()
        }
    }

    Column(
        verticalArrangement = Arrangement.spacedBy(10.dp),
        modifier = Modifier.fillMaxWidth().bringIntoViewRequester(bringIntoView),
    ) {
        if (showTitle) {
            Text(
                stringResource(R.string.proximity_section_title, name),
                style = MaterialTheme.typography.labelLarge,
                color = MaterialTheme.colorScheme.primary,
                modifier = Modifier.padding(top = 6.dp),
            )
        }
        if (!settings.anyOn && choices.block == BluetoothBlock.UPDATE_PC) {
            Note(stringResource(R.string.proximity_level_update_pc))
            LevelRow(stringResource(R.string.proximity_level_network), !needsChoice, true) {
                change(settings.copy(level = ProximityLevel.NETWORK))
            }
        }
        LimitRow(
            key = SettingRow.AWAY_NOTIFY.key,
            title = stringResource(R.string.proximity_notify_title),
            hint = stringResource(R.string.proximity_notify_hint, name),
            enabled = !needsChoice,
            checked = settings.notify,
            onChange = { change(settings.copy(notify = it)) },
        )
        LimitRow(
            key = SettingRow.AWAY_CONTROL.key,
            title = stringResource(R.string.proximity_control_title),
            hint = stringResource(R.string.proximity_control_hint, name),
            enabled = !needsChoice,
            checked = settings.control,
            onChange = { change(settings.copy(control = it)) },
        )
        LimitRow(
            key = SettingRow.AWAY_CLIPBOARD.key,
            title = stringResource(R.string.proximity_clipboard_title),
            hint = stringResource(R.string.proximity_clipboard_hint, name),
            enabled = !needsChoice,
            checked = settings.clipboard,
            onChange = { change(settings.copy(clipboard = it)) },
        )
        if (settings.anyOn) {
            if (view != null) StatusLine(view, name)

            var justCounting by remember { mutableStateOf(false) }
            LaunchedEffect(justCounting) {
                if (justCounting) {
                    delay(5_000)
                    justCounting = false
                }
            }
            when {
                counting(view) -> Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                    Note(
                        if (justCounting) stringResource(R.string.proximity_override_set) else "",
                        Modifier.weight(1f).padding(end = 12.dp),
                    )
                    TextButton(onClick = {
                        justCounting = false
                        core.setProximityOverride(device.id, false)
                    }) { Text(stringResource(R.string.proximity_override_stop)) }
                }
                offersImAt(view) -> OutlinedButton(onClick = {
                    justCounting = true
                    core.setProximityOverride(device.id, true)
                }) { Text(stringResource(R.string.proximity_override_button, name)) }
            }

            Text(
                stringResource(R.string.proximity_level_title),
                style = MaterialTheme.typography.bodyMedium,
                modifier = Modifier.settingsRow(SettingRow.AWAY_LEVEL.key),
            )
            Column(Modifier.selectableGroup()) {
                LevelRow(stringResource(R.string.proximity_level_room), settings.shownLevel == ProximityLevel.ROOM, choices.room) {
                    change(settings.copy(level = ProximityLevel.ROOM))
                }
                LevelRow(stringResource(R.string.proximity_level_network), settings.shownLevel == ProximityLevel.NETWORK, choices.network) {
                    change(settings.copy(level = ProximityLevel.NETWORK))
                }
                LevelRow(stringResource(R.string.proximity_level_desk), settings.shownLevel == ProximityLevel.DESK, choices.desk) {
                    change(settings.copy(level = ProximityLevel.DESK))
                }
            }
            choices.block?.let { block ->
                if (block == BluetoothBlock.NO_PERMISSION) {
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                        Note(stringResource(blockText(block)), Modifier.weight(1f).padding(end = 12.dp))
                        Button(onClick = ::askScanPermission) { Text(stringResource(R.string.action_allow)) }
                    }
                } else if (block == BluetoothBlock.PC_NO_BLUETOOTH) {
                    Note(stringResource(blockText(block), name))
                } else {
                    Note(stringResource(blockText(block)))
                }
            }

            // "At the desk" needs one measurement where the user sits.
            if (choices.room) {
                var measuring by remember { mutableStateOf(false) }
                var missed by remember { mutableStateOf(false) }
                Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth().settingsRow(SettingRow.AWAY_MEASURE.key)) {
                    Note(
                        when {
                            measuring -> stringResource(R.string.proximity_measuring)
                            missed -> stringResource(R.string.proximity_measure_failed, name)
                            else -> stringResource(R.string.proximity_measure_hint)
                        },
                        Modifier.weight(1f).padding(end = 12.dp),
                    )
                    OutlinedButton(
                        enabled = device.online && !measuring,
                        onClick = {
                            measuring = true
                            missed = false
                            scope.launch {
                                missed = !core.measureProximity(device.id)
                                measuring = false
                            }
                        },
                    ) { Text(stringResource(R.string.proximity_measure)) }
                }
            }
        }
    }
}

/** One away limit: the whole row is its switch, for touch and for TalkBack. */
@Composable
private fun LimitRow(enabled: Boolean, key: String, title: String, hint: String, checked: Boolean, onChange: (Boolean) -> Unit) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier
            .fillMaxWidth()
            .settingsRow(key)
            .heightIn(min = ROW_MIN_HEIGHT)
            .toggleable(value = checked, enabled = enabled, role = Role.Switch, onValueChange = onChange),
    ) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(title, style = MaterialTheme.typography.bodyLarge)
            Text(
                hint,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Switch(
            enabled = enabled,
            checked = checked,
            onCheckedChange = null,
            colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
        )
    }
}

@Composable
private fun LevelRow(label: String, selected: Boolean, enabled: Boolean, onSelect: () -> Unit) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .selectable(selected = selected, enabled = enabled, role = Role.RadioButton, onClick = onSelect)
            .padding(vertical = 6.dp),
    ) {
        RadioButton(selected = selected, onClick = null, enabled = enabled)
        Spacer(Modifier.width(12.dp))
        Text(
            label,
            style = MaterialTheme.typography.bodyMedium,
            color = if (enabled) {
                MaterialTheme.colorScheme.onSurface
            } else {
                MaterialTheme.colorScheme.onSurface.copy(alpha = 0.62f)
            },
        )
    }
}

/** "Near <PC>", "Away from <PC>", why it can't tell, or until when "I'm at <PC>" counts. */
@Composable
private fun StatusLine(view: ProximityView, name: String) {
    val context = LocalContext.current
    val status = proximityStatus(view)
    val text = when (status.arg) {
        StatusArg.PC_NAME -> stringResource(status.text, name)
        StatusArg.UNTIL_TIME -> stringResource(
            status.text,
            android.text.format.DateFormat.getTimeFormat(context).format(java.util.Date(view.overrideUntilMs?.toLong() ?: 0L)),
        )
        StatusArg.NONE -> stringResource(status.text)
    }
    val dotColor = if (view.state == STATE_NEAR) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outline
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Spacer(Modifier.size(8.dp).drawBehind { drawCircle(dotColor) })
        Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
private fun Note(text: String, modifier: Modifier = Modifier) {
    Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = modifier)
}
