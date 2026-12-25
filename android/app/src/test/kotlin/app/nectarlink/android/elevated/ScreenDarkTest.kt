// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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

    /** B1 for a target of 1818 on ColorOS's 2..4095 scale: 1% (18) below it. */
    private val b1 = ScreenDark.stepAway(1818f, 2f, 4095f)!!

    /** A Relight whose display calls only record what they were asked, with the outcomes given. */
    private class RelightRig(
        val sdk: Int = 35,
        val backlightLitBefore: Boolean? = true,
        val wasWay: Way? = Way.PANEL,
        val reads: List<Boolean?> = listOf(false),
        val reading: ScreenDark.Reading? = ScreenDark.Reading(1818f, 2f, 4095f),
        val hasSetBrightness: Boolean = true,
        val setResults: List<Boolean?> = listOf(true, true),
        val powerResults: List<Boolean> = listOf(true, true),
        val throwOnPower: Set<Int> = emptySet(),
        val throwOnSleep: Set<Long> = emptySet(),
    ) {
        val events = mutableListOf<String>()
        val sleeps = mutableListOf<Long>()
        val logs = mutableListOf<String>()
        private var readIndex = 0
        private var setIndex = 0
        private var powerIndex = 0
        /** Fake monotonic clock in nanoseconds: only the sleeps below move it, so the JVM never waits. */
        private var nowNanos = 0L

        fun run(): Boolean = ScreenDark.RawRelight(
            sdk = sdk,
            backlightLitBefore = backlightLitBefore,
            wasWay = wasWay,
            probe = {
                val value = reads[minOf(readIndex, reads.lastIndex)]
                readIndex += 1
                events += "read"
                // The node detail a real probe would carry; null stands for unreadable.
                if (value == null) {
                    ScreenDark.NodeReading(lit = null, detail = null)
                } else {
                    ScreenDark.NodeReading(
                        lit = value,
                        detail = "/sys/class/backlight/panel0-backlight=" + if (value) "1818" else "0",
                    )
                }
            },
            reread = {
                events += "reread"
                reading
            },
            hasSetBrightness = hasSetBrightness,
            setBrightness = { value ->
                events += "set($value)"
                val index = setIndex
                setIndex += 1
                val result = setResults[minOf(index, setResults.lastIndex)]
                if (result == null) throw IllegalStateException("set failed") else result
            },
            power = { on ->
                events += if (on) "power(on)" else "power(off)"
                val index = powerIndex
                powerIndex += 1
                if (index in throwOnPower) {
                    throw IllegalStateException("power failed")
                } else {
                    powerResults[minOf(index, powerResults.lastIndex)]
                }
            },
            sleep = { ms ->
                sleeps += ms
                if (ms in throwOnSleep) throw IllegalStateException("sleep failed")
                nowNanos += ms * 1_000_000L
            },
            log = { logs += it },
            clock = { nowNanos },
        ).run()
    }

    @Test
    fun aBacklightReadsLitWhenAnyNodeIsNonZeroIncludingTheFloor() {
        assertEquals(true, ScreenDark.lit(listOf(0, 812)))
        // A floor of 28 on ColorOS came from releasing a temporary brightness
        // with NaN; RawRelight sends no NaN, so any non-zero node - 28 included
        // - is the panel lit. Reading it as dark would push at a lit panel for
        // nothing; do not probe for a threshold.
        assertEquals(true, ScreenDark.lit(listOf(28)))
        assertEquals(true, ScreenDark.lit(listOf(0, 2)))
        assertEquals(false, ScreenDark.lit(listOf(0, 0)))
        assertNull(ScreenDark.lit(emptyList()))
    }

    @Test
    fun theStepForB1IsAboutOnePercentBelowAndStaysInTheRange() {
        // The measured steps on the ColorOS 16 phone: 1% of the target, rounded to whole steps.
        assertEquals(1229f, ScreenDark.stepAway(1241f, 2f, 4095f)!!, 0f)
        assertEquals(1073f, ScreenDark.stepAway(1084f, 2f, 4095f)!!, 0f)
        assertEquals(1250f, ScreenDark.stepAway(1263f, 2f, 4095f)!!, 0f)
        assertEquals(1800f, ScreenDark.stepAway(1818f, 2f, 4095f)!!, 0f)
        // Rounded to the nearest whole step, halves up: 1250 is 12.5 -> 13.
        assertEquals(1237f, ScreenDark.stepAway(1250f, 2f, 4095f)!!, 0f)
        // At the bottom of the range it steps up; rounding to zero still moves one whole step.
        assertEquals(3f, ScreenDark.stepAway(2f, 2f, 4095f)!!, 0f)
        assertEquals(29f, ScreenDark.stepAway(30f, 2f, 4095f)!!, 0f)
        assertEquals(4f, ScreenDark.stepAway(5f, 2f, 4095f)!!, 0f)
        // At the top of the range it steps down, never up past the maximum.
        assertEquals(4054f, ScreenDark.stepAway(4095f, 2f, 4095f)!!, 0f)
        for (s in listOf(2f, 3f, 5f, 30f, 100f, 500f, 1241f, 1818f, 4094f, 4095f)) {
            val v = ScreenDark.stepAway(s, 2f, 4095f)!!
            assertTrue(v in 2f..4095f)
            assertTrue(v.isFinite())
            assertTrue(v != s)
        }
    }

    @Test
    fun aNarrowRangeFallsBackToAOneStepMoveWhenOnePercentDoesNotFit() {
        // 1% of 1010 is 10, which leaves 1005..1010 both ways; one whole step still moves.
        assertEquals(1009f, ScreenDark.stepAway(1010f, 1005f, 1010f)!!, 0f)
        assertEquals(1006f, ScreenDark.stepAway(1005f, 1005f, 1010f)!!, 0f)
        // A brightness inside a narrow range steps down by the full 1% when it fits.
        assertEquals(1000f, ScreenDark.stepAway(1010f, 1000f, 1010f)!!, 0f)
    }

    @Test
    fun aBrightnessThatIsNotAUsableReadingIsNeverStepped() {
        assertNull(ScreenDark.stepAway(Float.NaN, 2f, 4095f))
        assertNull(ScreenDark.stepAway(Float.POSITIVE_INFINITY, 2f, 4095f))
        assertNull(ScreenDark.stepAway(Float.NEGATIVE_INFINITY, 2f, 4095f))
        assertNull(ScreenDark.stepAway(100f, Float.NaN, 4095f))
        assertNull(ScreenDark.stepAway(100f, 2f, Float.NaN))
        assertNull(ScreenDark.stepAway(100f, 2f, null))
        assertNull(ScreenDark.stepAway(100f, 200f, 100f))
        assertNull(ScreenDark.stepAway(100f, -1f, 4095f))
    }

    @Test
    fun theStepClampsZeroHighValuesAndRejectsAFlatRange() {
        // A brightness at 0 on a 0..1 scale moves up to 1, never below the minimum.
        assertEquals(1f, ScreenDark.stepAway(0f, 0f, 1f)!!, 0f)
        // Above the reported maximum (HBM or a thermal cap), clamp into the range before stepping.
        assertEquals(4054f, ScreenDark.stepAway(5000f, 2f, 4095f)!!, 0f)
        // Below the reported minimum, clamp into the range first and step up.
        assertEquals(3f, ScreenDark.stepAway(-500f, 2f, 4095f)!!, 0f)
        // A flat range has no other value to step to.
        assertNull(ScreenDark.stepAway(7f, 7f, 7f))
        assertNull(ScreenDark.stepAway(0f, 0f, 0f))
        assertNull(ScreenDark.stepAway(-4f, 7f, 7f))
        assertNull(ScreenDark.stepAway(9f, 7f, 7f))
        // A value so large that one step cannot change it has no step either.
        assertNull(ScreenDark.stepAway(1e30f, 0f, 1e30f))
    }

    @Test
    fun thePushSetsAStepBelowTheTargetThenTheTargetItself() {
        // S is read again now (1818) in the display's own raw scale, never from a pre-dark snapshot.
        // B1 is 1% below it (1800), held 120 ms, then B2 writes S; no temporary brightness is called.
        val rig = RelightRig(reads = listOf(false, true))
        assertTrue(rig.run())
        assertEquals(
            listOf("read", "reread", "set(1800.0)", "set(1818.0)", "read"),
            rig.events,
        )
        assertEquals(listOf(250L, 120L), rig.sleeps)
        assertTrue("relight: lit after setBrightness(1800.0) then setBrightness(1818.0), waited 0 ms, nodes: /sys/class/backlight/panel0-backlight=1818" in rig.logs)
        assertTrue(rig.logs.none { it.contains("NaN") })
        assertTrue(rig.logs.none { it.contains("temporary") })
    }

    @Test
    fun anAlreadyLitBacklightIsLeftAlone() {
        val rig = RelightRig(reads = listOf(true))
        assertTrue(rig.run())
        assertEquals(listOf("read"), rig.events)
        assertEquals(listOf(250L), rig.sleeps)
    }

    @Test
    fun anUnreadableBacklightStillGetsThePushButIsNotPolledOrCycled() {
        // SELinux denies the nodes on many phones: the push must still happen.
        val rig = RelightRig(reads = listOf(null))
        assertFalse(rig.run())
        assertEquals(listOf("read", "reread", "set(1800.0)", "set(1818.0)", "read"), rig.events)
        assertEquals(listOf(250L, 120L), rig.sleeps)
        assertTrue("relight: the backlight can't be read: still pushing, nodes: unreadable" in rig.logs)
        assertTrue("relight: the backlight can't be read after setBrightness(1800.0) then setBrightness(1818.0): no more pushes, nodes: unreadable" in rig.logs)
        assertTrue(rig.events.none { it.startsWith("power(") })
    }

    @Test
    fun anUnreadableBacklightWhosePushFailsDoesNotCycle() {
        // The push still runs without a reading, but if it fails the display's
        // power stays alone: no readable dark backlight proves a cycle is safe.
        val rig = RelightRig(setResults = listOf(false), reads = listOf(null))
        assertFalse(rig.run())
        assertEquals(listOf("read", "reread", "set(1800.0)"), rig.events)
        assertEquals(listOf(250L), rig.sleeps)
        assertTrue("relight: giving up: the backlight can't be read, so no power cycle, nodes: unreadable" in rig.logs)
    }

    @Test
    fun anUnreadableBacklightBeforeThePushDoesNotPreventARelitPanel() {
        val rig = RelightRig(reads = listOf(null, true))
        assertTrue(rig.run())
        assertEquals(listOf("read", "reread", "set(1800.0)", "set(1818.0)", "read"), rig.events)
        assertEquals(listOf(250L, 120L), rig.sleeps)
        assertTrue(rig.logs.any { it.startsWith("relight: lit after setBrightness(1800.0) then setBrightness(1818.0), waited 0 ms") })
    }

    @Test
    fun thePushOnlyRunsFromAndroid13() {
        val rig32 = RelightRig(sdk = 32, reads = listOf(false))
        assertFalse(rig32.run())
        assertEquals(listOf("read"), rig32.events)
        val rig33 = RelightRig(sdk = 33, reads = listOf(false, true))
        assertTrue(rig33.run())
        assertEquals(
            listOf("read", "reread", "set(1800.0)", "set(1818.0)", "read"),
            rig33.events,
        )
    }

    @Test
    fun onlyRawScalesOnAndroid13AndNewerTakeTheRawPath() {
        // Android 12 and older keep the legacy nudge path whatever range is reported.
        for (sdk in 28..32) assertFalse(ScreenDark.usesRawScale(sdk, 4095f))
        // A 0..1 display, a missing reading, a non-finite bound and the boundary keep legacy too.
        assertFalse(ScreenDark.usesRawScale(33, 1f))
        assertFalse(ScreenDark.usesRawScale(37, 1.5f))
        assertFalse(ScreenDark.usesRawScale(37, 0f))
        assertFalse(ScreenDark.usesRawScale(37, null))
        assertFalse(ScreenDark.usesRawScale(37, Float.NaN))
        assertFalse(ScreenDark.usesRawScale(37, Float.POSITIVE_INFINITY))
        // The panel's own range (ColorOS reports 4095) takes the raw path on Android 13+.
        for (sdk in 33..37) {
            assertTrue(ScreenDark.usesRawScale(sdk, 4095f))
            assertTrue(ScreenDark.usesRawScale(sdk, 1.5001f))
        }
    }

    @Test
    fun anUnreadableBrightnessNowSkipsThePushAndFallsToTheCycle() {
        val rig = RelightRig(reading = null, reads = listOf(false, true))
        assertTrue(rig.run())
        assertEquals(listOf("read", "reread", "power(off)", "power(on)", "read"), rig.events)
        assertTrue(rig.logs.any { it.contains("no brightness reading now") })
    }

    @Test
    fun aNonFiniteBrightnessNowIsNeverPushed() {
        val rig = RelightRig(sdk = 33, reading = ScreenDark.Reading(Float.NaN, 2f, 4095f), reads = listOf(false, false))
        assertFalse(rig.run())
        assertEquals(listOf("read", "reread"), rig.events)
        assertEquals(listOf(250L), rig.sleeps)
    }

    @Test
    fun powerCycleAllowedNeedsAndroid15APanelGoingDarkAndALitBacklightBefore() {
        assertTrue(ScreenDark.powerCycleAllowed(35, Way.PANEL, true))
        assertTrue(ScreenDark.powerCycleAllowed(36, Way.PANEL, true))
        assertTrue(ScreenDark.powerCycleAllowed(37, Way.PANEL, true))
        assertFalse(ScreenDark.powerCycleAllowed(34, Way.PANEL, true))
        assertFalse(ScreenDark.powerCycleAllowed(35, Way.PANEL, false))
        assertFalse(ScreenDark.powerCycleAllowed(35, Way.PANEL, null))
        assertFalse(ScreenDark.powerCycleAllowed(35, Way.DISPLAY, true))
        assertFalse(ScreenDark.powerCycleAllowed(35, Way.BACKLIGHT, true))
        assertFalse(ScreenDark.powerCycleAllowed(35, Way.DIM, true))
        assertFalse(ScreenDark.powerCycleAllowed(35, null, true))
    }

    @Test
    fun aStillDarkBacklightAfterThePushCyclesTheDisplayWhenAllowed() {
        // Entry read dark, six checks over the 500 ms after B2 stay dark, then lit after the cycle.
        val rig = RelightRig(reads = listOf(false, false, false, false, false, false, false, true))
        assertTrue(rig.run())
        assertEquals(
            listOf("read", "reread", "set(1800.0)", "set(1818.0)") +
                List(6) { "read" } +
                listOf("power(off)", "power(on)", "read"),
            rig.events,
        )
        assertEquals(listOf(250L, 120L, 100L, 100L, 100L, 100L, 100L, 80L), rig.sleeps)
        assertTrue("relight: still dark after setBrightness(1800.0) then setBrightness(1818.0), nodes: /sys/class/backlight/panel0-backlight=0" in rig.logs)
        assertTrue("relight: lit after the power cycle, waited 0 ms, nodes: /sys/class/backlight/panel0-backlight=1818" in rig.logs)
    }

    @Test
    fun withoutBothProofsAStillDarkBacklightIsGivenUpOn() {
        for (rig in listOf(
            RelightRig(sdk = 34, reads = listOf(false, false)),
            RelightRig(wasWay = Way.DISPLAY, reads = listOf(false, false)),
            RelightRig(backlightLitBefore = false, reads = listOf(false, false)),
            RelightRig(backlightLitBefore = null, reads = listOf(false, false)),
        )) {
            assertFalse(rig.run())
            assertTrue(rig.events.none { it.startsWith("power(") })
            assertTrue(rig.logs.any { it.contains("giving up") && it.endsWith(", nodes: /sys/class/backlight/panel0-backlight=0") })
        }
    }

    @Test
    fun aDisplayThatStaysDarkAfterTheCycleIsGivenUpOnWithoutRetry() {
        val rig = RelightRig(reads = listOf(false, false, false), powerResults = listOf(true, true))
        assertFalse(rig.run())
        assertEquals(
            listOf("read", "reread", "set(1800.0)", "set(1818.0)") +
                List(6) { "read" } +
                listOf("power(off)", "power(on)") +
                List(6) { "read" },
            rig.events,
        )
        assertTrue("relight: still dark after the power cycle: giving up, nodes: /sys/class/backlight/panel0-backlight=0" in rig.logs)
    }

    @Test
    fun aCleanPowerOffFailureSkipsPowerOnAndPolling() {
        val rig = RelightRig(powerResults = listOf(false, true), reads = listOf(false, false, false, false, false, false, false, true))
        assertFalse(rig.run())
        assertEquals(listOf("power(off)"), rig.events.filter { it.startsWith("power(") })
        assertEquals("power(off)", rig.events.last())
        assertFalse(80L in rig.sleeps)
        assertTrue(rig.logs.any { it.contains("power off didn't take") })
    }

    @Test
    fun powerIsAskedBackOnWhenPowerOffThrowsAndPowerOnFailureSkipsPolling() {
        val offThrows = RelightRig(powerResults = listOf(false, true), throwOnPower = setOf(0), reads = listOf(false, false, false, false, false, false, false, true))
        assertTrue(offThrows.run())
        assertEquals(listOf("power(off)", "power(on)"), offThrows.events.filter { it.startsWith("power(") })
        assertFalse(80L in offThrows.sleeps)

        val onThrows = RelightRig(throwOnPower = setOf(1), reads = listOf(false, false, false))
        assertFalse(onThrows.run())
        assertEquals(listOf("power(off)", "power(on)"), onThrows.events.filter { it.startsWith("power(") })
        assertEquals("power(on)", onThrows.events.last())
        assertEquals(80L, onThrows.sleeps.last())
        assertTrue(onThrows.logs.any { it.contains("power on") })
    }

    @Test
    fun aFirstWriteThatFailsOrThrowsNeverWritesTheTarget() {
        for (rig in listOf(
            RelightRig(setResults = listOf(false), reads = listOf(false, false, false)),
            RelightRig(setResults = listOf(null), reads = listOf(false, false, false)),
        )) {
            assertFalse(rig.run())
            assertEquals(listOf("set(1800.0)"), rig.events.filter { it.startsWith("set(") })
            assertFalse(120L in rig.sleeps)
            // It falls through to the power cycle, which is allowed here.
            assertEquals("power(off)", rig.events[3])
            assertTrue(rig.logs.any { it.contains("setBrightness(1800.0)") })
        }
    }

    @Test
    fun aFailingOrThrowingSecondWriteIsNeverRetried() {
        for (rig in listOf(
            RelightRig(setResults = listOf<Boolean?>(true, false), reads = listOf(false, false, false)),
            RelightRig(setResults = listOf<Boolean?>(true, null), reads = listOf(false, false, false)),
        )) {
            assertFalse(rig.run())
            assertEquals(listOf("set(1800.0)", "set(1818.0)"), rig.events.filter { it.startsWith("set(") })
            assertTrue(rig.logs.any { it.contains("setBrightness(1818.0)") })
            // After the failed B2 the chain falls through to the power cycle.
            assertTrue(rig.events.indexOf("power(off)") > rig.events.indexOf("set(1818.0)"))
        }
    }

    @Test
    fun aThrowFromASleepIsLoggedAndTheChainFallsThrough() {
        val settle = RelightRig(throwOnSleep = setOf(250L), reads = listOf(false, true))
        assertTrue(settle.run())
        assertTrue(settle.logs.any { it.contains("settle") })
        assertEquals(
            listOf("read", "reread", "set(1800.0)", "set(1818.0)", "read"),
            settle.events,
        )
        val hold = RelightRig(throwOnSleep = setOf(120L), reads = listOf(false, false, false))
        assertFalse(hold.run())
        assertTrue(hold.logs.any { it.contains("holding setBrightness(1800.0)") })
        assertEquals(listOf("set(1800.0)"), hold.events.filter { it.startsWith("set(") })
        assertTrue("power(off)" in hold.events)
    }

    @Test
    fun withoutSetBrightnessThePushIsSkipped() {
        // No setBrightness means no push at all, so nothing is written and no override is left behind.
        val rig = RelightRig(hasSetBrightness = false, wasWay = Way.DISPLAY, reads = listOf(false))
        assertFalse(rig.run())
        assertEquals(listOf("read"), rig.events)
        assertEquals(listOf(250L), rig.sleeps)
        assertTrue(rig.logs.any { it.contains("no setBrightness") })
        assertTrue(rig.logs.none { it.contains("NaN") })
    }

    @Test
    fun aFailedPowerOnIsRetriedOnceByBringBack() {
        var attempts = 0
        val sleeps = mutableListOf<Long>()
        val logs = mutableListOf<String>()
        assertTrue(ScreenDark.bringBack(
            on = { attempts++; attempts > 1 },
            sleep = { sleeps += it },
            log = { logs += it },
        ))
        assertEquals(2, attempts)
        assertEquals(listOf(80L), sleeps)
        assertTrue(logs.single().contains("didn't come back; retrying"))

        // A second failure is returned to InputServer, which hands off and keeps the record.
        var failures = 0
        val failedSleeps = mutableListOf<Long>()
        val failedLogs = mutableListOf<String>()
        assertFalse(ScreenDark.bringBack(
            on = { failures++; false },
            sleep = { failedSleeps += it },
            log = { failedLogs += it },
        ))
        assertEquals(2, failures)
        assertEquals(listOf(80L), failedSleeps)
        assertEquals(1, failedLogs.size)

        // The first try succeeding stays a single call with no wait.
        var once = 0
        assertTrue(ScreenDark.bringBack(
            on = { once++; true },
            sleep = { throw AssertionError("must not wait after a successful power-on") },
            log = { throw AssertionError("must not log a retry after a successful power-on") },
        ))
        assertEquals(1, once)

        // An InterruptedException from sleep still runs the retry and restores the interrupt flag afterwards.
        var interruptedAttempts = 0
        var interruptedDuringRetry = true
        val interruptedLogs = mutableListOf<String>()
        try {
            assertTrue(ScreenDark.bringBack(
                on = {
                    interruptedAttempts++
                    if (interruptedAttempts == 2) interruptedDuringRetry = Thread.currentThread().isInterrupted
                    interruptedAttempts > 1
                },
                sleep = { throw InterruptedException("wake") },
                log = { interruptedLogs += it },
            ))
            assertEquals(2, interruptedAttempts)
            assertFalse(interruptedDuringRetry)
            assertTrue(interruptedLogs.any { it.contains("retry wait") })
            assertTrue(Thread.interrupted())
        } finally {
            Thread.interrupted()
        }

        // Another exception from sleep still runs the retry without setting the interrupt flag.
        var errorAttempts = 0
        val errorLogs = mutableListOf<String>()
        assertFalse(ScreenDark.bringBack(
            on = { errorAttempts++; false },
            sleep = { throw IllegalStateException("clock") },
            log = { errorLogs += it },
        ))
        assertEquals(2, errorAttempts)
        assertTrue(errorLogs.any { it.contains("retry wait") })
        assertFalse(Thread.currentThread().isInterrupted)
    }

    @Test
    fun aPowerOnThatReturnsFalseGivesUpWithoutPolling() {
        // RawRelight treats power(true) as InputServer's callback: bringDisplayBack
        // has already retried it, so a false return gives up without the 500 ms poll.
        val rig = RelightRig(powerResults = listOf(true, false), reads = listOf(false, false, false))
        assertFalse(rig.run())
        assertEquals(listOf("power(off)", "power(on)"), rig.events.filter { it.startsWith("power(") })
        assertEquals("power(on)", rig.events.last())
        assertEquals(80L, rig.sleeps.last())
        assertTrue(rig.logs.any { it.contains("power on didn't take: giving up") })
    }

    @Test
    fun aSlowBacklightThatComesUpDuringTheLitWaitIsCredited() {
        // Entry read dark, first check after B2 dark, the third read (100 ms later) lit: no cycle.
        val rig = RelightRig(reads = listOf(false, false, true))
        assertTrue(rig.run())
        assertEquals(
            listOf("read", "reread", "set(1800.0)", "set(1818.0)", "read", "read"),
            rig.events,
        )
        assertEquals(3, rig.events.count { it == "read" })
        assertEquals(listOf(250L, 120L, 100L), rig.sleeps)
        assertTrue(rig.events.none { it.startsWith("power(") })
        val litLog = rig.logs.single { it.startsWith("relight: lit after setBrightness(1800.0) then setBrightness(1818.0), waited ") }
        assertEquals("relight: lit after setBrightness(1800.0) then setBrightness(1818.0), waited 100 ms, nodes: /sys/class/backlight/panel0-backlight=1818", litLog)
        assertTrue(rig.logs.none { it.startsWith("relight: still dark") })
    }

    @Test
    fun aBacklightDarkForTheWholeLitWaitFallsThroughToTheCycle() {
        // Entry read dark; all six checks in the 500 ms window after B2 are dark, then the cycle starts
        // and its own wait sees the backlight come up on the second check (100 ms).
        val rig = RelightRig(reads = listOf(false, false, false, false, false, false, false, false, true))
        assertTrue(rig.run())
        assertEquals(
            listOf("read", "reread", "set(1800.0)", "set(1818.0)") +
                List(6) { "read" } +
                listOf("power(off)", "power(on)") +
                List(2) { "read" },
            rig.events,
        )
        assertEquals(listOf(250L, 120L, 100L, 100L, 100L, 100L, 100L, 80L, 100L), rig.sleeps)
        assertTrue("relight: still dark after setBrightness(1800.0) then setBrightness(1818.0), nodes: /sys/class/backlight/panel0-backlight=0" in rig.logs)
        assertTrue("relight: lit after the power cycle, waited 100 ms, nodes: /sys/class/backlight/panel0-backlight=1818" in rig.logs)
    }

    @Test
    fun anUnreadableBacklightDuringTheLitWaitStopsAtOnceWithoutPolling() {
        // The check after B2 gets an unreadable node: UNKNOWN at once, no poll sleep, no cycle.
        val rig = RelightRig(reads = listOf(false, null))
        assertFalse(rig.run())
        assertEquals(listOf("read", "reread", "set(1800.0)", "set(1818.0)", "read"), rig.events)
        assertEquals(listOf(250L, 120L), rig.sleeps)
        assertTrue(rig.events.none { it.startsWith("power(") })
        assertTrue("relight: the backlight can't be read after setBrightness(1800.0) then setBrightness(1818.0): no more pushes, nodes: unreadable" in rig.logs)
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
