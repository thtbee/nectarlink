// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.view.MotionEvent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class WindowWakeTest {
    @Test
    fun aDisplayThatSaysItsAsleepIsAsleepOnEveryPhone() {
        assertTrue(WindowWake.asleep(displayInteractive = false, phoneInteractive = true, sleepsWithPhone = false))
        assertTrue(WindowWake.asleep(displayInteractive = false, phoneInteractive = null, sleepsWithPhone = true))
    }

    @Test
    fun aSleepingPhoneLeavesAnAwakeDisplayAloneOnAStockPhone() {
        // #801: waking every phone for its windows would cost battery where they keep working.
        assertFalse(WindowWake.asleep(displayInteractive = true, phoneInteractive = false, sleepsWithPhone = false))
        assertFalse(WindowWake.asleep(displayInteractive = null, phoneInteractive = false, sleepsWithPhone = false))
    }

    @Test
    fun onHyperOsASleepingPhoneMeansItsWindowsSleep() {
        // #528: the window's display said it was awake while its touches were dropped.
        assertTrue(WindowWake.asleep(displayInteractive = true, phoneInteractive = false, sleepsWithPhone = true))
        assertTrue(WindowWake.asleep(displayInteractive = null, phoneInteractive = false, sleepsWithPhone = true))
    }

    @Test
    fun anAwakePhoneOrOneThatCantSayIsNeverWoken() {
        assertFalse(WindowWake.asleep(displayInteractive = true, phoneInteractive = true, sleepsWithPhone = true))
        assertFalse(WindowWake.asleep(displayInteractive = null, phoneInteractive = null, sleepsWithPhone = true))
        assertFalse(WindowWake.asleep(displayInteractive = null, phoneInteractive = null, sleepsWithPhone = false))
    }

    @Test
    fun anAppStartsOnlyOnceItsDisplayIsAwake() {
        // #1221: a window opened with the phone locked and its screen off stayed empty.
        assertTrue(WindowWake.wakeToStart(displayInteractive = false, phoneInteractive = null, sleepsWithPhone = false, plainDisplay = false))
        assertTrue(WindowWake.wakeToStart(displayInteractive = true, phoneInteractive = false, sleepsWithPhone = true, plainDisplay = false))
        // A stock phone's window display runs while the phone sleeps.
        assertFalse(WindowWake.wakeToStart(displayInteractive = true, phoneInteractive = false, sleepsWithPhone = false, plainDisplay = false))
        assertFalse(WindowWake.wakeToStart(displayInteractive = null, phoneInteractive = false, sleepsWithPhone = false, plainDisplay = false))
        // A plain display's window woke the phone already.
        assertFalse(WindowWake.wakeToStart(displayInteractive = false, phoneInteractive = false, sleepsWithPhone = true, plainDisplay = true))
    }

    @Test
    fun aWindowOnlyWatchedNeverWakesAHyperOsPhone() {
        assertFalse(
            WindowWake.wakeWhileIdle(
                displayInteractive = true,
                phoneInteractive = false,
                sleepsWithPhone = true,
                wokenForWindows = false,
            ),
        )
        assertFalse(
            WindowWake.wakeWhileIdle(
                displayInteractive = null,
                phoneInteractive = false,
                sleepsWithPhone = true,
                wokenForWindows = false,
            ),
        )
    }

    @Test
    fun aHyperOsPhoneWokenForWindowsThatSleepsAgainIsWokenToShowItsScreen() {
        assertTrue(
            WindowWake.wakeWhileIdle(
                displayInteractive = true,
                phoneInteractive = false,
                sleepsWithPhone = true,
                wokenForWindows = true,
            ),
        )
        assertFalse(
            WindowWake.wakeWhileIdle(
                displayInteractive = true,
                phoneInteractive = true,
                sleepsWithPhone = true,
                wokenForWindows = true,
            ),
        )
    }

    @Test
    fun theIdleCheckStillWakesForADisplayThatSaysItsAsleep() {
        // #483 and #586: a plain display, or a virtual device's that goes to sleep and says so.
        assertTrue(
            WindowWake.wakeWhileIdle(
                displayInteractive = false,
                phoneInteractive = null,
                sleepsWithPhone = false,
                wokenForWindows = false,
            ),
        )
        assertFalse(
            WindowWake.wakeWhileIdle(
                displayInteractive = true,
                phoneInteractive = false,
                sleepsWithPhone = false,
                wokenForWindows = true,
            ),
        )
    }

    @Test
    fun thePhonesScreenCountsAsUsedOnlyWhileWokenDarkForWindows() {
        assertTrue(WindowWake.keepPhoneActive(wokenForWindows = true, screenTurnedOff = true))
        assertFalse(WindowWake.keepPhoneActive(wokenForWindows = true, screenTurnedOff = false))
        assertFalse(WindowWake.keepPhoneActive(wokenForWindows = false, screenTurnedOff = true))
        assertFalse(WindowWake.keepPhoneActive(wokenForWindows = false, screenTurnedOff = false))
    }

    @Test
    fun theFirstInputToAWindowCountsAsATouchAndWaitsForTheScreen() {
        // #528: a screen dimmed for want of use took the first click only to light up.
        assertEquals(WindowWake.Undim.TOUCH_AND_SETTLE, WindowWake.undim(now = 100_000L, lastTouch = null))
    }

    @Test
    fun inputAfterAPauseWaitsForAScreenThatMayHaveDimmed() {
        assertEquals(
            WindowWake.Undim.TOUCH_AND_SETTLE,
            WindowWake.undim(now = 100_000L, lastTouch = 100_000L - WindowWake.NO_DIM_BEFORE_MS),
        )
        assertEquals(WindowWake.Undim.TOUCH_AND_SETTLE, WindowWake.undim(now = 100_000L, lastTouch = 40_000L))
    }

    @Test
    fun inputSoonAfterATouchCountsAgainWithoutWaiting() {
        assertEquals(
            WindowWake.Undim.TOUCH,
            WindowWake.undim(now = 100_000L, lastTouch = 100_000L - WindowWake.UNDIM_REPEAT_MS),
        )
        assertEquals(
            WindowWake.Undim.TOUCH,
            WindowWake.undim(now = 100_000L, lastTouch = 100_000L - WindowWake.NO_DIM_BEFORE_MS + 1),
        )
    }

    @Test
    fun inputWithinASecondOfATouchDoesNothingMore() {
        assertEquals(WindowWake.Undim.NONE, WindowWake.undim(now = 100_000L, lastTouch = 100_000L))
        assertEquals(
            WindowWake.Undim.NONE,
            WindowWake.undim(now = 100_000L, lastTouch = 100_000L - WindowWake.UNDIM_REPEAT_MS + 1),
        )
    }

    @Test
    fun noScreenCanHaveDimmedBeforeTheWaitStops() {
        // Android's shortest timeout, 15 s, dims for at most its last fifth: not before 12 s.
        assertTrue(WindowWake.NO_DIM_BEFORE_MS <= 12_000L)
        assertTrue(WindowWake.UNDIM_REPEAT_MS < WindowWake.NO_DIM_BEFORE_MS)
    }

    @Test
    fun touchesGoingDownScrollsAndGamepadsStartInput() {
        assertTrue(WindowWake.startsInput(MotionEvent.ACTION_DOWN, joystick = false))
        assertTrue(WindowWake.startsInput(MotionEvent.ACTION_SCROLL, joystick = false))
        assertTrue(WindowWake.startsInput(MotionEvent.ACTION_MOVE, joystick = true))
    }

    @Test
    fun theRestOfATouchFollowsItsDown() {
        assertFalse(WindowWake.startsInput(MotionEvent.ACTION_MOVE, joystick = false))
        assertFalse(WindowWake.startsInput(MotionEvent.ACTION_UP, joystick = false))
    }

    @Test
    fun hyperOsAndMiuiAreToldByTheirOwnProperties() {
        assertTrue(WindowWake.windowsSleepWithPhone(mapOf("ro.mi.os.version.name" to "OS2.0")::get))
        assertTrue(WindowWake.windowsSleepWithPhone(mapOf("ro.miui.ui.version.name" to "V140")::get))
    }

    @Test
    fun otherRomsAreNot() {
        // A Xiaomi phone on another ROM has neither; an unset property reads as blank.
        assertFalse(WindowWake.windowsSleepWithPhone { null })
        assertFalse(WindowWake.windowsSleepWithPhone { "" })
        assertFalse(WindowWake.windowsSleepWithPhone(mapOf("ro.product.brand" to "POCO")::get))
    }
}
