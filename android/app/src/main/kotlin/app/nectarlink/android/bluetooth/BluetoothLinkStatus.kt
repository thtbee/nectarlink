// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.bluetooth

import androidx.annotation.StringRes
import app.nectarlink.android.R

/**
 * Where the Bluetooth link (#313) stands, in the one line Settings shows under its
 * switch: off, what's missing, waiting for the PC, or connected.
 */
enum class BluetoothLinkStatus(
    /** The fixed word the activity log gets, so a report shows what happened. */
    val logWord: String,
) {
    /** The switch is off. */
    OFF("off"),

    /** This phone has no Bluetooth. */
    NO_BLUETOOTH("no_adapter"),

    /** Android hasn't allowed Nearby devices yet. */
    NEEDS_PERMISSION("no_permission"),

    /** Bluetooth is off on the phone. */
    BLUETOOTH_OFF("bt_off"),

    /** No PC is paired with this phone in Android's Bluetooth settings. */
    NOT_PAIRED("not_paired"),

    /** Listening, and every PC is connected another way: the link is there when that drops. */
    READY("ready"),

    /** Listening, and a PC isn't connected: it can reach the phone over Bluetooth. */
    WAITING("waiting"),

    /** A PC is connected over Bluetooth. */
    CONNECTED("connected"),
}

/** The button under the status line that fixes what's missing. */
enum class BluetoothLinkFix {
    NONE,

    /** Ask for the Nearby devices permission. */
    ALLOW,

    /** Ask Android to turn Bluetooth on. */
    TURN_ON,

    /** Open Android's Bluetooth settings to pair with the PC. */
    PAIR,
}

/** What the phone knows that decides the link's status. */
data class BluetoothLinkFacts(
    /** The Bluetooth link switch. */
    val enabled: Boolean,
    /** This phone has a Bluetooth adapter. */
    val hasAdapter: Boolean,
    /** Nearby devices is allowed (always true before Android 12). */
    val permitted: Boolean,
    /** Bluetooth is on. */
    val adapterOn: Boolean,
    /** A computer is paired in Android's Bluetooth settings. Only known with [permitted]. */
    val pcPaired: Boolean,
    /** A NectarLink PC is connected over Bluetooth now. */
    val connectedOverBluetooth: Boolean,
    /** A NectarLink PC isn't connected at all now. */
    val pcOffline: Boolean,
)

/** Pure mapping from [BluetoothLinkFacts] to what Settings shows, so it can be tested. */
object BluetoothLinkStatusLogic {
    fun status(facts: BluetoothLinkFacts): BluetoothLinkStatus = when {
        !facts.enabled -> BluetoothLinkStatus.OFF
        !facts.hasAdapter -> BluetoothLinkStatus.NO_BLUETOOTH
        !facts.permitted -> BluetoothLinkStatus.NEEDS_PERMISSION
        !facts.adapterOn -> BluetoothLinkStatus.BLUETOOTH_OFF
        facts.connectedOverBluetooth -> BluetoothLinkStatus.CONNECTED
        !facts.pcPaired -> BluetoothLinkStatus.NOT_PAIRED
        facts.pcOffline -> BluetoothLinkStatus.WAITING
        else -> BluetoothLinkStatus.READY
    }

    fun fix(status: BluetoothLinkStatus): BluetoothLinkFix = when (status) {
        BluetoothLinkStatus.NEEDS_PERMISSION -> BluetoothLinkFix.ALLOW
        BluetoothLinkStatus.BLUETOOTH_OFF -> BluetoothLinkFix.TURN_ON
        BluetoothLinkStatus.NOT_PAIRED -> BluetoothLinkFix.PAIR
        BluetoothLinkStatus.OFF,
        BluetoothLinkStatus.NO_BLUETOOTH,
        BluetoothLinkStatus.READY,
        BluetoothLinkStatus.WAITING,
        BluetoothLinkStatus.CONNECTED,
        -> BluetoothLinkFix.NONE
    }

    /** The status line, or null when the switch is off (its hint says enough). */
    @StringRes
    fun text(status: BluetoothLinkStatus): Int? = when (status) {
        BluetoothLinkStatus.OFF -> null
        BluetoothLinkStatus.NO_BLUETOOTH -> R.string.bt_link_status_no_bluetooth
        BluetoothLinkStatus.NEEDS_PERMISSION -> R.string.bt_link_status_needs_permission
        BluetoothLinkStatus.BLUETOOTH_OFF -> R.string.bt_link_status_bluetooth_off
        BluetoothLinkStatus.NOT_PAIRED -> R.string.bt_link_status_not_paired
        BluetoothLinkStatus.READY -> R.string.bt_link_status_ready
        BluetoothLinkStatus.WAITING -> R.string.bt_link_status_waiting
        BluetoothLinkStatus.CONNECTED -> R.string.bt_link_status_connected
    }

    /** Whether the status line reads as something to fix (the warning colour and glyph). */
    fun needsAction(status: BluetoothLinkStatus): Boolean =
        fix(status) != BluetoothLinkFix.NONE || status == BluetoothLinkStatus.NO_BLUETOOTH

    @StringRes
    fun fixLabel(fix: BluetoothLinkFix): Int? = when (fix) {
        BluetoothLinkFix.NONE -> null
        BluetoothLinkFix.ALLOW -> R.string.action_allow
        BluetoothLinkFix.TURN_ON -> R.string.bt_link_fix_turn_on
        BluetoothLinkFix.PAIR -> R.string.bt_link_fix_pair
    }
}

/**
 * How long the phone waits before listening again after Bluetooth refused it: a few
 * seconds at first, then longer, so a link is back quickly after Bluetooth turns on.
 */
object BluetoothLinkRetry {
    private val SCHEDULE_MS = longArrayOf(3_000, 5_000, 10_000, 20_000, 30_000, 60_000)

    /** The wait after [failures] tries in a row that didn't work (1 for the first). */
    fun waitMs(failures: Int): Long = SCHEDULE_MS[(failures - 1).coerceIn(0, SCHEDULE_MS.size - 1)]
}
