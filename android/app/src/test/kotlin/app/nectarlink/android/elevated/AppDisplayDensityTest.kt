// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AppDisplayDensityTest {
    @Test
    fun anAppWindowsOwnDisplayTakesTheDensity() {
        assertTrue(AppDisplay.mayForceDensity(fullScreen = false, display = 7))
    }

    @Test
    fun neverThePhonesOwnScreen() {
        // #660: a zoom change during a full screen mirror would have run `wm density -d 0`.
        assertFalse(AppDisplay.mayForceDensity(fullScreen = true, display = 0))
        assertFalse(AppDisplay.mayForceDensity(fullScreen = false, display = 0))
        assertFalse(AppDisplay.mayForceDensity(fullScreen = true, display = 7))
    }

    @Test
    fun notBeforeTheDisplayIsMade() {
        assertFalse(AppDisplay.mayForceDensity(fullScreen = false, display = -1))
    }

    @Test
    fun aWindowThatNeverZoomedLeavesTheDensityAlone() {
        // #1421: every window's end reset the density, and on an LG G8X that
        // changed the phone's own screen each time.
        assertFalse(AppDisplay.resetDensityAtEnd(forced = false, density = 420, dpi = 420))
        assertFalse(AppDisplay.resetDensityAtEnd(forced = false, density = null, dpi = 420))
    }

    @Test
    fun aWindowThatZoomedTakesItOff() {
        assertTrue(AppDisplay.resetDensityAtEnd(forced = true, density = 320, dpi = 320))
        assertTrue(AppDisplay.resetDensityAtEnd(forced = true, density = null, dpi = 320))
    }

    @Test
    fun aDensityLeftByAnEarlierWindowIsTakenOff() {
        assertTrue(AppDisplay.resetDensityAtEnd(forced = false, density = 280, dpi = 420))
    }

    @Test
    fun sizeResizeForcesDensityOnlyWhenDensityChanges() {
        assertTrue(AppDisplay.shouldForceDensityOnResize(previousDpi = 352, nextDpi = 240))
        assertFalse(AppDisplay.shouldForceDensityOnResize(previousDpi = 240, nextDpi = 240))
    }

    @Test
    fun encoderShrinkScalesDensityProportionally() {
        assertEquals(240, AppDisplay.encoderScaledDpi(1800, 1200, 1800, 1200, 240))
        assertEquals(216, AppDisplay.encoderScaledDpi(1920, 1200, 1728, 1088, 240))
        assertEquals(72, AppDisplay.encoderScaledDpi(1920, 1200, 640, 400, 100))
    }
}
