// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The phone's desktop in a window: who is offered it, and what is said when it doesn't come up. */
class DesktopDisplayTest {
    /** An Android that has windows, or one that leaves apps full screen whatever it's told. */
    private class Pretend(private val hasWindows: Boolean, private val refuses: Boolean = false) : DesktopDisplay.Windows {
        val modes = mutableMapOf<Int, Int>()
        override fun mode(display: Int): Int = if (hasWindows) modes[display] ?: 1 else 1
        override fun setMode(display: Int, mode: Int) {
            if (refuses) throw SecurityException("not you")
            modes[display] = mode
        }
    }

    @Test
    fun a_phone_is_offered_by_what_it_says_of_itself() {
        val pixel = DesktopMode.Phone(sdk = 36, freeform = true, android = true, samsung = false)
        assertTrue(DesktopMode.offered(pixel))
        assertFalse("no windows", DesktopMode.offered(pixel.copy(freeform = false)))
        assertFalse("no desktop mode", DesktopMode.offered(pixel.copy(android = false)))
        assertFalse("an older Android", DesktopMode.offered(pixel.copy(sdk = 35)))
        val galaxy = DesktopMode.Phone(sdk = 36, freeform = false, android = false, samsung = true)
        assertTrue(DesktopMode.offered(galaxy))
        assertFalse(DesktopMode.offered(galaxy.copy(sdk = 35)))
    }

    @Test
    fun it_needs_the_helper_and_a_mouse() {
        val phone = DesktopMode.Phone(sdk = 36, freeform = true, android = true, samsung = false)
        assertTrue(HelperOffers.desktop(connected = true, mouse = true, phone))
        assertFalse(HelperOffers.desktop(connected = false, mouse = true, phone))
        assertFalse(HelperOffers.desktop(connected = true, mouse = false, phone))
    }

    @Test
    fun only_its_own_display_gets_windows_and_that_is_taken_back() {
        val android = Pretend(hasWindows = true)
        val desktop = DesktopDisplay(android)
        assertNull(desktop.useWindows(7))
        assertEquals(mapOf(7 to DesktopDisplay.FREEFORM), android.modes)
        desktop.forget(7)
        assertEquals(mapOf(7 to DesktopDisplay.UNDEFINED), android.modes)
    }

    @Test
    fun a_phone_without_windows_says_so() {
        assertEquals(DesktopMode.NO_WINDOWS, DesktopDisplay(Pretend(hasWindows = false)).useWindows(7))
        assertEquals(DesktopMode.NO_WINDOWS, DesktopDisplay(Pretend(hasWindows = true, refuses = true)).useWindows(7))
    }

    @Test
    fun a_display_that_stays_empty_says_so_and_no_other_does() {
        val desktop = DesktopDisplay(Pretend(hasWindows = true))
        fun await(goesOn: () -> Boolean = { true }, shown: () -> Int?) = desktop.awaitHome(waitMs = 5, stepMs = 1, goesOn, shown)
        assertEquals(DesktopMode.NO_HOME, await { 0 })
        var looks = 0
        assertNull("it came up late", await { if (++looks < 3) 0 else 1 })
        assertNull("Android can't tell", await { null })
        assertNull("closed meanwhile", await(goesOn = { false }) { 0 })
    }

    @Test
    fun its_display_has_the_phones_bars_and_never_turns() {
        val flags = AppDisplay.desktopFlags(sdk = 36)
        assertNotEquals(0, flags and AppDisplay.SHOW_SYSTEM_DECORATIONS)
        // Android leaves the bars off a display it doesn't trust.
        assertNotEquals(0, flags and AppDisplay.TRUSTED)
        assertNotEquals(0, flags and AppDisplay.PUBLIC)
        assertNotEquals(0, flags and AppDisplay.OWN_CONTENT_ONLY)
        assertEquals(0, flags and AppDisplay.ROTATES_WITH_CONTENT)
        assertEquals(0, AppDisplay.displayFlags(sdk = 36, public = true, virtualDevice = false) and AppDisplay.SHOW_SYSTEM_DECORATIONS)
    }

    @Test
    fun it_starts_wide_at_a_monitors_density() {
        assertEquals(Triple(1600, 1008, 160), DesktopMode.firstSize(1920))
        val (width, height, dpi) = DesktopMode.firstSize(1280)
        assertEquals(1280, width)
        assertEquals(800, height)
        assertEquals("as much room as on the bigger one", 128, dpi)
    }

    /** The PC goes by these words (`mirror_bodies.rs`). */
    @Test
    fun the_names_the_pc_knows() {
        assertEquals("app.nectarlink.desktop", DesktopMode.APP)
        assertEquals(
            listOf("desktop_no_windows", "desktop_no_home", "desktop_no_display", "desktop_locked", "desktop_closed"),
            listOf(DesktopMode.NO_WINDOWS, DesktopMode.NO_HOME, DesktopMode.NO_DISPLAY, DesktopMode.LOCKED, DesktopMode.CLOSED),
        )
    }
}
