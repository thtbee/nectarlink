// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import app.nectarlink.android.R
import app.nectarlink.android.core.ReconnectPolicy
import org.junit.Assert.assertEquals
import org.junit.Test

class GiveUpLabelTest {
    @Test
    fun eachChoiceHasItsOwnLabelAndNeverStopComesLast() {
        // Labels follow the value, not the position, so reordering can't mislabel one (#1176).
        assertEquals(
            listOf(
                R.string.reconnect_give_up_15_min,
                R.string.reconnect_give_up_1_hour,
                R.string.reconnect_give_up_4_hours,
                R.string.reconnect_give_up_never_stop,
            ),
            ReconnectPolicy.GIVE_UP_CHOICES.map(::giveUpLabel),
        )
    }
}
