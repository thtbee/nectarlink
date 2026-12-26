// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class UninstallAsksTest {
    private var clock = 1_000L
    private val asks = UninstallAsks { clock }

    @Test
    fun an_ask_lasts_as_long_as_the_pc_waits() {
        asks.ask("com.example.app", forMs = 18_000)
        clock += 17_999
        assertTrue(asks.stillWanted("com.example.app"))
        clock += 1
        // The PC has said it wasn't uninstalled: the notification no longer opens the dialog.
        assertFalse(asks.stillWanted("com.example.app"))
    }

    @Test
    fun done_or_never_asked_is_not_wanted() {
        assertFalse(asks.stillWanted("com.example.app"))
        asks.ask("com.example.app", forMs = 18_000)
        asks.done("com.example.app")
        assertFalse(asks.stillWanted("com.example.app"))
    }
}
