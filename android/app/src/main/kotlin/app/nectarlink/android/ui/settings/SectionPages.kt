// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import android.app.Activity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.IntentSenderRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import app.nectarlink.android.files.pick
import app.nectarlink.android.ui.kit.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.R
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.elevated.WheelAsFinger
import app.nectarlink.android.bluetooth.BluetoothLink
import app.nectarlink.android.bluetooth.BluetoothLinkFix
import app.nectarlink.android.bluetooth.BluetoothLinkStatus
import app.nectarlink.android.bluetooth.BluetoothLinkStatusLogic
import app.nectarlink.android.bluetooth.onlyOverBluetooth
import app.nectarlink.android.clipboard.ClipboardSaver
import app.nectarlink.android.clipboard.PhoneClipboard
import app.nectarlink.android.companion.PcCompanion
import app.nectarlink.android.core.ReconnectPolicy
import app.nectarlink.android.files.TransferNotifications
import app.nectarlink.android.mirror.SoftKeyboardHider
import app.nectarlink.android.notifications.BatteryLimits
import app.nectarlink.android.photos.RecentPhotos
import app.nectarlink.android.ui.SCREEN_RESOLUTIONS
import app.nectarlink.android.ui.rememberScreenFrameRates
import app.nectarlink.android.ui.remote.GamepadPrefs
import app.nectarlink.android.ui.remote.PcPenPrefs
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.PermissionPrompts
import app.nectarlink.android.ui.askDisclosed
import app.nectarlink.services.client.NectarlinkServiceContract

/** A page of Settings, by what it is: a section, a device, or a page of its own. */
@Composable
internal fun SettingsPageContent(
    page: SettingsPage,
    env: SettingsEnv,
    onBack: (() -> Unit)?,
    highlight: SettingsHighlight?,
    onHighlightShown: (SettingsHighlight) -> Unit,
) {
    when (page) {
        is SettingsPage.Section -> SettingsPageFrame(
            page = page,
            title = stringResource(page.section.title),
            onBack = onBack,
            highlight = highlight,
            onHighlightShown = onHighlightShown,
            bottomPadding = env.bottomPadding,
        ) {
            when (page.section) {
                SettingsSection.POWER -> PowerPageContent(env)
                SettingsSection.NOTIFICATIONS -> NotificationsPage(env)
                SettingsSection.CALLS -> CallsPage(env)
                SettingsSection.CLIPBOARD -> ClipboardPage(env)
                SettingsSection.FILES -> FilesPage(env)
                SettingsSection.SCREEN -> ScreenPage(env)
                SettingsSection.SOUND -> SoundPage(env)
                SettingsSection.CONNECTION -> ConnectionPage(env)
                SettingsSection.BATTERY -> BatteryPage(env)
                SettingsSection.APPEARANCE -> AppearancePage(env)
                SettingsSection.STORAGE -> StoragePage(env)
                SettingsSection.HELP -> HelpPage(env)
            }
        }
        is SettingsPage.Device -> {
            val device = env.state.device(page.id) ?: return
            DevicePage(page, device, env, onBack, highlight, onHighlightShown)
        }
        is SettingsPage.Sub -> if (page.sub == SettingsSub.LICENSES) {
            LicensesPage(env.bottomPadding, onBack) { env.go(SettingsPage.License(it.name, it.version)) }
        } else {
            SubPage(page, env, onBack, highlight, onHighlightShown)
        }
        is SettingsPage.License -> LicensePage(page, env.bottomPadding, onBack)
        SettingsPage.Home, SettingsPage.Search -> Unit
    }
}

/**
 * One row per paired device of the right kind, leading to that device's own setting:
 * a feature's section shows where each device's switch for it lives.
 */
@Composable
private fun SettingsCardScope.DeviceLinks(env: SettingsEnv, base: String, hint: String, pcsOnly: Boolean, row: (Boolean) -> SettingRow) {
    env.state.devices.filter { !pcsOnly || !it.isAndroid }.forEach { device ->
        NavRow(
            key = "$base.${device.id}",
            title = device.name,
            hint = hint,
            icon = if (device.isAndroid) NectarIcons.Pref.Phone else NectarIcons.Pref.Pc,
            onClick = {
                val target = row(!device.isAndroid)
                val page = if (target.place is RowPlace.OnDeviceSub) {
                    SettingsPage.Sub(SettingsSub.AWAY, device.id)
                } else {
                    SettingsPage.Device(device.id)
                }
                env.land(SettingsLink(page, target.key))
            },
        )
    }
}

@Composable
private fun NotificationsPage(env: SettingsEnv) {
    SettingsGroup(null) {
        NotificationAccessRow(env.state.notificationAccess, env.permissions)
        SwitchRow(
            key = SettingRow.QUIET.key,
            title = stringResource(R.string.settings_quiet_while_using_pc),
            hint = stringResource(R.string.settings_quiet_while_using_pc_hint),
            checked = env.quietWhileUsingPc,
            onCheckedChange = env.onSetQuietWhileUsingPc,
        )
        DeviceLinks(env, "notif.away", stringResource(R.string.settings_xref_away), pcsOnly = true) { SettingRow.AWAY_NOTIFY }
    }
}

@Composable
private fun CallsPage(env: SettingsEnv) {
    val state = env.state
    val asks = env.permissions
    SettingsGroup(null) {
        PermissionRow(
            key = SettingRow.PERM_CALLS.key,
            title = stringResource(R.string.calls_title),
            granted = state.callAccess,
            offText = stringResource(R.string.calls_off),
            onClick = { if (state.callAccess) asks.appInfo() else asks.calls() },
        )
        PermissionRow(
            key = SettingRow.PERM_CONTACTS.key,
            title = stringResource(R.string.contacts_title),
            granted = state.contactsAccess,
            offText = stringResource(R.string.contacts_off),
            onClick = { if (state.contactsAccess) asks.appInfo() else asks.contacts() },
        )
        PermissionRow(
            key = SettingRow.PERM_SMS.key,
            title = stringResource(R.string.sms_title),
            granted = state.smsAccess,
            offText = stringResource(R.string.sms_off),
            onClick = { if (state.smsAccess) asks.appInfo() else asks.sms() },
        )
    }
}

@Composable
private fun ClipboardPage(env: SettingsEnv) {
    val context = LocalContext.current
    val background = env.state.hasElevatedCapability(NectarlinkServiceContract.CAP_CLIPBOARD_SYNC)
    SettingsGroup(null) {
        // Background sync is Elevated's; this row says so and leads there.
        NavRow(
            key = SettingRow.CLIP_BACKGROUND.key,
            title = stringResource(R.string.settings_background_sync),
            hint = stringResource(if (background) R.string.settings_background_sync_on else R.string.settings_background_sync_off),
            value = stringResource(if (background) R.string.settings_background_sync_with_elevated else R.string.settings_needs_elevated),
            onClick = env::setUpPower,
        )
        if (BuildConfig.PLAY && (Elevated.isSetUp() || PhoneClipboard.startupSync(context) != null)) {
            var startup by remember { mutableStateOf(PhoneClipboard.startupSync(context) == true) }
            SwitchRow(
                key = SettingRow.CLIP_STARTUP.key,
                title = stringResource(R.string.clipboard_startup_title),
                hint = stringResource(R.string.clipboard_startup_text),
                checked = startup,
                onCheckedChange = {
                    PhoneClipboard.setStartupSync(context, it)
                    startup = it
                },
            )
        }
        var syncPasswords by remember { mutableStateOf(PhoneClipboard.syncPasswords(context)) }
        SwitchRow(
            key = SettingRow.CLIP_PASSWORDS.key,
            title = stringResource(R.string.settings_clipboard_passwords),
            hint = stringResource(R.string.settings_clipboard_passwords_hint),
            checked = syncPasswords,
            onCheckedChange = {
                syncPasswords = it
                PhoneClipboard.setSyncPasswords(context, it)
            },
        )
        ScreenshotsRow(env)
        var autoSaveImages by remember { mutableStateOf(ClipboardSaver.autoSaveImages(context)) }
        SwitchRow(
            key = SettingRow.CLIP_SAVE_IMAGES.key,
            title = stringResource(R.string.settings_clipboard_save_images),
            hint = stringResource(R.string.settings_clipboard_save_images_hint),
            checked = autoSaveImages,
            onCheckedChange = {
                autoSaveImages = it
                ClipboardSaver.setAutoSaveImages(context, it)
            },
        )
        SwitchRow(
            key = SettingRow.CLIP_SUGGEST.key,
            title = stringResource(R.string.settings_clipboard_suggestions),
            hint = stringResource(R.string.settings_clipboard_suggestions_hint),
            checked = env.suggestClipboardActions,
            onCheckedChange = env.onSetSuggestClipboardActions,
        )
        // The history lives with the other histories; this row leads there.
        NavRow(
            key = "clip.hist",
            title = stringResource(R.string.data_clipboard_title),
            hint = stringResource(R.string.settings_in_storage),
            value = stringResource(if (env.state.clipboardHistoryEnabled) R.string.settings_sum_on else R.string.settings_state_off),
            onClick = { env.land(SettingsLink(SettingsPage.Section(SettingsSection.STORAGE), SettingRow.CLIPBOARD_HISTORY.key)) },
        )
        DeviceLinks(env, "clip.dev", stringResource(R.string.settings_xref_clipboard), pcsOnly = false) { SettingRow.DEV_CLIP_SHARE }
    }
}

/** Copy screenshots to PC: needs the photos permission (images), asked when it's turned on. */
@Composable
private fun SettingsCardScope.ScreenshotsRow(env: SettingsEnv) {
    val context = LocalContext.current
    var enabled by remember { mutableStateOf(PhoneClipboard.screenshotSyncSince(context) != Long.MAX_VALUE) }
    val answers by PermissionPrompts.answers.collectAsStateWithLifecycle()
    val hasAccess = remember(env.state.photoAccess, env.state.photoPartialAccess, answers) { RecentPhotos.hasImageAccess(context) }
    SwitchRow(
        key = SettingRow.CLIP_SCREENSHOTS.key,
        title = stringResource(R.string.settings_clipboard_screenshots),
        hint = stringResource(R.string.settings_clipboard_screenshots_hint),
        checked = enabled,
        onCheckedChange = {
            enabled = it
            PhoneClipboard.setScreenshotSync(context, it)
            if (it && !hasAccess) askDisclosed(context, RecentPhotos.imagePermissions)
        },
        note = if (enabled && !hasAccess) {
            {
                NeedsPermissionLine(stringResource(R.string.settings_needs_photos))
                TextButton(onClick = { askDisclosed(context, RecentPhotos.imagePermissions) }) {
                    Text(stringResource(R.string.action_allow))
                }
            }
        } else {
            null
        },
    )
}

/** "Needs Photos" with the warning glyph, beside the button that allows it. */
@Composable
internal fun NeedsPermissionLine(text: String) {
    val color = warnColor()
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.heightIn(min = 48.dp)) {
        Icon(painterResource(NectarIcons.Pref.Warning), contentDescription = null, tint = color, modifier = Modifier.size(16.dp))
        Spacer(Modifier.size(6.dp))
        Text(text, style = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.Medium), color = color)
    }
}

@Composable
private fun FilesPage(env: SettingsEnv) {
    val state = env.state
    val context = LocalContext.current
    val pickFolder = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        if (uri != null) env.onAddSafFolder(uri)
    }
    SettingsGroup(null) {
        PhotosPermissionRow(state.photoAccess, state.photoPartialAccess, env.permissions)
        if (env.rowContext.allFilesOffered) {
            PermissionRow(
                key = SettingRow.PERM_ALL_FILES.key,
                title = stringResource(R.string.storage_all_files_title),
                granted = state.storageAllFilesAccess,
                offText = stringResource(R.string.storage_all_files_off),
                onClick = { runCatching { context.startActivity(app.nectarlink.android.storage.PhoneStorage.allFilesAccessIntent(context)) } },
            )
        }
        if (!state.storageAllFilesAccess) {
            ActionRow(
                key = SettingRow.FOLDERS.key,
                title = stringResource(R.string.storage_saf_title),
                button = stringResource(R.string.storage_add_folder),
                outlined = true,
                onClick = { pickFolder.pick(context, null) },
            )
            state.storageSafFolders.forEach { name ->
                ActionRow(
                    key = "files.folder.$name",
                    title = name,
                    button = stringResource(R.string.storage_remove_folder),
                    icon = NectarIcons.Pref.Files,
                    onClick = { env.onRemoveSafFolder(name) },
                )
            }
        }
    }
    SettingsGroup(stringResource(R.string.settings_group_received)) {
        var openShared by remember { mutableStateOf(TransferNotifications.openSharedFiles(context)) }
        SwitchRow(
            key = SettingRow.OPEN_SHARED.key,
            title = stringResource(R.string.settings_open_shared_files),
            hint = stringResource(R.string.settings_open_shared_files_hint),
            checked = openShared,
            onCheckedChange = {
                openShared = it
                TransferNotifications.setOpenSharedFiles(context, it)
            },
        )
        SaveFolderRows(env.onSetReceiveFolder)
        NavRow(
            key = SettingRow.RECEIVED_FOLDER.key,
            title = stringResource(R.string.settings_received_folder),
            hint = stringResource(R.string.settings_received_folder_hint),
            value = receivedFolderName(context) ?: stringResource(R.string.settings_received_folder_downloads),
            onClick = { env.go(SettingsPage.Sub(SettingsSub.RECEIVED_FOLDER)) },
        )
        DeviceLinks(env, "files.dev", stringResource(R.string.settings_xref_files), pcsOnly = false) { SettingRow.DEV_STORAGE }
    }
    SettingsGroup(stringResource(R.string.settings_group_nearby)) {
        SwitchRow(
            key = SettingRow.LOCALSEND.key,
            title = stringResource(R.string.settings_localsend_title),
            hint = stringResource(R.string.settings_localsend_subtitle),
            checked = state.localsendEnabled,
            onCheckedChange = env.onToggleLocalSend,
            icon = NectarIcons.Send,
        )
    }
}

@Composable
private fun ScreenPage(env: SettingsEnv) {
    val context = LocalContext.current
    SettingsGroup(stringResource(R.string.settings_group_pc_screen)) {
        SegmentRow(
            key = SettingRow.RESOLUTION.key,
            title = stringResource(R.string.webcam_resolution_label),
            wrap = true,
            options = SCREEN_RESOLUTIONS.map { value ->
                value.toString() to stringResource(
                    when (value) {
                        480 -> R.string.pc_mirror_quality_480p
                        1080 -> R.string.pc_mirror_quality_1080p
                        1440 -> R.string.pc_mirror_quality_1440p
                        else -> R.string.pc_mirror_quality_720p
                    },
                )
            },
            selected = env.screenResolution.toString(),
            onSelect = { env.onScreenResolution(it.toInt()) },
        )
        SegmentRow(
            key = SettingRow.FRAME_RATE.key,
            title = stringResource(R.string.pc_mirror_frame_rate),
            wrap = true,
            options = rememberScreenFrameRates().choices.map { it.toString() to stringResource(R.string.pc_mirror_fps, it) },
            selected = env.screenFrameRate.toString(),
            onSelect = { env.onScreenFrameRate(it.toInt()) },
        )
        SliderRow(
            key = SettingRow.TOUCHPAD.key,
            title = stringResource(R.string.settings_touchpad_sensitivity),
            value = env.touchpadSensitivity,
            valueText = stringResource(R.string.settings_touchpad_sensitivity_value, env.touchpadSensitivity),
            range = 0.5f..2.5f,
            onChange = env.onTouchpadSensitivity,
        )
        val autoHideGamepad by remember(context) { GamepadPrefs.autoHideControls(context) }.collectAsStateWithLifecycle()
        SwitchRow(
            key = SettingRow.GAMEPAD_AUTO_HIDE.key,
            title = stringResource(R.string.settings_gamepad_auto_hide),
            hint = null,
            checked = autoHideGamepad,
            onCheckedChange = { GamepadPrefs.setAutoHideControls(context, it) },
        )
        // The stylus as the PC's pen (#1247): only on a phone or tablet that has (or had) one.
        if (env.rowContext.stylus) {
            val pen by remember(context) { PcPenPrefs.prefs(context) }.collectAsStateWithLifecycle()
            NavRow(
                key = SettingRow.STYLUS.key,
                title = stringResource(R.string.settings_stylus),
                hint = stringResource(R.string.settings_stylus_use_as_pen_hint),
                value = stringResource(if (pen.useAsPen) R.string.settings_stylus_use_as_pen else R.string.settings_state_off),
                onClick = { env.go(SettingsPage.Sub(SettingsSub.STYLUS)) },
            )
        }
    }
    SettingsGroup(stringResource(R.string.settings_group_phone_from_pc)) {
        val hideKeyboard by SoftKeyboardHider.enabled.collectAsStateWithLifecycle()
        SwitchRow(
            key = SettingRow.HIDE_KEYBOARD.key,
            title = stringResource(R.string.settings_hide_phone_keyboard),
            hint = stringResource(R.string.settings_hide_phone_keyboard_hint),
            checked = hideKeyboard,
            onCheckedChange = { SoftKeyboardHider.setEnabled(context, it) },
            needs = Needs.ASSIST,
            needsMet = env.assistOn,
            onSetUp = env::setUpPower,
        )
        val wheelAsFinger by remember(context) { WheelAsFinger.enabled(context) }.collectAsStateWithLifecycle()
        SwitchRow(
            key = SettingRow.WHEEL_FINGER.key,
            title = stringResource(R.string.settings_wheel_finger),
            hint = stringResource(R.string.settings_wheel_finger_hint),
            checked = wheelAsFinger,
            onCheckedChange = { WheelAsFinger.set(context, it) },
            needs = Needs.ELEVATED,
            needsMet = env.elevatedRunning,
            onSetUp = env::setUpPower,
        )
        PermissionRow(
            key = SettingRow.PERM_DND.key,
            title = stringResource(R.string.dnd_access_title),
            granted = env.state.dndAccess,
            offText = stringResource(R.string.dnd_access_off),
            onClick = env.permissions::dnd,
        )
        PermissionRow(
            key = SettingRow.PERM_BRIGHTNESS.key,
            title = stringResource(R.string.write_settings_title),
            granted = env.state.writeSettingsAccess || env.state.hasElevatedCapability(NectarlinkServiceContract.CAP_SYSTEM_TOGGLES),
            offText = stringResource(R.string.write_settings_off),
            onClick = env.permissions::brightness,
        )
        DeviceLinks(env, "screen.dev", stringResource(R.string.settings_xref_screen), pcsOnly = false) { isPc ->
            if (isPc) SettingRow.DEV_MIRROR_ASK else SettingRow.DEV_CONTROL
        }
    }
}

@Composable
private fun SoundPage(env: SettingsEnv) {
    SettingsGroup(null) {
        SwitchRow(
            key = SettingRow.PC_MEDIA.key,
            title = stringResource(R.string.settings_pc_media_notification),
            hint = stringResource(R.string.settings_pc_media_notification_hint),
            checked = env.pcMediaNotification,
            onCheckedChange = env.onSetPcMediaNotification,
        )
        SwitchRow(
            key = SettingRow.VOLUME_KEYS.key,
            title = stringResource(R.string.settings_volume_keys_control_pc),
            hint = stringResource(R.string.settings_volume_keys_control_pc_hint),
            checked = env.volumeKeysControlPc && env.pcMediaNotification,
            enabled = env.pcMediaNotification,
            onCheckedChange = env.onSetVolumeKeysControlPc,
        )
        SwitchRow(
            key = SettingRow.PAUSE_ON_PC_SOUND_STOP.key,
            title = stringResource(R.string.settings_pause_media_on_pc_sound_stop),
            hint = stringResource(R.string.settings_pause_media_on_pc_sound_stop_hint),
            checked = env.pauseMediaOnPcSoundStop,
            onCheckedChange = env.onSetPauseMediaOnPcSoundStop,
        )
        // #321: more buffer survives a busy Wi-Fi, less is closer to live.
        SegmentRow(
            key = SettingRow.SOUND_BUFFER.key,
            title = stringResource(R.string.settings_pc_sound_buffer),
            hint = stringResource(R.string.settings_pc_sound_buffer_hint),
            options = listOf(
                "40" to stringResource(R.string.settings_buffer_low),
                "100" to stringResource(R.string.settings_buffer_medium),
                "200" to stringResource(R.string.settings_buffer_high),
            ),
            selected = env.pcSoundBufferMs.toString(),
            onSelect = { env.onSetPcSoundBufferMs(it.toInt()) },
        )
        RingSoundRow()
    }
}

@Composable
private fun ConnectionPage(env: SettingsEnv) {
    val state = env.state
    val context = LocalContext.current
    val core = remember(context) { (context.applicationContext as NectarlinkApplication).core }
    // A PC reaches the phone over Bluetooth when nothing else does (#313). Turning it on
    // asks for what it needs on the way: Nearby devices, then Bluetooth itself.
    val turnOnBluetooth = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        core.recheckBluetoothLink()
    }
    val bluetoothLinkOn = {
        env.onToggleBluetoothLink(true)
        if (!BluetoothLink.isOn(context) && BluetoothLink.hasAdapter(context)) {
            runCatching { turnOnBluetooth.launch(BluetoothLink.enableIntent()) }
        }
    }
    val askBluetooth = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) bluetoothLinkOn() else core.recheckBluetoothLink()
    }
    // Back from Android's settings: allowed, turned on or paired there meanwhile.
    val lifecycleOwner = androidx.lifecycle.compose.LocalLifecycleOwner.current
    val rechecks = state.bluetoothLink || state.onlyOverBluetooth.isNotEmpty()
    DisposableEffect(lifecycleOwner, rechecks) {
        if (rechecks) core.recheckBluetoothLink()
        val observer = androidx.lifecycle.LifecycleEventObserver { _, event ->
            if (event == androidx.lifecycle.Lifecycle.Event.ON_RESUME && rechecks) core.recheckBluetoothLink()
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }
    // PCs that are only reached over Bluetooth keep the link on, and USB only off.
    val onlyBluetooth = state.onlyOverBluetooth.joinToString { it.name }
    val linkOn = state.bluetoothLink || onlyBluetooth.isNotEmpty()
    val btStatus = if (linkOn) state.bluetoothLinkStatus else BluetoothLinkStatus.OFF
    val btFix = BluetoothLinkStatusLogic.fix(btStatus)
    val btText = BluetoothLinkStatusLogic.text(btStatus)
    SettingsGroup(stringResource(R.string.settings_group_ways)) {
        SwitchRow(
            key = SettingRow.MOBILE_DATA.key,
            title = stringResource(R.string.guide_away_title),
            hint = stringResource(R.string.settings_mobile_data_body),
            checked = state.awayMode,
            onCheckedChange = env.onToggleAwayMode,
        )
        NavRow(
            key = SettingRow.RELAY.key,
            title = stringResource(R.string.settings_relay_servers),
            hint = stringResource(R.string.settings_relay_hint),
            onClick = { env.go(SettingsPage.Sub(SettingsSub.RELAY)) },
        )
        SwitchRow(
            key = SettingRow.USB_ONLY.key,
            title = stringResource(R.string.settings_usb_only_title),
            hint = if (onlyBluetooth.isEmpty()) {
                stringResource(R.string.settings_usb_only_body)
            } else {
                stringResource(R.string.settings_usb_only_held, onlyBluetooth)
            },
            checked = state.usbOnly,
            enabled = state.usbOnly || onlyBluetooth.isEmpty(),
            onCheckedChange = env.onToggleUsbOnly,
        )
        SwitchRow(
            key = SettingRow.BLUETOOTH.key,
            title = stringResource(R.string.settings_bluetooth_link_title),
            hint = if (onlyBluetooth.isEmpty()) {
                stringResource(R.string.settings_bluetooth_link_body)
            } else {
                stringResource(R.string.settings_bluetooth_link_held, onlyBluetooth)
            },
            checked = linkOn,
            enabled = onlyBluetooth.isEmpty(),
            onCheckedChange = { on ->
                val permission = BluetoothLink.permission
                when {
                    !on -> env.onToggleBluetoothLink(false)
                    permission != null && !BluetoothLink.hasPermission(context) -> {
                        env.onToggleBluetoothLink(true)
                        askBluetooth.launch(permission)
                    }
                    else -> bluetoothLinkOn()
                }
            },
            note = if (btText != null) {
                {
                    if (BluetoothLinkStatusLogic.needsAction(btStatus)) {
                        NeedsPermissionLine(stringResource(btText))
                    } else {
                        Text(
                            stringResource(btText),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.heightIn(min = 48.dp).wrapContentHeight(Alignment.CenterVertically),
                        )
                    }
                }
            } else {
                null
            },
            action = BluetoothLinkStatusLogic.fixLabel(btFix)?.let { label ->
                RowAction(stringResource(label)) {
                    when (btFix) {
                        BluetoothLinkFix.ALLOW -> BluetoothLink.permission?.let { askBluetooth.launch(it) }
                        BluetoothLinkFix.TURN_ON -> runCatching { turnOnBluetooth.launch(BluetoothLink.enableIntent()) }
                        BluetoothLinkFix.PAIR -> BluetoothLink.openBluetoothSettings(context)
                        BluetoothLinkFix.NONE -> Unit
                    }
                }
            },
        )
    }
    // When the phone looks for its PCs by itself (#397).
    SettingsGroup(stringResource(R.string.settings_group_looking)) {
        var knownOnly by remember { mutableStateOf(core.reconnectKnownOnly) }
        var known by remember { mutableIntStateOf(core.reconnectKnownNetworks) }
        var giveUp by remember { mutableIntStateOf(core.reconnectGiveUpMinutes) }
        var picking by remember { mutableStateOf(false) }
        SwitchRow(
            key = SettingRow.KNOWN_NETWORKS.key,
            title = stringResource(R.string.reconnect_known_only_title),
            hint = if (known > 0) {
                stringResource(R.string.reconnect_known_only_body) + " " + pluralStringResource(R.plurals.reconnect_known_count, known, known)
            } else {
                stringResource(R.string.reconnect_known_only_body)
            },
            checked = knownOnly,
            onCheckedChange = { on ->
                knownOnly = on
                core.setReconnectKnownOnly(on)
                known = core.reconnectKnownNetworks
            },
            action = if (known > 0) {
                RowAction(stringResource(R.string.reconnect_forget)) {
                    core.forgetReconnectNetworks()
                    known = 0
                }
            } else {
                null
            },
        )
        PickRow(
            key = SettingRow.GIVE_UP.key,
            title = stringResource(R.string.reconnect_give_up_title),
            hint = stringResource(R.string.reconnect_give_up_body),
            value = stringResource(giveUpLabel(giveUp)),
            onClick = { picking = true },
        )
        if (picking) {
            ChoiceSheet(
                title = stringResource(R.string.reconnect_give_up_title),
                options = ReconnectPolicy.GIVE_UP_CHOICES.map { it.toString() to stringResource(giveUpLabel(it)) },
                selected = giveUp.toString(),
                onSelect = { value ->
                    val minutes = value.toIntOrNull() ?: 0
                    giveUp = minutes
                    core.setReconnectGiveUpMinutes(minutes)
                    picking = false
                },
                onDismiss = { picking = false },
            )
        }
    }
}

@Composable
private fun BatteryPage(env: SettingsEnv) {
    val state = env.state
    val context = LocalContext.current
    SettingsGroup(null) {
        SwitchRow(
            key = SettingRow.RUN_IN_BACKGROUND.key,
            title = stringResource(R.string.settings_run_in_background),
            hint = stringResource(R.string.settings_run_in_background_hint),
            checked = env.backgroundServiceEnabled,
            onCheckedChange = env.onToggleBackgroundService,
        )
        BackgroundPermissionRow(state.backgroundUnrestricted, env.permissions)
        SwitchRow(
            key = SettingRow.HIDE_RECENTS.key,
            title = stringResource(R.string.settings_hide_from_recents),
            hint = stringResource(R.string.settings_hide_from_recents_hint),
            checked = env.hideFromRecents,
            onCheckedChange = env.onSetHideFromRecents,
        )
        CompanionRow(env)
    }
    SettingsGroup(stringResource(R.string.settings_group_charging)) {
        val limits by BatteryLimits.flow(context).collectAsStateWithLifecycle()
        NavRow(
            key = SettingRow.BATTERY_LIMITS.key,
            title = stringResource(R.string.battery_limits_title),
            hint = stringResource(R.string.battery_limits_hint),
            value = if (limits.enabled) {
                if (limits.upperOn) stringResource(R.string.settings_sum_unplug_at, limits.upper) else stringResource(R.string.settings_sum_on)
            } else {
                stringResource(R.string.settings_state_off)
            },
            onClick = { env.go(SettingsPage.Sub(SettingsSub.BATTERY_LIMITS)) },
        )
        DeviceBatteryAlertsRow()
    }
}

/** Companion Device association, so Android wakes NectarLink when a PC's beacon is near. */
@Composable
private fun SettingsCardScope.CompanionRow(env: SettingsEnv) {
    val context = LocalContext.current
    val associated = env.state.companionAssociated
    val chooser = rememberLauncherForActivityResult(ActivityResultContracts.StartIntentSenderForResult()) { result ->
        if (result.resultCode == Activity.RESULT_OK) PcCompanion.startObservingPresence(context)
        env.onAccessChanged()
    }
    val devices = env.state.devices
    ActionRow(
        key = SettingRow.COMPANION.key,
        title = stringResource(R.string.companion_wake_title),
        hint = stringResource(if (associated) R.string.companion_wake_on else R.string.companion_wake_off),
        button = stringResource(if (associated) R.string.action_manage else R.string.companion_wake_associate),
        outlined = true,
        onClick = {
            val activity = context.findActivity() ?: return@ActionRow
            val core = (context.applicationContext as NectarlinkApplication).core
            val primary = devices.firstOrNull { it.online } ?: devices.firstOrNull()
            // The PC broadcasts its beacon only while a phone asks for it.
            core.wantBeaconForSetup()
            PcCompanion.requestAssociation(
                activity = activity,
                pcName = primary?.name ?: "PC",
                pcDeviceId = primary?.id,
                beaconFrames = primary?.let { core.peerBeaconFrames(it.id) }.orEmpty(),
                beaconUuids = primary?.let { core.peerBeaconUuids(it.id) }.orEmpty(),
                onResult = { env.onAccessChanged() },
                onLauncherFallback = { sender ->
                    runCatching { chooser.launch(IntentSenderRequest.Builder(sender).build()) }
                },
            )
        },
    )
}
