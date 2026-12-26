// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import android.content.Context
import android.text.format.DateUtils
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import app.nectarlink.android.R
import app.nectarlink.android.core.Device
import app.nectarlink.core.DeviceKind

/**
 * What to call each device where several are listed together, by its ID. Usually its name; two
 * with the same one also say what tells them apart: the system ("LOQie · Windows"), or when they
 * were paired if that's the same too. A name can be changed on the device's page in Settings.
 */
internal fun distinctNames(
    devices: List<Device>,
    system: (Device) -> String,
    paired: (Device) -> String,
): Map<String, String> {
    val shown = LinkedHashMap<String, String>()
    for (group in devices.groupBy { it.name.trim().lowercase() }.values) {
        val more: (Device) -> String? = when {
            group.size == 1 -> ({ _ -> null })
            group.distinctBy(system).size == group.size -> system
            group.distinctBy(paired).size == group.size -> paired
            // Paired the same day as well: numbered in the order they were paired.
            else -> ({ device -> "${group.sortedBy { it.pairedAt }.indexOf(device) + 1}" })
        }
        for (device in group) shown[device.id] = listOfNotNull(device.name, more(device)).joinToString(" · ")
    }
    return shown
}

/** [distinctNames] in the app's words. */
internal fun shownNames(context: Context, devices: List<Device>): Map<String, String> = distinctNames(
    devices = devices,
    system = { device ->
        when (device.kind) {
            DeviceKind.PHONE -> context.getString(R.string.peer_kind_phone)
            DeviceKind.TABLET -> context.getString(R.string.peer_kind_tablet)
            else -> when (device.os.lowercase()) {
                "windows" -> "Windows"
                "macos", "darwin" -> "macOS"
                "linux" -> "Linux"
                else -> device.os.ifBlank { context.getString(R.string.home_card_pc) }
            }
        }
    },
    paired = { device ->
        val on = DateUtils.formatDateTime(
            context,
            device.pairedAt * 1000L,
            DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_ABBREV_MONTH,
        )
        context.getString(R.string.device_paired_on, on)
    },
)

@Composable
internal fun shownNames(devices: List<Device>): Map<String, String> {
    val context = LocalContext.current
    return remember(context, devices) { shownNames(context, devices) }
}
