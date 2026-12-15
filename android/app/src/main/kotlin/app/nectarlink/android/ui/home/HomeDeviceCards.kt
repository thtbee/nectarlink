// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import app.nectarlink.android.core.Device

/**
 * The order of the paired devices' cards on Home (#651): the connected ones first, the one
 * connected longest first ([connectedOrder]), then the rest as before, PCs first. A connected
 * device missing from [connectedOrder] comes after those in it, in the same order as the rest.
 */
internal fun homeDeviceCards(devices: List<Device>, connectedOrder: List<String>): List<Device> {
    val placed = devices.filter { !it.isAndroid } + devices.filter { it.isAndroid }
    val rank = connectedOrder.withIndex().associate { (i, id) -> id to i }
    val (connected, rest) = placed.partition { it.online }
    return connected.sortedBy { rank[it.id] ?: Int.MAX_VALUE } + rest
}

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
