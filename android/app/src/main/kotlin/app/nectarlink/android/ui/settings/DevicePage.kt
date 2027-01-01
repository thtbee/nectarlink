// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import app.nectarlink.android.ui.kit.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.bluetooth.BluetoothLinkStatus
import app.nectarlink.android.bluetooth.BluetoothLinkStatusLogic
import app.nectarlink.android.bluetooth.BluetoothOnlyHold
import app.nectarlink.android.bluetooth.BluetoothOnlyLogic
import app.nectarlink.android.clipboard.ClipboardPeers
import app.nectarlink.android.core.Device
import app.nectarlink.android.mirror.AppManage
import app.nectarlink.android.mirror.MirrorAsk
import app.nectarlink.android.proximity.PROXIMITY_OFF
import app.nectarlink.android.proximity.anyOn
import app.nectarlink.android.service.PcAutoStart
import app.nectarlink.android.storage.PhoneStorage
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.wifi.WIFI_SHARE_TOGGLE

/**
 * A paired device's own page, titled with its name the whole way down: only what the
 * phone lets this device do, grouped (files; screen and control; microphone and camera;
 * clipboard and links; unlock; when you're away), and Unpair last.
 */
@Composable
internal fun DevicePage(
    page: SettingsPage.Device,
    device: Device,
    env: SettingsEnv,
    onBack: (() -> Unit)?,
    highlight: SettingsHighlight?,
    onHighlightShown: (SettingsHighlight) -> Unit,
) {
    val context = LocalContext.current
    val core = remember(context) { (context.applicationContext as NectarlinkApplication).core }
    val pc = !device.isAndroid
    val state = env.state
    SettingsPageFrame(
        page = page,
        title = device.name,
        onBack = onBack,
        highlight = highlight,
        onHighlightShown = onHighlightShown,
        bottomPadding = env.bottomPadding,
        header = { DeviceHeader(device) },
    ) {
        DeviceAccessGroup(device) { toggle, allowed -> core.setDeviceAccess(device.id, toggle, allowed) }

        SettingsGroup(stringResource(R.string.settings_device_files)) {
            SwitchRow(
                key = SettingRow.DEV_STORAGE.key,
                title = stringResource(R.string.storage_pc_toggle),
                hint = stringResource(R.string.storage_pc_toggle_hint),
                checked = device.storageEnabled,
                icon = NectarIcons.Pref.Files,
                onCheckedChange = { enabled ->
                    env.onSetStorageEnabled(device.id, enabled)
                    // Nothing shared yet: Android's All files screen, so there's something to browse.
                    if (enabled && !state.storageAllFilesAccess && state.storageSafFolders.isEmpty()) {
                        runCatching { context.startActivity(PhoneStorage.allFilesAccessIntent(context)) }
                    }
                },
            )
        }

        SettingsGroup(stringResource(R.string.settings_section_screen)) {
            if (pc) {
                val mirrorAsk by MirrorAsk.pcs(context).collectAsStateWithLifecycle()
                SwitchRow(
                    key = SettingRow.DEV_MIRROR_ASK.key,
                    title = stringResource(R.string.mirror_ask_toggle),
                    hint = stringResource(R.string.mirror_ask_hint),
                    checked = device.id in mirrorAsk,
                    icon = NectarIcons.Pref.Screen,
                    onCheckedChange = { on -> MirrorAsk.set(context, device.id, on) },
                )
                // Clearing and turning apps off from this PC (#762). Not in the Play build.
                if (!BuildConfig.PLAY) {
                    val manageApps by AppManage.pcs(context).collectAsStateWithLifecycle()
                    SwitchRow(
                        key = SettingRow.DEV_MANAGE_APPS.key,
                        title = stringResource(R.string.manage_apps_toggle),
                        hint = stringResource(R.string.manage_apps_hint),
                        checked = device.id in manageApps,
                        icon = NectarIcons.Pref.Apps,
                        needs = Needs.ELEVATED,
                        needsMet = env.elevatedRunning,
                        onSetUp = env::setUpPower,
                        onCheckedChange = { on -> AppManage.set(context, device.id, on) },
                    )
                }
            } else {
                // Another phone using this one as its touchpad target (#651): off until allowed.
                SwitchRow(
                    key = SettingRow.DEV_CONTROL.key,
                    title = stringResource(R.string.device_control_toggle),
                    hint = stringResource(R.string.device_control_toggle_hint, device.name),
                    checked = device.controlAllowed,
                    icon = NectarIcons.Pref.Screen,
                    needs = Needs.ELEVATED,
                    needsMet = env.elevatedRunning,
                    onSetUp = env::setUpPower,
                    onCheckedChange = { core.setControlAllowed(device.id, it) },
                )
                SwitchRow(
                    key = SettingRow.DEV_SCREEN_ASKS.key,
                    title = stringResource(R.string.phone_screen_toggle),
                    hint = stringResource(R.string.phone_screen_toggle_hint),
                    checked = PHONE_SCREEN_TOGGLE !in device.accessOff,
                    icon = NectarIcons.Pref.Screen,
                    onCheckedChange = { core.setScreenAsksAllowed(device.id, it) },
                )
            }
        }
        if (pc) PageNote(stringResource(R.string.pc_own_screens_note))

        if (pc) {
            SettingsGroup(stringResource(R.string.settings_device_mic_camera)) {
                val auto = device.id in env.startWithoutAsking
                SwitchRow(
                    key = SettingRow.DEV_MIC.key,
                    title = stringResource(R.string.mic_pc_toggle),
                    hint = stringResource(if (auto) R.string.mic_pc_toggle_hint_auto else R.string.mic_pc_toggle_hint),
                    checked = device.micEnabled,
                    icon = NectarIcons.Pref.Mic,
                    onCheckedChange = { enabled -> env.onSetMicEnabled(device.id, enabled) },
                )
                // Not in the Play build: the camera and microphone wait for a tap on the phone there.
                if (PcAutoStart.available) {
                    SwitchRow(
                        key = SettingRow.DEV_AUTO_START.key,
                        title = stringResource(R.string.start_without_asking_toggle),
                        hint = null,
                        checked = auto,
                        icon = NectarIcons.Pref.Camera,
                        needs = Needs.ELEVATED,
                        needsMet = env.elevatedRunning,
                        onSetUp = env::setUpPower,
                        onCheckedChange = { on -> env.onSetStartWithoutAsking(device.id, on) },
                    )
                }
            }
        }

        // One Wi-Fi network at a time, either way, with a tap on both devices (#1781).
        if (pc) {
            SettingsGroup(stringResource(R.string.wifi_group)) {
                SwitchRow(
                    key = SettingRow.DEV_WIFI.key,
                    title = stringResource(R.string.wifi_toggle),
                    hint = stringResource(R.string.wifi_toggle_hint),
                    checked = WIFI_SHARE_TOGGLE !in device.accessOff,
                    icon = NectarIcons.Wifi,
                    onCheckedChange = { on -> core.setDeviceAccess(device.id, WIFI_SHARE_TOGGLE, on) },
                )
                // Also while that's off, and says so: search leads here.
                NavRow(
                    key = SettingRow.DEV_WIFI_SHARE.key,
                    title = stringResource(R.string.wifi_share_row),
                    hint = wifiShareBlocked(device) ?: stringResource(R.string.wifi_share_row_hint),
                    icon = NectarIcons.Wifi,
                    onClick = { env.go(SettingsPage.Sub(SettingsSub.WIFI, device.id)) },
                )
            }
        }

        // The PC reached over nothing but Bluetooth (#1905).
        if (pc) {
            SettingsGroup(stringResource(R.string.settings_section_connection)) {
                BluetoothOnlyRow(
                    device = device,
                    usbOnly = state.usbOnly,
                    link = state.bluetoothLinkStatus,
                    onChange = { on -> core.setBluetoothOnly(device.id, on) },
                    onConnection = { env.go(SettingsPage.Section(SettingsSection.CONNECTION)) },
                )
            }
        }

        SettingsGroup(stringResource(R.string.settings_device_clipboard_links)) {
            val notShared by ClipboardPeers.notShared(context).collectAsStateWithLifecycle()
            SwitchRow(
                key = SettingRow.DEV_CLIP_SHARE.key,
                title = stringResource(R.string.clip_share_toggle),
                hint = stringResource(R.string.clip_share_hint),
                checked = device.id !in notShared,
                icon = NectarIcons.Pref.Clipboard,
                onCheckedChange = { on -> ClipboardPeers.setShared(context, device.id, on) },
            )
            SwitchRow(
                key = SettingRow.DEV_CLIP_ACCEPT.key,
                title = stringResource(R.string.clip_accept_toggle),
                hint = stringResource(R.string.clip_accept_hint),
                checked = CLIPBOARD_RECEIVE_TOGGLE !in device.accessOff,
                icon = NectarIcons.Pref.Clipboard,
                onCheckedChange = { on -> env.onSetClipboardAccepted(device.id, on) },
            )
            SwitchRow(
                key = SettingRow.DEV_LINKS.key,
                title = stringResource(R.string.links_device_toggle),
                hint = stringResource(R.string.links_device_toggle_hint, device.name),
                checked = device.linksAllowed,
                icon = NectarIcons.Pref.Link,
                onCheckedChange = { core.setLinksAllowed(device.id, it) },
            )
        }

        // A copy of this phone's texts, picture messages and call history (#755), and of its contacts (#1591), on the PC. Only reads.
        if (pc && env.rowContext.backup) {
            SettingsGroup(stringResource(R.string.settings_device_backup)) {
                SwitchRow(
                    key = SettingRow.DEV_BACKUP.key,
                    title = stringResource(R.string.backup_pc_toggle),
                    hint = stringResource(R.string.backup_pc_toggle_hint),
                    checked = device.backupAllowed,
                    icon = NectarIcons.Pref.Calls,
                    onCheckedChange = { core.setBackupAllowed(device.id, it) },
                )
                SwitchRow(
                    key = SettingRow.DEV_BACKUP_CONTACTS.key,
                    title = stringResource(R.string.backup_contacts_pc_toggle),
                    hint = stringResource(R.string.backup_contacts_pc_toggle_hint),
                    checked = device.contactsBackupAllowed,
                    icon = NectarIcons.Pref.Name,
                    onCheckedChange = { core.setContactsBackupAllowed(device.id, it) },
                )
            }
        }

        if (pc && env.rowContext.unlockSupported) {
            SettingsGroup(stringResource(R.string.settings_device_unlock)) {
                // Android opens the fingerprint prompt from the background only for apps that
                // may show over other apps; without it, a notification to tap. Not on Play.
                val promptsDirectly = env.state.overlayAccess
                SwitchRow(
                    key = SettingRow.DEV_UNLOCK.key,
                    title = stringResource(R.string.unlock_pc_toggle),
                    hint = stringResource(unlockHint(device.os)),
                    checked = device.unlockEnabled,
                    icon = NectarIcons.Pref.Fingerprint,
                    onCheckedChange = { enabled -> env.onSetUnlockEnabled(device.id, enabled) },
                    note = if (device.unlockEnabled && !promptsDirectly && !BuildConfig.PLAY) {
                        {
                            Text(
                                stringResource(R.string.unlock_prompt_directly_hint),
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.padding(top = 4.dp),
                            )
                            TextButton(onClick = { openOverlaySettings(context) }) {
                                Text(stringResource(R.string.unlock_prompt_directly_action))
                            }
                        }
                    } else {
                        null
                    },
                )
            }
        }

        if (pc) {
            SettingsGroup(stringResource(R.string.settings_away_page_title)) {
                val limits = state.proximitySettings[device.id] ?: PROXIMITY_OFF
                val on = listOf(limits.notify, limits.control, limits.clipboard).count { it }
                NavRow(
                    key = SettingRow.DEV_AWAY.key,
                    title = stringResource(R.string.proximity_section_title, device.name),
                    value = if (limits.anyOn) pluralStringResource(R.plurals.settings_limits_on, on, on) else stringResource(R.string.settings_state_off),
                    icon = NectarIcons.Pref.Away,
                    onClick = { env.go(SettingsPage.Sub(SettingsSub.AWAY, device.id)) },
                )
            }
        }

        SettingsGroup(null) {
            ActionRow(
                key = SettingRow.DEV_UNPAIR.key,
                title = stringResource(R.string.action_unpair),
                button = stringResource(R.string.action_unpair),
                danger = true,
                onClick = { env.askUnpair(device) },
            )
        }
    }
}

/**
 * "Bluetooth only" for one PC: what it needs when it can't be turned on, with the way to
 * Connection where the phone's own side is what's missing. It can always be turned off.
 */
@Composable
internal fun SettingsCardScope.BluetoothOnlyRow(
    device: Device,
    usbOnly: Boolean,
    link: BluetoothLinkStatus,
    onChange: (Boolean) -> Unit,
    onConnection: () -> Unit,
) {
    val hold = BluetoothOnlyLogic.hold(device, usbOnly, link)
    val why: String? = when (hold) {
        BluetoothOnlyHold.NONE -> null
        BluetoothOnlyHold.MAC -> stringResource(R.string.pages_lack_not_on_mac)
        BluetoothOnlyHold.USB_ONLY -> stringResource(R.string.bt_only_usb_only)
        BluetoothOnlyHold.LINK_OFF -> stringResource(R.string.bt_only_link_off)
        BluetoothOnlyHold.LINK -> BluetoothLinkStatusLogic.text(link)?.let { stringResource(it) }
        BluetoothOnlyHold.ON_THERE -> stringResource(R.string.bt_only_on_there, device.name)
        BluetoothOnlyHold.PC -> stringResource(R.string.bt_only_pc_needs, device.name)
    }
    val here = hold == BluetoothOnlyHold.USB_ONLY || hold == BluetoothOnlyHold.LINK_OFF || hold == BluetoothOnlyHold.LINK
    SwitchRow(
        key = SettingRow.DEV_BLUETOOTH_ONLY.key,
        title = stringResource(R.string.settings_bluetooth_only_title),
        hint = stringResource(R.string.settings_bluetooth_only_body),
        checked = device.bluetoothOnly,
        // From the PC it can be taken over as well, where the phone's own link works.
        enabled = device.bluetoothOnly || (device.bluetoothOnlyPossible && (hold == BluetoothOnlyHold.NONE || hold == BluetoothOnlyHold.ON_THERE)),
        icon = NectarIcons.Pref.Connection,
        onCheckedChange = onChange,
        note = if (why != null) {
            { NeedsPermissionLine(why) }
        } else {
            null
        },
        action = if (here) RowAction(stringResource(R.string.settings_section_connection), onConnection) else null,
    )
}

/** The device's badge, its name large, and whether it's connected. */
@Composable
private fun DeviceHeader(device: Device) {
    Column(Modifier.fillMaxWidth()) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(14.dp),
            modifier = Modifier.padding(start = 4.dp, top = 6.dp, bottom = 4.dp),
        ) {
            DeviceBadge(if (device.isAndroid) NectarIcons.Pref.Phone else NectarIcons.Pref.Pc, device.online, size = 56.dp)
            Column {
                Text(device.name, style = barTitleStyle(), modifier = Modifier.semantics { heading() })
                ConnectionLine(device.online)
            }
        }
        Spacer(Modifier.height(2.dp))
    }
}
