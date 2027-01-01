// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import androidx.annotation.DrawableRes
import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import app.nectarlink.android.R
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.wifi.WIFI_SHARE_TOGGLE

/** The core's switch for taking what a device copied; it refuses that device's clipboard when off. */
internal const val CLIPBOARD_RECEIVE_TOGGLE = "clipboard_receive"

/** The core's switch for a phone or tablet asking for this one's screen; its question is refused when off. */
internal const val PHONE_SCREEN_TOGGLE = "phone_screen"

/**
 * What of this phone a paired device may use, each with its own switch for that device.
 * [toggle] is the core's name for it; the core refuses what's off and tells the PC, so
 * the PC shows it as turned off here. All are on until the user turns one off.
 */
internal enum class DeviceAccess(val toggle: String, val row: SettingRow, @DrawableRes val icon: Int) {
    NOTIFICATIONS("notifications", SettingRow.DEV_USE_NOTIFICATIONS, NectarIcons.Pref.Notifications),
    MESSAGES("messages", SettingRow.DEV_USE_MESSAGES, NectarIcons.Chat),
    CALLS("calls", SettingRow.DEV_USE_CALLS, NectarIcons.Pref.Calls),
    CONTACTS("contacts", SettingRow.DEV_USE_CONTACTS, NectarIcons.Pref.Name),
    PHOTOS("photos", SettingRow.DEV_USE_PHOTOS, NectarIcons.Pref.Reports),
    SCREEN("mirroring", SettingRow.DEV_USE_SCREEN, NectarIcons.Pref.Screen),
    CAMERA("webcam", SettingRow.DEV_USE_CAMERA, NectarIcons.Pref.Camera),
    QUICK_SETTINGS("toggles", SettingRow.DEV_USE_QUICK_SETTINGS, NectarIcons.Pref.Tiles),
    MEDIA("media", SettingRow.DEV_USE_MEDIA, NectarIcons.Pref.Sound),
    ;

    /** Whether the switch is there for [device]: another phone only gets notifications of these. */
    fun isFor(device: Device): Boolean = !device.isAndroid || this == NOTIFICATIONS

    companion object {
        val toggles: Set<String> = entries.mapTo(mutableSetOf()) { it.toggle }

        /** The other switches on a PC's page that it can ask for, by the core's name. */
        private val others = mapOf(
            "storage" to SettingRow.DEV_STORAGE,
            "mic" to SettingRow.DEV_MIC,
            WIFI_SHARE_TOGGLE to SettingRow.DEV_WIFI,
            CLIPBOARD_RECEIVE_TOGGLE to SettingRow.DEV_CLIP_ACCEPT,
            "links" to SettingRow.DEV_LINKS,
            "backup" to SettingRow.DEV_BACKUP,
            "contacts_backup" to SettingRow.DEV_BACKUP_CONTACTS,
            "unlock" to SettingRow.DEV_UNLOCK,
        )

        /** The row of the switch a PC asks for with `allow:<toggle>`, or null for one that's not on its page. */
        fun rowFor(toggle: String): SettingRow? = entries.firstOrNull { it.toggle == toggle }?.row ?: others[toggle]
    }
}

/** The switches of [DeviceAccess] for [device]. */
@Composable
internal fun DeviceAccessGroup(device: Device, onChange: (toggle: String, allowed: Boolean) -> Unit) {
    SettingsGroup(stringResource(R.string.settings_device_access)) {
        DeviceAccess.entries.filter { it.isFor(device) }.forEach { access ->
            SwitchRow(
                key = access.row.key,
                title = stringResource(access.row.title),
                hint = stringResource(access.row.hint),
                checked = access.toggle !in device.accessOff,
                icon = access.icon,
                onCheckedChange = { on -> onChange(access.toggle, on) },
            )
        }
    }
}
