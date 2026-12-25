// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class WindowDensityTest {
    /** A window manager with the phone's screen at [phone]; [rom] decides what a density change does. */
    private class FakeWindowManager(
        var phone: PhoneScreen?,
        val rom: FakeWindowManager.(display: Int, dpi: Int?) -> Unit = { display, dpi -> displays[display] = dpi },
    ) : WindowDensity.Backend {
        val displays = mutableMapOf<Int, Int?>()
        val calls = mutableListOf<String>()
        val logs = mutableListOf<String>()
        /** A change the ROM makes to the phone's screen only after a moment. */
        var late: PhoneScreen? = null

        override fun phoneScreen(): PhoneScreen? = phone
        override fun densityOf(display: Int): Int? = displays[display]

        override fun setDensity(display: Int, dpi: Int?): Boolean {
            calls += "density $display ${dpi ?: "reset"}"
            if (display == 0) {
                phone = phone!!.copy(overrideDensity = dpi)
            } else {
                rom(display, dpi)
            }
            return true
        }

        override fun setSize(display: Int, size: Pair<Int, Int>?): Boolean {
            calls += "size $display ${size?.let { "${it.first}x${it.second}" } ?: "reset"}"
            if (display == 0) phone = phone!!.copy(overrideSize = size)
            return true
        }

        override fun settle() {
            late?.let { phone = it }
            late = null
        }

        override fun log(message: String) {
            logs += message
        }
    }

    private val unforced = PhoneScreen(420, null, 1080 to 2340, null)
    private val ownSize = PhoneScreen(420, 480, 1080 to 2340, null)

    /** An LG G8X as #1421 tells it: a change to a window's display lands on the phone's own screen. */
    private val toPhone: FakeWindowManager.(Int, Int?) -> Unit = { _, dpi -> phone = phone!!.copy(overrideDensity = dpi) }

    @Test
    fun parsesWhatWmPrints() {
        val screen = PhoneScreen.parse(
            "Physical density: 420\nOverride density: 480\n",
            "Physical size: 1080x2340\nOverride size: 900x1950\n",
        )
        assertEquals(PhoneScreen(420, 480, 1080 to 2340, 900 to 1950), screen)
    }

    @Test
    fun parsesAScreenThatIsNotForced() {
        assertEquals(unforced, PhoneScreen.parse("Physical density: 420\r\n", "Physical size: 1080x2340\r\n"))
    }

    @Test
    fun anythingElseIsUnreadable() {
        assertNull(PhoneScreen.parse("", "Physical size: 1080x2340"))
        assertNull(PhoneScreen.parse("Physical density: 420", "Remote exception: android.os.DeadObjectException"))
        assertNull(PhoneScreen.parse("Physical density: lots", "Physical size: 1080x2340"))
        assertNull(PhoneScreen.parse("Physical density: 420", "Physical size: 1080by2340"))
    }

    @Test
    fun theWindowManagersNumbersReadLikeWm() {
        assertEquals(unforced, PhoneScreen.of(420, 420, 1080 to 2340, 1080 to 2340))
        assertEquals(PhoneScreen(420, 480, 1080 to 2340, 900 to 1950), PhoneScreen.of(420, 480, 1080 to 2340, 900 to 1950))
        // No such display: the window manager says -1 and 0x0.
        assertNull(PhoneScreen.of(-1, -1, 0 to 0, 0 to 0))
    }

    @Test
    fun restoresOnlyWhatChanged() {
        assertEquals(emptyList<PhoneScreen.Restore>(), unforced.restoreTo(unforced))
        assertEquals(listOf(PhoneScreen.Restore.Density(null)), ownSize.restoreTo(unforced))
        assertEquals(listOf(PhoneScreen.Restore.Density(480)), unforced.restoreTo(ownSize))
        assertEquals(
            listOf(PhoneScreen.Restore.Size(null)),
            unforced.copy(overrideSize = 900 to 1950).restoreTo(unforced),
        )
    }

    @Test
    fun aWindowsOwnDisplayTakesItAndThePhoneIsLeftAlone() {
        val wm = FakeWindowManager(unforced)
        val density = WindowDensity(wm)
        assertTrue(density.force(7, 320))
        assertTrue(density.force(7, null))
        assertEquals(listOf("density 7 320", "density 7 reset"), wm.calls)
        assertEquals(unforced, wm.phone)
        assertFalse(density.stopped)
        assertTrue(wm.logs.isEmpty())
    }

    @Test
    fun aChangeThatReachesThePhoneIsPutBackAndForcingStops() {
        // #1421, the reset as a window closes. The owner had chosen a display size of their own.
        val wm = FakeWindowManager(ownSize, toPhone)
        val density = WindowDensity(wm)
        assertFalse(density.force(7, null))
        assertEquals(ownSize, wm.phone)
        assertEquals(listOf("density 7 reset", "density 0 480"), wm.calls)
        assertTrue(density.stopped)
        assertEquals(1, wm.logs.size)

        // Nothing more for the rest of the helper's life, and nothing more said.
        assertFalse(density.force(8, 320))
        assertFalse(density.force(7, null))
        assertEquals(2, wm.calls.size)
        assertEquals(1, wm.logs.size)
    }

    @Test
    fun aPhoneThatWasNotForcedIsResetNotGuessedAt() {
        val wm = FakeWindowManager(unforced, toPhone)
        val density = WindowDensity(wm)
        assertFalse(density.force(7, 320))
        assertEquals(unforced, wm.phone)
        assertEquals(listOf("density 7 320", "density 0 reset"), wm.calls)
    }

    @Test
    fun aChangeTheRomMakesLateIsCaughtToo() {
        val wm = FakeWindowManager(unforced)
        wm.late = unforced.copy(overrideDensity = 320)
        val density = WindowDensity(wm)
        assertFalse(density.force(7, 320))
        assertEquals(unforced, wm.phone)
        assertTrue(density.stopped)
    }

    @Test
    fun aChangedSizeIsPutBack() {
        val wm = FakeWindowManager(unforced, { _, _ -> phone = phone!!.copy(overrideSize = 720 to 1560) })
        val density = WindowDensity(wm)
        assertFalse(density.force(7, 320))
        assertEquals(unforced, wm.phone)
        assertEquals(listOf("density 7 320", "size 0 reset"), wm.calls)
    }

    @Test
    fun aPhoneScreenThatGoesUnreadableIsPutBackWhole() {
        var reads = 0
        val wm = object : WindowDensity.Backend {
            val calls = mutableListOf<String>()
            override fun phoneScreen(): PhoneScreen? = if (reads++ == 0) ownSize else null
            override fun densityOf(display: Int): Int? = null
            override fun setDensity(display: Int, dpi: Int?): Boolean = calls.add("density $display ${dpi ?: "reset"}")
            override fun setSize(display: Int, size: Pair<Int, Int>?): Boolean = calls.add("size $display ${size ?: "reset"}")
            override fun settle() {}
            override fun log(message: String) {}
        }
        val density = WindowDensity(wm)
        assertFalse(density.force(7, 320))
        assertEquals(listOf("density 7 320", "density 0 480", "size 0 reset"), wm.calls)
        assertTrue(density.stopped)
    }

    @Test
    fun noDensityIsForcedWhenThePhonesScreenCannotBeRead() {
        val wm = FakeWindowManager(null)
        val density = WindowDensity(wm)
        assertFalse(density.force(7, 320))
        assertTrue(wm.calls.isEmpty())
        assertTrue(density.stopped)
        assertEquals(1, wm.logs.size)
    }

    @Test
    fun neverThePhonesOwnScreenOrADisplayNotMadeYet() {
        val wm = FakeWindowManager(unforced)
        val density = WindowDensity(wm)
        assertFalse(density.force(0, 320))
        assertFalse(density.force(-1, 320))
        assertNull(density.densityOf(0))
        assertTrue(wm.calls.isEmpty())
        assertFalse(density.stopped)
    }
}
