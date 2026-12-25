// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.proximity

import androidx.annotation.StringRes
import app.nectarlink.android.R
import app.nectarlink.core.ProximityLevel
import app.nectarlink.core.ProximitySettings
import app.nectarlink.core.ProximityView

/*
 * What Settings shows for proximity awareness (#862), worked out without
 * Compose so the rules are tested on their own.
 */

/** All limits off, "In the same room": a PC the user never set. */
val PROXIMITY_OFF = ProximitySettings(
    notify = false,
    control = false,
    clipboard = false,
    level = ProximityLevel.ROOM,
    deskEnter = null,
)

/** Whether any of the three limits is on. */
val ProximitySettings.anyOn: Boolean get() = notify || control || clipboard

/** The level that applies: "At the desk" before it's measured counts as the room. */
val ProximitySettings.shownLevel: ProximityLevel
    get() = if (level == ProximityLevel.DESK && deskEnter == null) ProximityLevel.ROOM else level

/** What fills the status line's placeholder. */
enum class StatusArg { PC_NAME, UNTIL_TIME, NONE }

/** The status line: its text, and what goes in it. */
data class ProximityStatus(@StringRes val text: Int, val arg: StatusArg)

/** The status line for this phone's verdict on a PC. */
fun proximityStatus(view: ProximityView): ProximityStatus = when {
    view.reason == REASON_OVERRIDE && view.overrideUntilMs != null ->
        ProximityStatus(R.string.proximity_status_override, StatusArg.UNTIL_TIME)
    view.state == STATE_NEAR -> ProximityStatus(R.string.proximity_status_near, StatusArg.PC_NAME)
    view.state == STATE_UNKNOWN -> when (view.reason) {
        REASON_BT_OFF -> ProximityStatus(R.string.proximity_status_bt_off, StatusArg.NONE)
        REASON_NO_PERMISSION -> ProximityStatus(R.string.proximity_status_no_permission, StatusArg.NONE)
        REASON_PC_NO_BEACON -> ProximityStatus(R.string.proximity_status_pc_no_beacon, StatusArg.PC_NAME)
        // Can't tell counts as away.
        else -> ProximityStatus(R.string.proximity_status_away, StatusArg.PC_NAME)
    }
    else -> ProximityStatus(R.string.proximity_status_away, StatusArg.PC_NAME)
}

/** Whether "I'm at <PC>" is offered: while away or can't tell. */
fun offersImAt(view: ProximityView?): Boolean = view != null && view.state != STATE_NEAR

/** Whether "I'm at <PC>" is what counts as near now. */
fun counting(view: ProximityView?): Boolean = view?.reason == REASON_OVERRIDE && view.overrideUntilMs != null

/** Why only "On the same network" can be picked. */
enum class BluetoothBlock {
    /** Android 8 to 11 scan only with location, which NectarLink never asks for. */
    OLD_ANDROID,
    UPDATE_PC,

    /** The PC says it has no Bluetooth. */
    PC_NO_BLUETOOTH,

    /** Nearby devices isn't allowed (a button asks). */
    NO_PERMISSION,
}

/** Which levels can be picked, and why the Bluetooth ones can't. */
data class LevelChoices(val room: Boolean, val desk: Boolean, val block: BluetoothBlock?) {
    /** "On the same network" needs nothing. */
    val network: Boolean get() = true

    // A saved Bluetooth limit must never silently become a network limit.
    fun needsNetworkChoice(settings: ProximitySettings): Boolean =
        block == BluetoothBlock.UPDATE_PC && !settings.anyOn && settings.level != ProximityLevel.NETWORK
}

/**
 * Which levels can be picked: the Bluetooth ones need Android 12, Nearby
 * devices allowed and a PC with Bluetooth ([pcBeacon], as the PC last said),
 * and "At the desk" a measurement too.
 */
fun levelChoices(sdk: Int, scanAllowed: Boolean, pcBeacon: String?, deskMeasured: Boolean, pcSupportsProximity: Boolean = true): LevelChoices {
    val block = when {
        !pcSupportsProximity -> BluetoothBlock.UPDATE_PC
        sdk < ProximityScanPlanner.ANDROID_12 -> BluetoothBlock.OLD_ANDROID
        pcBeacon == BEACON_NO_ADAPTER -> BluetoothBlock.PC_NO_BLUETOOTH
        !scanAllowed -> BluetoothBlock.NO_PERMISSION
        else -> null
    }
    return LevelChoices(room = block == null, desk = block == null && deskMeasured, block = block)
}

/**
 * The level to store when a limit is turned on: where Bluetooth can never
 * check (an older Android, a PC without Bluetooth), the same network. A
 * missing permission keeps the level; Settings asks for it.
 */
fun levelTurningOn(current: ProximityLevel, choices: LevelChoices): ProximityLevel = when (choices.block) {
    BluetoothBlock.OLD_ANDROID, BluetoothBlock.PC_NO_BLUETOOTH -> ProximityLevel.NETWORK
    else -> current
}

/** The reason under "How near" when the Bluetooth levels are greyed. */
@StringRes
fun blockText(block: BluetoothBlock): Int = when (block) {
    BluetoothBlock.UPDATE_PC -> R.string.proximity_level_update_pc
    BluetoothBlock.OLD_ANDROID -> R.string.proximity_level_old_android
    BluetoothBlock.PC_NO_BLUETOOTH -> R.string.proximity_level_pc_no_bluetooth
    BluetoothBlock.NO_PERMISSION -> R.string.proximity_level_no_permission
}

/** The "Allow once?" question for what a PC asked for (`what` from the core), or null for one this app doesn't know. */
@StringRes
fun allowOnceText(what: String): Int? = when (what) {
    "mirror", "app_window", "sound" -> R.string.proximity_ask_mirror
    "camera" -> R.string.proximity_ask_camera
    "microphone" -> R.string.proximity_ask_microphone
    "storage" -> R.string.proximity_ask_storage
    "photos" -> R.string.proximity_ask_photos
    "photo_delete" -> R.string.proximity_ask_photo_delete
    "phone_toggle" -> R.string.proximity_ask_phone_toggle
    "texts" -> R.string.proximity_ask_texts
    "dial" -> R.string.proximity_ask_dial
    else -> null
}

// The core's words (docs/protocol/proximity.md).
const val STATE_NEAR = "near"
const val STATE_UNKNOWN = "unknown"
const val REASON_OVERRIDE = "override"
const val REASON_BT_OFF = "bt_off"
const val REASON_NO_PERMISSION = "no_permission"
const val REASON_PC_NO_BEACON = "pc_no_beacon"
const val BEACON_NO_ADAPTER = "no_adapter"
