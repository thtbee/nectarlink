// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.widget

import app.nectarlink.android.core.Device
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Feature
import app.nectarlink.core.FeatureStatus
import app.nectarlink.core.Link
import org.junit.Assert.assertEquals
import org.junit.Test

/** The Power menu of the home-screen widgets (#1849): what it offers, and what it asks about first. */
class PowerChoicesTest {
    private fun pc(vararg can: String) = Device(
        id = "pc",
        name = "Desk",
        kind = DeviceKind.DESKTOP,
        os = "windows",
        model = null,
        pairedAt = 1,
        link = Link.Online(relayed = false, usb = false, rttMs = 8u),
        features = can.map { Feature(it, FeatureStatus.Available) },
    )

    @Test
    fun restartIsThereWhereThePcCanRestart() {
        assertEquals(
            listOf(PowerChoice.LOCK, PowerChoice.SLEEP, PowerChoice.HIBERNATE, PowerChoice.RESTART, PowerChoice.SHUTDOWN),
            powerChoices(pc("device.pc_hibernate", "device.pc_restart", "device.pc_shutdown")),
        )
        // A PC with an app from before it could.
        assertEquals(
            listOf(PowerChoice.LOCK, PowerChoice.SLEEP, PowerChoice.SHUTDOWN),
            powerChoices(pc("device.pc_shutdown")),
        )
    }

    @Test
    fun whatClosesAppsAsksFirst() {
        assertEquals(listOf(PowerChoice.RESTART, PowerChoice.SHUTDOWN), PowerChoice.entries.filter { it.asks })
    }
}
