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
