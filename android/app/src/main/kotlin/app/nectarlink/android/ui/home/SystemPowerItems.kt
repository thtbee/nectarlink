// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import androidx.annotation.StringRes
import app.nectarlink.android.R
import app.nectarlink.android.core.Device
import app.nectarlink.core.FeatureStatus
import app.nectarlink.core.PcBacklight

/** Why "Choose what it shows" can't offer an item for this device. */
internal enum class ItemBlock(@StringRes val reason: Int) {
    /** The PC doesn't do it (its system, or its app version). */
    NOT_ON_THIS_PC(R.string.home_item_not_on_pc),

    /** The PC could, once something is set up there (hibernation, the unlock add-on). */
    NEEDS_SETUP_ON_PC(R.string.home_item_needs_pc_setup),

    /** Turned off for this PC in this phone's settings. */
    TURNED_OFF(R.string.home_item_turned_off),
}

private const val PC_ACTIONS = "device.pc_actions"
private const val UNLOCK_FROM_PHONE = "device.unlock_from_phone"

/** The capability-matrix feature a System & power item needs, if it needs one. */
private fun featureOf(itemId: String): String? = when (itemId) {
    HomeCardItemIds.LOCK, HomeCardItemIds.SLEEP -> PC_ACTIONS
    HomeCardItemIds.HIBERNATE -> "device.pc_hibernate"
    HomeCardItemIds.SHUTDOWN -> "device.pc_shutdown"
    HomeCardItemIds.RESTART -> "device.pc_restart"
    HomeCardItemIds.SCREEN_OFF -> "device.pc_screen_off"
    HomeCardItemIds.BRIGHTNESS -> "device.pc_brightness"
    HomeCardItemIds.UNLOCK -> UNLOCK_FROM_PHONE
    else -> null
}

/**
 * Why the System & power card can't show [itemId] for [device], or null when it can (or when
 * the PC hasn't said yet). "Choose what it shows" greys such items out with the reason, so an
 * item is never ticked and then silently missing from the card. [displays] are the screens the PC
 * can set the brightness of, or null while it hasn't said.
 */
internal fun systemPowerItemBlock(device: Device, itemId: String, displays: List<PcBacklight>? = null): ItemBlock? {
    if (itemId == HomeCardItemIds.RADIOS) {
        val state = device.deckState ?: return null
        return if (state.wifi == null && state.bluetooth == null) ItemBlock.NOT_ON_THIS_PC else null
    }
    val feature = featureOf(itemId) ?: return null
    if (feature != PC_ACTIONS && feature != UNLOCK_FROM_PHONE) {
        featureBlock(device, PC_ACTIONS, ItemBlock.NOT_ON_THIS_PC)?.let { return it }
    }
    val whenMissing = when (itemId) {
        // Windows can have hibernation turned off, and Linux needs swap and resume set up for
        // it; Macs don't hibernate on request.
        HomeCardItemIds.HIBERNATE ->
            if (device.os.equals("macos", ignoreCase = true)) ItemBlock.NOT_ON_THIS_PC else ItemBlock.NEEDS_SETUP_ON_PC
        // Windows unlocks from the phone once its sign-in add-on is installed; Linux unlocks
        // only when its own lock screen asks the phone.
        HomeCardItemIds.UNLOCK ->
            if (device.os.equals("windows", ignoreCase = true)) ItemBlock.NEEDS_SETUP_ON_PC else ItemBlock.NOT_ON_THIS_PC
        else -> ItemBlock.NOT_ON_THIS_PC
    }
    featureBlock(device, feature, whenMissing)?.let { return it }
    if (itemId == HomeCardItemIds.UNLOCK && device.has(feature) && !device.unlockEnabled) return ItemBlock.TURNED_OFF
    if (itemId == HomeCardItemIds.BRIGHTNESS && displays?.isEmpty() == true) return ItemBlock.NOT_ON_THIS_PC
    return null
}

/** Why [feature] doesn't work with [device]; [whenMissing] when the PC doesn't offer what it needs. */
private fun featureBlock(device: Device, feature: String, whenMissing: ItemBlock): ItemBlock? {
    val status = device.features.firstOrNull { it.id == feature }?.status ?: return null
    return when (status) {
        is FeatureStatus.Available, is FeatureStatus.Partial -> null
        is FeatureStatus.Unsupported -> ItemBlock.NOT_ON_THIS_PC
        is FeatureStatus.Locked -> when (status.upgrade.action) {
            "enableToggle", "allowOnPhone" -> ItemBlock.TURNED_OFF
            else -> whenMissing
        }
    }
}

/** Whether the System & power card can show [itemId] for [device] right now. */
internal fun systemPowerItemReady(device: Device, itemId: String, displays: List<PcBacklight>? = null): Boolean = when (itemId) {
    HomeCardItemIds.BRIGHTNESS -> brightnessOffered(device) && !displays.isNullOrEmpty()
    HomeCardItemIds.RADIOS -> device.online && (device.deckState?.wifi != null || device.deckState?.bluetooth != null)
    HomeCardItemIds.RECORD, HomeCardItemIds.RING -> true
    HomeCardItemIds.UNLOCK -> device.has(UNLOCK_FROM_PHONE) && device.unlockEnabled
    else -> featureOf(itemId)?.let { device.has(PC_ACTIONS) && device.has(it) } ?: false
}

/** The items the card shows: the ticked ones the PC can do, in the order the user chose. */
internal fun systemPowerShown(device: Device, ticked: List<String>, displays: List<PcBacklight>? = null): List<String> =
    ticked.filter { systemPowerItemReady(device, it, displays) }

/** Whether to ask [device] for its screens: it can still have none with a brightness to set. */
internal fun brightnessOffered(device: Device): Boolean =
    device.online && device.has(PC_ACTIONS) && device.has("device.pc_brightness")

/** The items that are switches or sliders rather than tiles. */
internal val SYSTEM_POWER_CONTROLS = setOf(HomeCardItemIds.RADIOS, HomeCardItemIds.BRIGHTNESS)

/** [shown] in its order, with each of [SYSTEM_POWER_CONTROLS] on a row of its own and the tiles between them together. */
internal fun systemPowerRows(shown: List<String>): List<List<String>> =
    shown.fold(emptyList()) { rows, id ->
        val last = rows.lastOrNull()
        if (last == null || id in SYSTEM_POWER_CONTROLS || last.last() in SYSTEM_POWER_CONTROLS) {
            rows + listOf(listOf(id))
        } else {
            rows.dropLast(1) + listOf(last + id)
        }
    }

/** One row of "Choose what it shows". */
internal data class ChooseRow(
    val itemId: String,
    val checked: Boolean,
    /** Why it can't be picked, or null. */
    val block: ItemBlock?,
    val canUp: Boolean,
    val canDown: Boolean,
    /** Unticking it would leave nothing to show. */
    val lastOne: Boolean,
)

/**
 * The rows "Choose what it shows" lists for [spec]: the ticked items the device can do, in
 * their order, then the unticked ones, then the ones it can't do with [blockOf]'s reason.
 * A blocked item stays in [ticked] (so it comes back if the device gains it) but shows
 * unticked and can't be moved.
 */
internal fun chooseRows(spec: CardSpec, ticked: List<String>, blockOf: (String) -> ItemBlock?): List<ChooseRow> {
    val order = tickedOrder(spec, ticked)
    val blocks = spec.choosableItems.associateWith(blockOf)
    val shown = order.filter { blocks[it] == null }
    val unticked = spec.choosableItems.filter { it !in order && blocks[it] == null }
    val blocked = spec.choosableItems.filter { blocks[it] != null }
    return shown.mapIndexed { i, id ->
        ChooseRow(id, checked = true, block = null, canUp = i > 0, canDown = i < shown.lastIndex, lastOne = shown.size <= 1)
    } + unticked.map { id ->
        ChooseRow(id, checked = false, block = null, canUp = false, canDown = false, lastOne = false)
    } + blocked.map { id ->
        ChooseRow(id, checked = false, block = blocks[id], canUp = false, canDown = false, lastOne = false)
    }
}

/** The ticked items, kept to what [spec] lists; the defaults when nothing valid is saved. */
internal fun tickedOrder(spec: CardSpec, ticked: List<String>): List<String> =
    ticked.filter { it in spec.choosableItems }.distinct().ifEmpty { spec.defaultItems }

/**
 * [order] with [itemId] swapped with the item before (or after) it among [shown], so moving
 * skips the items the device can't do but keeps them where they are.
 */
internal fun moveAmongShown(order: List<String>, itemId: String, up: Boolean, shown: Set<String>): List<String> {
    val visible = order.filter { it in shown }
    val from = visible.indexOf(itemId)
    val to = if (up) from - 1 else from + 1
    if (from < 0 || to !in visible.indices) return order
    val other = visible[to]
    return order.map {
        when (it) {
            itemId -> other
            other -> itemId
            else -> it
        }
    }
}
