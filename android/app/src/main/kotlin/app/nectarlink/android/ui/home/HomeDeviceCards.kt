// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import app.nectarlink.android.core.Device

/**
 * The order of the paired devices' cards on Home (#651): the connected ones first, PCs before
 * phones and tablets, each in the order they were paired. Which one connected first doesn't
 * matter, so with the same devices connected the first card is the same at every start.
 */
internal fun homeDeviceCards(devices: List<Device>): List<Device> =
    devices.sortedWith(compareByDescending<Device> { it.online }.thenBy { it.isAndroid }.thenBy { it.pairedAt })

/** The device Home shows: the saved choice while it's still paired, otherwise the first card (#1469). */
internal fun resolveHomeDevice(deviceCards: List<Device>, selectedDeviceId: String?): Device? =
    deviceCards.firstOrNull { it.id == selectedDeviceId } ?: deviceCards.firstOrNull()

/**
 * Reconciles the persisted Home selection against the loaded [deviceCards] (#1469).
 * Leaves the saved ID untouched when nothing is saved yet, while devices haven't loaded
 * ([deviceCards] is empty), or while the saved device is still present. Only falls back
 * to the first card once [deviceCards] is non-empty and the saved ID is truly gone.
 */
internal fun reconcileSelectedHomeDeviceId(selectedDeviceId: String?, deviceCards: List<Device>): String? =
    when {
        selectedDeviceId == null -> null
        deviceCards.isEmpty() -> selectedDeviceId
        deviceCards.any { it.id == selectedDeviceId } -> selectedDeviceId
        else -> deviceCards.first().id
    }
