// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.desk

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.setValue

/**
 * What Desk clock keeps while the Deck or the remote it opened is over it
 * (#1356), so Back finds the clock as it was: day or night picked by hand,
 * and what the light sensor last said, so a dark room doesn't light up for
 * the moments the sensor takes to settle again.
 */
@Stable
class DeskSession(
    nightByHand: Boolean? = null,
    roomDark: Boolean = false,
    sensorOn: Boolean? = null,
    page: DeskPage = DeskPage.Clock,
) {
    /** Night or day picked from the tray; null follows the sensor. */
    var nightByHand by mutableStateOf(nightByHand)

    /** Whether the room was dark when the sensor last settled. */
    var roomDark by mutableStateOf(roomDark)
        private set

    /** The Desk pager page currently shown; preserved across rotation and full-screen overlays. */
    var page by mutableStateOf(page)

    /** Whether "Dim in the dark" was on when last seen; null before the clock first showed. */
    private var sensorOn: Boolean? = sensorOn

    /**
     * Notes what the sensor says now. A change in the room, or "Dim in the dark"
     * turned on or off, hands night back to the sensor; coming back to the clock
     * with the same reading keeps what was picked by hand.
     */
    fun sensor(roomDark: Boolean, autoNight: Boolean) {
        val seen = sensorOn
        if (seen != null && (roomDark != this.roomDark || autoNight != seen)) nightByHand = null
        this.roomDark = roomDark
        sensorOn = autoNight
    }

    companion object {
        private fun code(value: Boolean?): Int = when (value) {
            null -> -1
            false -> 0
            true -> 1
        }

        private fun flag(code: Int): Boolean? = when (code) {
            0 -> false
            1 -> true
            else -> null
        }

        /** Keeps it across a rotation or the app being put away. */
        val Saver: Saver<DeskSession, Any> = listSaver(
            save = { listOf(code(it.nightByHand), code(it.roomDark), code(it.sensorOn), it.page.ordinal) },
            restore = {
                DeskSession(
                    nightByHand = flag(it[0]),
                    roomDark = flag(it[1]) == true,
                    sensorOn = flag(it[2]),
                    page = it.getOrNull(3)?.let { idx -> DeskPage.entries.getOrNull(idx) } ?: DeskPage.Clock,
                )
            },
        )
    }
}
