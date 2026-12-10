// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

import app.nectarlink.android.elevated.ScreenDark.Way
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ScreenDarkTest {
    @Test
    fun aMirroredScreenNeverHasItsWholeDisplayTurnedOff() {
        // #1314: on ColorOS 16 the panel path failed and requestDisplayPower froze the mirror (#683).
        for (sdk in listOf(35, 36, 37)) {
            assertEquals(listOf(Way.PANEL, Way.BACKLIGHT, Way.DIM), ScreenDark.offWays(sdk, root = true, shown = true))
            assertEquals(listOf(Way.PANEL, Way.DIM), ScreenDark.offWays(sdk, root = false, shown = true))
        }
    }

    @Test
    fun appWindowsAloneMayHaveTheDisplayTurnedOffFromAndroid15() {
        assertEquals(
            listOf(Way.PANEL, Way.DISPLAY, Way.BACKLIGHT, Way.DIM),
            ScreenDark.offWays(35, root = true, shown = false),
        )
        assertEquals(listOf(Way.PANEL, Way.DISPLAY, Way.DIM), ScreenDark.offWays(36, root = false, shown = false))
    }

    @Test
    fun beforeAndroid15ThereIsNoDisplayToTurnOff() {
        assertEquals(listOf(Way.PANEL, Way.BACKLIGHT, Way.DIM), ScreenDark.offWays(34, root = true, shown = false))
        assertEquals(listOf(Way.PANEL, Way.DIM), ScreenDark.offWays(30, root = false, shown = false))
        assertEquals(listOf(Way.PANEL, Way.DIM), ScreenDark.offWays(26, root = false, shown = true))
    }

    @Test
    fun onlyARootHelperTouchesTheBacklight() {
        for (sdk in 26..37) {
            for (shown in listOf(true, false)) {
                assertFalse(Way.BACKLIGHT in ScreenDark.offWays(sdk, root = false, shown = shown))
                assertTrue(Way.BACKLIGHT in ScreenDark.offWays(sdk, root = true, shown = shown))
            }
        }
    }

    @Test
    fun thePanelIsAlwaysFirstAndDimmingAlwaysLast() {
        for (sdk in 26..37) {
            for (root in listOf(true, false)) {
                for (shown in listOf(true, false)) {
                    val ways = ScreenDark.offWays(sdk, root, shown)
                    assertEquals(Way.PANEL, ways.first())
                    assertEquals(Way.DIM, ways.last())
                    // The backlight comes before dimming, which ColorOS ignores.
                    if (root) assertTrue(ways.indexOf(Way.BACKLIGHT) < ways.indexOf(Way.DIM))
                }
            }
        }
    }

    @Test
    fun theScreenIsShownUnlessOnlyAppWindowsAreOpen() {
        // Nothing open yet: the app turns the screen off just before it opens the
        // helper's mirror, and a screen capture runs in the app.
        assertTrue(ScreenDark.screenShown(windows = 0, screenMirrors = 0))
        assertTrue(ScreenDark.screenShown(windows = 1, screenMirrors = 1))
        assertTrue(ScreenDark.screenShown(windows = 3, screenMirrors = 1))
        assertFalse(ScreenDark.screenShown(windows = 1, screenMirrors = 0))
        assertFalse(ScreenDark.screenShown(windows = 4, screenMirrors = 0))
    }

    @Test
    fun aDisplayTurnedOffForAppWindowsGivesWayOnceTheScreenIsMirrored() {
        assertTrue(ScreenDark.keeps(Way.DISPLAY, shown = false))
        assertFalse(ScreenDark.keeps(Way.DISPLAY, shown = true))
    }

    @Test
    fun aPanelOrBacklightOffStaysThatWayAndDimmingIsTriedAgain() {
        for (shown in listOf(true, false)) {
            assertTrue(ScreenDark.keeps(Way.PANEL, shown))
            assertTrue(ScreenDark.keeps(Way.BACKLIGHT, shown))
            assertFalse(ScreenDark.keeps(Way.DIM, shown))
        }
    }

    @Test
    fun theBacklightIsWatchedOnEveryReleaseAndThePanelFromAndroid16() {
        for (sdk in 26..37) assertTrue(ScreenDark.watched(Way.BACKLIGHT, sdk))
        assertFalse(ScreenDark.watched(Way.PANEL, 35))
        assertTrue(ScreenDark.watched(Way.PANEL, 36))
        assertFalse(ScreenDark.watched(Way.DISPLAY, 36))
        assertFalse(ScreenDark.watched(Way.DIM, 36))
        assertFalse(ScreenDark.watched(null, 36))
    }

    @Test
    fun aBacklightKeptOffIsDarkenedAgainAtEveryCheck() {
        // Adaptive brightness writes over it at any time (the report's node went 0 -> 1470 -> 1505).
        assertEquals(PanelPower.Step.TURN_OFF, ScreenDark.watch(Way.BACKLIGHT, true, true, now = 1_250, lastOff = 1_000))
        assertEquals(PanelPower.Step.TURN_OFF, ScreenDark.watch(Way.BACKLIGHT, false, false, now = 1_250, lastOff = 1_000))
        // The panel keeps its once-a-second rule.
        assertEquals(PanelPower.Step.WAIT, ScreenDark.watch(Way.PANEL, true, true, now = 1_250, lastOff = 1_000))
        assertEquals(PanelPower.Step.TURN_OFF, ScreenDark.watch(Way.PANEL, true, true, now = 2_000, lastOff = 1_000))
    }

    @Test
    fun aBacklightIsLetGoWhenThePhoneIsPutToSleep() {
        assertEquals(PanelPower.Step.LET_GO, ScreenDark.watch(Way.BACKLIGHT, false, true, now = 1_250, lastOff = 1_000))
        assertEquals(PanelPower.Step.LET_GO, ScreenDark.watch(Way.PANEL, false, true, now = 1_250, lastOff = 1_000))
    }

    @Test
    fun aBacklightStaysDarkWhereThePhoneCantSayItsAwake() {
        // Letting go would light it up at once; screen on still puts it back.
        assertEquals(PanelPower.Step.TURN_OFF, ScreenDark.watch(Way.BACKLIGHT, null, false, now = 1_250, lastOff = 1_000))
        assertEquals(PanelPower.Step.LET_GO, ScreenDark.watch(Way.PANEL, null, false, now = 1_250, lastOff = 1_000))
    }
}
