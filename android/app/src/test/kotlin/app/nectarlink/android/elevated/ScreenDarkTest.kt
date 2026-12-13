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
    fun theTemporaryBrightnessReleaseValueHasOnePlace() {
        assertTrue(ScreenDark.releaseBrightness().isNaN())
        val release = ScreenDark.releaseArgs(ScreenDark.Temporary.DISPLAY_FLOAT, 2)
        assertEquals(2, release[0])
        assertTrue((release[1] as Float).isNaN())
        assertEquals(listOf<Any>(-1), ScreenDark.releaseArgs(ScreenDark.Temporary.INT, 0).toList())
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

    @Test
    fun aPhoneScaleIsNudgedOnThatScaleNotAndroidZeroToOne() {
        // ColorOS 16 reads 1998 on 2..4095; pushing Android's 0.9 landed at node
        // 175. One percent of the range is 40.93.
        assertEquals(2038.93f, ScreenDark.nudge(1998f, 2f, 4095f), 0.01f)
        assertEquals(2560.07f, ScreenDark.nudge(2601f, 2f, 4095f), 0.01f)
        assertEquals(42.93f, ScreenDark.nudge(2f, 2f, 4095f), 0.01f)
        assertEquals(4054.07f, ScreenDark.nudge(4095f, 2f, 4095f), 0.01f)
        // The old pushed value read as a setting is clamped to the minimum, not near black.
        assertEquals(42.93f, ScreenDark.nudge(0.9f, 2f, 4095f), 0.01f)
    }

    @Test
    fun theLowestSettingNudgesUpAndStaysInRange() {
        // At the bottom of ColorOS 16's 2..4095 scale the step must go up,
        // never below the minimum: 2 + 1% of the range is 42.93.
        val minimum = 2f
        val maximum = 4095f
        val nudged = ScreenDark.nudge(minimum, minimum, maximum)
        assertTrue("nudge from the minimum should go up, got $nudged", nudged > minimum)
        assertTrue("nudge $nudged is outside $minimum..$maximum", nudged in minimum..maximum)
        assertEquals(42.93f, nudged, 0.01f)
    }

    @Test
    fun theHighestSettingNudgesDownAndStaysInRange() {
        // At the top the same 1% step must go down and stay at or below the
        // maximum: 4095 - 40.93 is 4054.07.
        val minimum = 2f
        val maximum = 4095f
        val nudged = ScreenDark.nudge(maximum, minimum, maximum)
        assertTrue("nudge from the maximum should go down, got $nudged", nudged < maximum)
        assertTrue("nudge $nudged is outside $minimum..$maximum", nudged in minimum..maximum)
        assertEquals(4054.07f, nudged, 0.01f)
    }

    @Test
    fun aPhoneScaleRelightNudgesAndRestoresThroughThePublicSetting() {
        val reading = ScreenDark.Reading(1998f, 1572f, 2f, 4095f)
        val steps = ScreenDark.restoreSteps(reading)
        // Current 1998, the nudge 2039, then the brightness itself, both through
        // setBrightness: no temporary brightness and no release value (NaN or
        // any other sentinel), all of which ColorOS treats as its floor
        // (adjusted 2.0, node 28).
        assertEquals(2, steps.size)
        assertEquals(2038.93f, (steps[0] as ScreenDark.Step.Setting).brightness, 0.01f)
        assertEquals(ScreenDark.Step.Setting(1998f), steps[1])
        assertTrue(steps.none { it is ScreenDark.Step.Temporary || it is ScreenDark.Step.Release })
    }

    @Test
    fun anAndroidRelightKeepsTheOldNudgeThenRelease() {
        val steps = ScreenDark.restoreSteps(ScreenDark.Reading(0.8f, 0.6f, 0f, 1f))
        assertEquals(2, steps.size)
        val nudge = steps[0] as ScreenDark.Step.Temporary
        assertEquals(0.7f, nudge.brightness, 0.0001f)
        assertEquals(ScreenDark.Step.Release, steps[1])
    }

    @Test
    fun theSettingIsWrittenBackOnTheScaleItWasReadFrom() {
        // The ColorOS reading (1998 on 2..4095) is written back as 1998.
        assertEquals(1998f, ScreenDark.settingValue(ScreenDark.Reading(1998f, 1572f, 2f, 4095f)), 0f)
        // An Android 0 to 1 reading stays on 0 to 1.
        assertEquals(0.8f, ScreenDark.settingValue(ScreenDark.Reading(0.8f, 0.6f, 0f, 1f)), 0f)
        // A single-brightness scale has nothing to normalize to.
        assertEquals(7f, ScreenDark.settingValue(ScreenDark.Reading(7f, 7f, 7f, 7f)), 0f)
    }

    @Test
    fun anUnreadableSettingOnAPhoneScaleNudgesFromTheMiddleOfIt() {
        assertEquals(2048.5f, ScreenDark.nudge(null, 2f, 4095f), 0.01f)
        assertEquals(2048.5f, ScreenDark.nudge(Float.NaN, 2f, 4095f), 0.01f)
        assertEquals(100.5f, ScreenDark.nudge(null, 100f, 101f), 0.01f)
    }

    @Test
    fun aPhoneScaleWithNoRangeNudgesToItsOnlyBrightness() {
        assertEquals(7f, ScreenDark.nudge(7f, 7f, 7f), 0f)
        assertEquals(7f, ScreenDark.nudge(null, 7f, 7f), 0f)
        assertEquals(7f, ScreenDark.nudge(3f, 7f, 7f), 0f)
    }

    @Test
    fun aTinyPhoneRangeStillMovesAtLeastOneUnit() {
        assertEquals(3f, ScreenDark.nudge(2f, 2f, 3f), 0f)
        assertEquals(2f, ScreenDark.nudge(3f, 2f, 3f), 0f)
    }

    @Test
    fun aReadingBelowThePhoneScaleIsClampedToIt() {
        assertEquals(101f, ScreenDark.nudge(0.5f, 100f, 200f), 0f)
        assertEquals(101f, ScreenDark.nudge(-40f, 100f, 200f), 0f)
        assertEquals(199f, ScreenDark.nudge(999f, 100f, 200f), 0f)
    }

    @Test
    fun androidZeroToOnePhonesKeepTheOldNudgeExactly() {
        for (current in listOf(0f, 0.05f, 0.3f, 0.49f, 0.5f, 0.51f, 0.8f, 1f)) {
            assertEquals(ScreenDark.nudge(current), ScreenDark.nudge(current, 0f, 1f), 0f)
        }
        assertEquals(0.4f, ScreenDark.nudge(0.5f, 0f, 1f), 0f)
        assertEquals(0.9f, ScreenDark.nudge(1.4f, 0f, 1f), 0f)
    }

    @Test
    fun aReadingNeedsItsValueAndOrderedRange() {
        assertEquals(ScreenDark.Reading(1998f, 1572f, 2f, 4095f), ScreenDark.reading(1998f, 1572f, 2f, 4095f))
        assertNull(ScreenDark.reading(null, 1572f, 2f, 4095f))
        assertNull(ScreenDark.reading(Float.NaN, 1572f, 2f, 4095f))
        assertNull(ScreenDark.reading(1f, null, 2f, 1f))
        assertNull(ScreenDark.reading(1f, null, Float.NaN, 1f))
        assertNull(ScreenDark.reading(1f, null, 0f, Float.NaN))
        // The adjusted reading is optional, and NaN is dropped.
        assertNull(ScreenDark.reading(0.5f, Float.NaN, 0f, 1f)?.adjusted)
        assertFalse(ScreenDark.reading(0.5f, null, 0f, 1f)!!.deviceScale)
        assertFalse(ScreenDark.reading(1.5f, null, 0f, 1.5f)!!.deviceScale)
        assertTrue(ScreenDark.reading(2f, null, 2f, 7f)!!.deviceScale)
    }

    @Test
    fun aReleaseThatFallsToThePhoneFloorIsRecognised() {
        // ColorOS 16: NaN collapsed adjusted from 1572 to 2.0 and the node from 1361 to 28.
        assertTrue(ScreenDark.fellToFloor(colorosBefore(), adjusted = 2f, node = 28))
        // 10% of 2..4095 is 409.3: below the target by that much is the floor...
        assertTrue(ScreenDark.fellToFloor(colorosBefore(), adjusted = 1162f, node = null))
        // ...and not by less.
        assertFalse(ScreenDark.fellToFloor(colorosBefore(), adjusted = 1163f, node = null))
        // The node alone does it, at under half what it was.
        assertTrue(ScreenDark.fellToFloor(colorosBefore(), adjusted = null, node = 680))
        assertFalse(ScreenDark.fellToFloor(colorosBefore(), adjusted = null, node = 681))
        // A normal release reads back where it was.
        assertFalse(ScreenDark.fellToFloor(colorosBefore(), adjusted = 1572f, node = 1361))
    }

    @Test
    fun anAndroidReleaseIsOnlyAFallbackWhenItFallsBelowItsTarget() {
        val aosp = ScreenDark.BeforeOff(ScreenDark.Reading(0.8f, 0.6f, 0f, 1f), lit = true, node = 900)
        // A normal release reads back where it was, so the NaN release is left alone.
        assertFalse(ScreenDark.fellToFloor(aosp, adjusted = 0.6f, node = 900))
        // If it ever did fall away, the target is pushed again and held.
        assertTrue(ScreenDark.fellToFloor(aosp, adjusted = 0.01f, node = 0))
    }

    @Test
    fun aFloorIsNotGuessedWithoutAReadingOrANode() {
        assertFalse(ScreenDark.fellToFloor(null, adjusted = 2f, node = 28))
        assertFalse(ScreenDark.fellToFloor(ScreenDark.BeforeOff(null, lit = true, node = 1361), 2f, 28))
        assertFalse(ScreenDark.fellToFloor(colorosBefore(adjusted = null, node = null), adjusted = 2f, node = 28))
        // A node that was never lit is no sign of the floor.
        assertFalse(ScreenDark.fellToFloor(colorosBefore(adjusted = 2f, node = 0), adjusted = 2f, node = 0))
    }

    @Test
    fun aReadbackWellBelowTheBrightnessBeforeThePushIsDark() {
        // 80% of 1572 is 1257.6; the floor reads 2.0.
        assertTrue(ScreenDark.fellBelow(1572f, 2f))
        assertFalse(ScreenDark.fellBelow(1572f, 1572f))
        assertTrue(ScreenDark.fellBelow(1572f, 1257f))
        assertFalse(ScreenDark.fellBelow(1572f, 1258f))
        // Nothing is guessed when either reading is missing.
        assertFalse(ScreenDark.fellBelow(null, 2f))
        assertFalse(ScreenDark.fellBelow(1572f, null))
        assertFalse(ScreenDark.fellBelow(Float.NaN, 2f))
    }

    @Test
    fun aLowReadbackHasTheDisplayPowerCycledEvenWhereTheNodeReadsLit() {
        // ColorOS 16's floor is 28, not 0: the node alone would stop the relight.
        assertEquals(
            ScreenDark.Relight.POWER_CYCLE,
            ScreenDark.nextRelight(ScreenDark.Relight.NUDGE, litBefore = true, litNow = true, low = true),
        )
        assertEquals(
            ScreenDark.Relight.POWER_CYCLE,
            ScreenDark.nextRelight(ScreenDark.Relight.NUDGE, litBefore = null, litNow = null, low = true),
        )
        // Once cycled, nothing follows, as before.
        assertNull(ScreenDark.nextRelight(ScreenDark.Relight.POWER_CYCLE, litBefore = true, litNow = true, low = true))
    }

    /** The ColorOS 16 reading taken before the screen went dark: 1998 on 2..4095, adjusted 1572, node 1361. */
    private fun colorosBefore(adjusted: Float? = 1572f, node: Int? = 1361) =
        ScreenDark.BeforeOff(ScreenDark.Reading(1998f, adjusted, 2f, 4095f), lit = true, node = node)
}
