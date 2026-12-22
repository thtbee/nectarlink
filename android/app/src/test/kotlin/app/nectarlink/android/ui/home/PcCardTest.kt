// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import app.nectarlink.android.core.Device
import app.nectarlink.android.core.WakeState
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Feature
import app.nectarlink.core.FeatureStatus
import app.nectarlink.core.Link
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The PC's card and its tiles: what comes first, what works, and how they line up. */
class PcCardTest {
    private val away = Device(id = "pc", name = "Desk", kind = DeviceKind.DESKTOP, os = "windows", model = null, pairedAt = 1, link = Link.Offline(null))
    private val here = away.copy(link = Link.Online(relayed = false, usb = false, rttMs = 8u))
    private val all = listOf(HomeCardItemIds.REMOTE, HomeCardItemIds.SEND_FILES)

    @Test
    fun theFirstButtonIsWhatHelpsNow() {
        assertEquals(HeroMain.CONTROL, heroMain(here, all))
        assertEquals(HeroMain.WAKE, heroMain(away.copy(canWake = true), all))
        assertEquals(HeroMain.WAKING, heroMain(away.copy(canWake = true, wakeState = WakeState.Waking), all))
        assertEquals(HeroMain.RECONNECT, heroMain(away.copy(canWake = true, reconnect = false), all))
        // Without Control PC on the card nothing takes its place, but the way back still shows.
        assertNull(heroMain(here, listOf(HomeCardItemIds.SEND_FILES)))
        assertEquals(HeroMain.WAKE, heroMain(away.copy(canWake = true), listOf(HomeCardItemIds.SEND_FILES)))
    }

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
    fun noTileIsLeftAloneInTheLastRow() {
        assertEquals(4, tileColumns(4, 328f, 1f))
        assertEquals(3, tileColumns(5, 328f, 1f))
        assertEquals(3, tileColumns(3, 328f, 1f))
        // Large text: fewer in a row, never fewer than two.
        assertEquals(2, tileColumns(4, 328f, 2f))
        assertEquals(2, tileColumns(1, 328f, 1f))
        assertEquals(6, tileColumns(6, 700f, 1f))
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
