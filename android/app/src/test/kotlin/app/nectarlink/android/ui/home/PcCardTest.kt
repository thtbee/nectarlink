// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import app.nectarlink.android.R
import app.nectarlink.android.core.Device
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Feature
import app.nectarlink.core.FeatureStatus
import app.nectarlink.core.Link
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** A PC's cards: which actions work, how they line up, and the volume and transfer numbers on them. */
class PcCardTest {
    private val away = Device(id = "pc", name = "Desk", kind = DeviceKind.DESKTOP, os = "windows", model = null, pairedAt = 1, link = Link.Offline(null))
    private val here = away.copy(link = Link.Online(relayed = false, usb = false, rttMs = 8u))

    @Test
    fun whatCanWaitWorksWhileThePcIsAway() {
        for (id in listOf(HomeCardItemIds.SEND_FILES, HomeCardItemIds.SEND_FOLDER, HomeCardItemIds.SEND_CLIPBOARD, HomeCardItemIds.DESK, HomeCardItemIds.CHAT)) {
            assertTrue(id, pcActionEnabled(away, id))
        }
        for (id in listOf(HomeCardItemIds.REMOTE, HomeCardItemIds.DECK, HomeCardItemIds.WEBCAM, HomeCardItemIds.RING, HomeCardItemIds.LOCK)) {
            assertFalse(id, pcActionEnabled(away, id))
            assertTrue(id, pcActionEnabled(here, id))
        }
        // Connected, sending goes by what the PC takes.
        assertFalse(pcActionEnabled(here, HomeCardItemIds.SEND_FILES))
        val takesFiles = here.copy(features = listOf(Feature("files.send", FeatureStatus.Available)))
        assertTrue(pcActionEnabled(takesFiles, HomeCardItemIds.SEND_FILES))
    }

    @Test
    fun largeTextGivesEachButtonARowOfItsOwn() {
        assertEquals(2, tileColumns(1f))
        assertEquals(2, tileColumns(1.3f))
        assertEquals(1, tileColumns(1.5f))
        assertEquals(1, tileColumns(2f))
    }

    @Test
    fun aCardWithNothingToShowSaysWhy() {
        assertEquals(R.string.home_when_connected, nothingToShow(away, offered = false))
        // Connected, but it hasn't said yet what it can do.
        assertEquals(R.string.home_when_connected, nothingToShow(here, offered = false))
        val said = here.copy(features = listOf(Feature("files.send", FeatureStatus.Available)))
        assertEquals(R.string.error_unsupported, nothingToShow(said, offered = false))
        assertEquals(R.string.home_when_connected, nothingToShow(said, offered = true))
    }

    @Test
    fun theVolumeStaysWhereItWasLeftUntilThePcSaysSo() {
        val volume = PcVolumeState()
        assertEquals(30f, volume.shown(30))
        assertEquals(41, volume.drag(40.6f))
        // The same step isn't sent again.
        assertNull(volume.drag(41.2f))
        assertEquals(60, volume.drag(60f))
        assertEquals(60, volume.release())
        // The PC still reports the old level: the slider doesn't fall back.
        volume.reported(30)
        assertEquals(60f, volume.shown(30))
        volume.reported(60)
        assertNull(volume.released)
        assertEquals(25f, volume.shown(25))
    }

    @Test
    fun timeLeftGoesByThePaceSinceItWasFirstSeen() {
        var now = 1_000L
        val pace = TransferPace { now }
        assertNull(pace.left(1_000, 11_000))
        now += 1_000
        assertNull("too early to say", pace.left(2_000, 11_000))
        now += 1_000
        // 2,000 bytes in 2 s: the 8,000 left take 8 s.
        assertEquals(8L, pace.left(3_000, 11_000))
        // No size, or nothing moving: no guess.
        assertNull(pace.left(3_000, 0))
        // It started over: measured anew.
        assertNull(pace.left(500, 11_000))
    }
}
