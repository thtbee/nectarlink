// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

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
}
