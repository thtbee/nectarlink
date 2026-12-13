// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

import app.nectarlink.android.elevated.ScreenDark.Way
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ScreenDarkTest {
    @Test
    fun aScreenLeftDarkByAKilledHelperIsLitByTheNextOne() {
        // #1424: the panel stayed off, or the brightness at 0, after the helper died.
        val record = ScreenDark.record("boot-1", Way.DIM, 128)
        assertEquals(ScreenDark.Leftover(Way.DIM, 128, sameBoot = true), ScreenDark.parseRecord(record, "boot-1"))
        assertEquals(ScreenDark.Leftover(Way.DIM, 128, sameBoot = false), ScreenDark.parseRecord(record, "boot-2"))
        assertEquals(
            ScreenDark.Leftover(Way.PANEL, null, sameBoot = true),
            ScreenDark.parseRecord(ScreenDark.record("boot-1", Way.PANEL, null), "boot-1"),
        )
        assertEquals(false, ScreenDark.parseRecord(record, null)?.sameBoot)
        assertNull(ScreenDark.parseRecord(null, "boot-1"))
        assertNull(ScreenDark.parseRecord("", "boot-1"))
        assertNull(ScreenDark.parseRecord("boot-1 SIDEWAYS 3", "boot-1"))
        assertNull(ScreenDark.parseRecord("boot-1 PANEL", "boot-1"))
        assertNull(ScreenDark.parseRecord("boot-1 PANEL x", "boot-1"))
    }

    @Test
    fun aLeftoverIsLitOnAnAwakePhoneAndItsBrightnessOnlyIfStillAt0() {
        val panel = ScreenDark.Leftover(Way.PANEL, null, sameBoot = true)
        // Awake: lit, and a panel still black afterwards is cycled (#1314).
        assertEquals(ScreenDark.Restore(light = true, brightness = null, litBefore = true), ScreenDark.restore(panel, awake = true, brightness = null))
        assertEquals(
            ScreenDark.Restore(true, null, true),
            ScreenDark.restore(ScreenDark.Leftover(Way.BACKLIGHT, null, true), awake = true, brightness = 90),
        )
        // Can't say: lit, but never a display cycled on a phone that may be asleep.
        assertEquals(ScreenDark.Restore(true, null, false), ScreenDark.restore(panel, awake = null, brightness = null))
        // Asleep: it lights by itself when it wakes.
        assertEquals(ScreenDark.Restore(false, null, false), ScreenDark.restore(panel, awake = false, brightness = null))
        // Another boot: the panel is fine; only a brightness left at 0 matters.
        assertEquals(
            ScreenDark.Restore(false, 128, false),
            ScreenDark.restore(ScreenDark.Leftover(Way.DIM, 128, sameBoot = false), awake = true, brightness = 0),
        )
        // A brightness the user changed since stays theirs, in this boot too.
        val dim = ScreenDark.Leftover(Way.DIM, 128, sameBoot = true)
        assertEquals(ScreenDark.Restore(true, null, false), ScreenDark.restore(dim, awake = true, brightness = 60))
        assertEquals(ScreenDark.Restore(true, 128, false), ScreenDark.restore(dim, awake = true, brightness = 0))
        assertEquals(ScreenDark.Restore(true, null, false), ScreenDark.restore(dim, awake = true, brightness = null))
    }

    @Test
    fun aPhoneThatSleptWhileDarkForThePcIsNoLongerHeldDark() {
        // #1424: its power button, or a cover, put it to sleep; it wakes lit and the PC follows.
        assertTrue(ScreenDark.sleptForPc(PanelPower.Step.LET_GO, interactive = false, asked = true))
        // Dark for app windows alone, a phone that can't say, or nothing let go: as before.
        assertFalse(ScreenDark.sleptForPc(PanelPower.Step.LET_GO, interactive = false, asked = false))
        assertFalse(ScreenDark.sleptForPc(PanelPower.Step.LET_GO, interactive = null, asked = true))
        assertFalse(ScreenDark.sleptForPc(PanelPower.Step.TURN_OFF, interactive = true, asked = true))
        assertFalse(ScreenDark.sleptForPc(PanelPower.Step.WAIT, interactive = false, asked = true))
    }

    @Test
    fun aMirroredScreenNeverHasItsWholeDisplayTurnedOff() {
        // #1314: on ColorOS 16 the panel path failed and requestDisplayPower froze the mirror (#683).
        for (sdk in listOf(35, 36, 37)) {
            assertEquals(listOf(Way.PANEL, Way.BACKLIGHT, Way.DIM), ScreenDark.offWays(sdk, backlight = true, shown = true))
            assertEquals(listOf(Way.PANEL, Way.DIM), ScreenDark.offWays(sdk, backlight = false, shown = true))
        }
    }

    @Test
    fun appWindowsAloneMayHaveTheDisplayTurnedOffFromAndroid15() {
        assertEquals(
            listOf(Way.PANEL, Way.DISPLAY, Way.BACKLIGHT, Way.DIM),
            ScreenDark.offWays(35, backlight = true, shown = false),
        )
        assertEquals(listOf(Way.PANEL, Way.DISPLAY, Way.DIM), ScreenDark.offWays(36, backlight = false, shown = false))
    }

    @Test
    fun beforeAndroid15ThereIsNoDisplayToTurnOff() {
        assertEquals(listOf(Way.PANEL, Way.BACKLIGHT, Way.DIM), ScreenDark.offWays(34, backlight = true, shown = false))
        assertEquals(listOf(Way.PANEL, Way.DIM), ScreenDark.offWays(30, backlight = false, shown = false))
        assertEquals(listOf(Way.PANEL, Way.DIM), ScreenDark.offWays(26, backlight = false, shown = true))
    }

    @Test
    fun onlyAHelperThatMayWriteTheNodeTouchesTheBacklight() {
        for (sdk in 26..37) {
            for (shown in listOf(true, false)) {
                assertFalse(Way.BACKLIGHT in ScreenDark.offWays(sdk, backlight = false, shown = shown))
                assertTrue(Way.BACKLIGHT in ScreenDark.offWays(sdk, backlight = true, shown = shown))
            }
        }
    }

    @Test
    fun thePanelIsAlwaysFirstAndDimmingAlwaysLast() {
        for (sdk in 26..37) {
            for (backlight in listOf(true, false)) {
                for (shown in listOf(true, false)) {
                    val ways = ScreenDark.offWays(sdk, backlight, shown)
                    assertEquals(Way.PANEL, ways.first())
                    assertEquals(Way.DIM, ways.last())
                    // The backlight comes before dimming, which ColorOS ignores.
                    if (backlight) assertTrue(ways.indexOf(Way.BACKLIGHT) < ways.indexOf(Way.DIM))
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

    @Test
    fun aNudgeIsAlwaysAStepAwayFromTheBrightnessTheScreenHad() {
        // #1314: Android sends a brightness to the panel only when it changes, so
        // the screen's own brightness again would never reach a backlight left at 0.
        for (current in listOf(0f, 0.05f, 0.3f, 0.49f, 0.5f, 0.51f, 0.8f, 1f)) {
            val nudge = ScreenDark.nudge(current)
            assertTrue("nudge from $current is $nudge", kotlin.math.abs(nudge - current) >= 0.099f)
            assertTrue(nudge in 0f..1f)
        }
        assertEquals(0.9f, ScreenDark.nudge(1f), 0.0001f)
        assertEquals(0.1f, ScreenDark.nudge(0f), 0.0001f)
    }

    @Test
    fun aBrightnessThatCantBeReadIsNudgedToTheMiddle() {
        assertEquals(0.5f, ScreenDark.nudge(null), 0f)
        assertEquals(0.5f, ScreenDark.nudge(Float.NaN), 0f)
        assertEquals(0.5f, ScreenDark.nudge(Float.POSITIVE_INFINITY), 0f)
        // A reading above the scale (high brightness mode) still lands inside it.
        assertEquals(0.9f, ScreenDark.nudge(1.4f), 0.0001f)
        assertEquals(0.1f, ScreenDark.nudge(-0.2f), 0.0001f)
    }

    @Test
    fun eachReleasesTemporaryBrightnessIsKnownByItsParameters() {
        val int = Int::class.javaPrimitiveType!!
        val float = Float::class.javaPrimitiveType!!
        assertEquals(ScreenDark.Temporary.DISPLAY_FLOAT, ScreenDark.temporary(listOf(int, float)))
        assertEquals(ScreenDark.Temporary.FLOAT, ScreenDark.temporary(listOf(float)))
        assertEquals(ScreenDark.Temporary.INT, ScreenDark.temporary(listOf(int)))
        assertEquals(null, ScreenDark.temporary(emptyList()))
        assertEquals(null, ScreenDark.temporary(listOf(float, int)))
        assertEquals(null, ScreenDark.temporary(listOf(int, float, int)))
        assertEquals(null, ScreenDark.temporary(listOf(java.lang.Float::class.java)))
    }

    @Test
    fun aTemporaryBrightnessIsSetAndLetGoInEachForm() {
        assertEquals(listOf<Any>(0, 0.4f), ScreenDark.temporaryArgs(ScreenDark.Temporary.DISPLAY_FLOAT, 0, 0.4f).toList())
        val letGo = ScreenDark.temporaryArgs(ScreenDark.Temporary.DISPLAY_FLOAT, 2, null)
        assertEquals(2, letGo[0])
        assertTrue((letGo[1] as Float).isNaN())
        assertEquals(listOf<Any>(0.4f), ScreenDark.temporaryArgs(ScreenDark.Temporary.FLOAT, 0, 0.4f).toList())
        assertTrue((ScreenDark.temporaryArgs(ScreenDark.Temporary.FLOAT, 0, null)[0] as Float).isNaN())
        assertEquals(listOf<Any>(128), ScreenDark.temporaryArgs(ScreenDark.Temporary.INT, 0, 0.5f).toList())
        assertEquals(listOf<Any>(255), ScreenDark.temporaryArgs(ScreenDark.Temporary.INT, 0, 1.3f).toList())
        assertEquals(listOf<Any>(-1), ScreenDark.temporaryArgs(ScreenDark.Temporary.INT, 0, null).toList())
    }

    @Test
    fun aBacklightReadsLitWhenAnyNodeIsAboveZero() {
        assertEquals(true, ScreenDark.lit(listOf(0, 812)))
        assertEquals(false, ScreenDark.lit(listOf(0, 0)))
        assertNull(ScreenDark.lit(emptyList()))
    }

    @Test
    fun aBacklightStillAtZeroAfterTheNudgeHasTheDisplayPowerCycled() {
        // #1314, ColorOS 16: the nudge was let go and the backlight stayed at 0.
        assertEquals(
            ScreenDark.Relight.POWER_CYCLE,
            ScreenDark.nextRelight(ScreenDark.Relight.NUDGE, litBefore = true, litNow = false),
        )
    }

    @Test
    fun aLitOrUnreadableBacklightStopsAfterTheNudge() {
        assertNull(ScreenDark.nextRelight(ScreenDark.Relight.NUDGE, litBefore = true, litNow = true))
        assertNull(ScreenDark.nextRelight(ScreenDark.Relight.NUDGE, litBefore = true, litNow = null))
    }

    @Test
    fun aNodeNeverSeenLitIsNoSignTheScreenIsDark() {
        // A node the panel doesn't use reads 0 lit or not: the display's power is left alone.
        assertNull(ScreenDark.nextRelight(ScreenDark.Relight.NUDGE, litBefore = false, litNow = false))
        assertNull(ScreenDark.nextRelight(ScreenDark.Relight.NUDGE, litBefore = null, litNow = false))
    }

    @Test
    fun nothingComesAfterThePowerCycle() {
        // Still dark: logged and left, never the phone locked and woken.
        for (now in listOf(true, false, null)) {
            assertNull(ScreenDark.nextRelight(ScreenDark.Relight.POWER_CYCLE, litBefore = true, litNow = now))
        }
    }
}
