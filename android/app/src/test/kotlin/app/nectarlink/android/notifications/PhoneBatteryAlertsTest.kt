// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import app.nectarlink.android.notifications.PhoneBatteryAlerts.Alert
import app.nectarlink.android.notifications.PhoneBatteryAlerts.Decision
import app.nectarlink.android.notifications.PhoneBatteryAlerts.LOWER_RECOVERY
import app.nectarlink.android.notifications.PhoneBatteryAlerts.SNOOZE_MS
import app.nectarlink.android.notifications.PhoneBatteryAlerts.UPPER_DROP
import app.nectarlink.android.notifications.PhoneBatteryAlerts.Watch
import app.nectarlink.android.notifications.PhoneBatteryAlerts.decide
import app.nectarlink.android.notifications.PhoneBatteryAlerts.isNightHour
import app.nectarlink.android.notifications.PhoneBatteryAlerts.snooze
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The phone's own charging limit alerts (#1219): when they come, when they don't repeat, and snooze. */
class PhoneBatteryAlertsTest {
    private val nothing = Decision()

    /** A report at [level], on a charger or not, with the default limits (80 and 20) unless given. */
    private fun Watch.report(
        level: Int,
        powered: Boolean,
        now: Long = 0L,
        unplugAt: Int? = 80,
        plugInAt: Int? = 20,
    ): Decision = decide(level, powered, unplugAt, plugInAt, now, this)

    /** A watch that has seen one ordinary report already, so the next one can be news. */
    private fun seen(): Watch = Watch().also { it.report(50, powered = false) }

    @Test
    fun reachingTheUpperLimitOnAChargerIsSaidOnce() {
        val w = seen()
        assertEquals(nothing, w.report(79, powered = true))
        assertEquals(Decision(Alert.Unplug(80)), w.report(80, powered = true))
        // Charging on past it, or holding there, isn't news.
        assertEquals(nothing, w.report(81, powered = true))
        assertEquals(nothing, w.report(80, powered = true))
    }

    @Test
    fun aPhoneHoldingAtItsLimitDoesntRepeatTheAlert() {
        val w = seen()
        assertEquals(Decision(Alert.Unplug(80)), w.report(80, powered = true))
        // Trickle charging wobbles 80, 79, 80 for hours.
        for (level in listOf(79, 80, 78, 80, 76, 80)) {
            assertEquals("at $level", nothing, w.report(level, powered = true))
        }
        // Down UPPER_DROP under the limit on the charger, it starts afresh.
        assertEquals(Decision(clearUpper = true), w.report(80 - UPPER_DROP, powered = true))
        assertEquals(Decision(Alert.Unplug(80)), w.report(80, powered = true))
    }

    @Test
    fun unpluggingClearsTheUpperAlertAndPluggingBackInPastItSaysItAgain() {
        val w = seen()
        assertEquals(Decision(Alert.Unplug(82)), w.report(82, powered = true))
        assertEquals(Decision(clearUpper = true), w.report(82, powered = false))
        assertEquals(Decision(Alert.Unplug(82)), w.report(82, powered = true))
    }

    @Test
    fun alreadyPastTheLimitWhenNectarLinkStartsIsntNews() {
        val w = Watch()
        assertEquals(nothing, w.report(90, powered = true))
        assertEquals(nothing, w.report(91, powered = true))
        // Off the charger and back on, it is.
        assertEquals(Decision(clearUpper = true), w.report(91, powered = false))
        assertEquals(Decision(Alert.Unplug(91)), w.report(91, powered = true))
    }

    @Test
    fun theLowerLimitIsSaidOnceEvenOnTheFirstReport() {
        assertEquals(Decision(Alert.PlugIn(18)), Watch().report(18, powered = false))
        val w = seen()
        assertEquals(nothing, w.report(21, powered = false))
        assertEquals(Decision(Alert.PlugIn(20)), w.report(20, powered = false))
        assertEquals(nothing, w.report(19, powered = false))
        assertEquals(nothing, w.report(12, powered = false))
    }

    @Test
    fun theLowerAlertComesBackOnlyAfterChargingOrRecovering() {
        val w = seen()
        assertEquals(Decision(Alert.PlugIn(20)), w.report(20, powered = false))
        // Wobbling just above the line off the charger doesn't re-arm it.
        assertEquals(nothing, w.report(21, powered = false))
        assertEquals(nothing, w.report(20, powered = false))
        // LOWER_RECOVERY past the limit does.
        assertEquals(Decision(clearLower = true), w.report(20 + LOWER_RECOVERY, powered = false))
        assertEquals(Decision(Alert.PlugIn(20)), w.report(20, powered = false))
        // And so does plugging in.
        assertEquals(Decision(clearLower = true), w.report(20, powered = true))
        assertEquals(Decision(Alert.PlugIn(19)), w.report(19, powered = false))
    }

    @Test
    fun eachLimitHasItsOwnSwitch() {
        val w = seen()
        assertEquals(nothing, w.report(95, powered = true, unplugAt = null))
        assertEquals(nothing, w.report(5, powered = false, plugInAt = null))
        assertEquals(nothing, w.report(50, powered = false, unplugAt = null, plugInAt = null))
    }

    @Test
    fun turningALimitOffTakesItsAlertAway() {
        val w = seen()
        assertEquals(Decision(Alert.Unplug(80)), w.report(80, powered = true))
        assertEquals(Decision(clearUpper = true), w.report(80, powered = true, unplugAt = null))
        val low = seen()
        assertEquals(Decision(Alert.PlugIn(15)), low.report(15, powered = false))
        assertEquals(Decision(clearLower = true), low.report(15, powered = false, plugInAt = null))
    }

    @Test
    fun aNewLimitStartsAfresh() {
        val w = seen()
        assertEquals(Decision(Alert.Unplug(82)), w.report(82, powered = true))
        // Raised to 85: what was said about 80 goes, and 85 is news when it gets there.
        assertEquals(Decision(clearUpper = true), w.report(82, powered = true, unplugAt = 85))
        assertEquals(nothing, w.report(84, powered = true, unplugAt = 85))
        assertEquals(Decision(Alert.Unplug(85)), w.report(85, powered = true, unplugAt = 85))
    }

    @Test
    fun snoozeRemindsOnceAfterFifteenMinutesIfStillAtTheLimit() {
        val w = seen()
        assertEquals(Decision(Alert.Unplug(80)), w.report(80, powered = true, now = 0L))
        snooze(1_000L, w)
        assertEquals(nothing, w.report(81, powered = true, now = 1_000L + SNOOZE_MS - 1))
        assertEquals(Decision(Alert.Unplug(81)), w.report(81, powered = true, now = 1_000L + SNOOZE_MS))
        // Once: no more after that, until snoozed again.
        assertEquals(nothing, w.report(82, powered = true, now = 1_000L + 3 * SNOOZE_MS))
        snooze(1_000L + 3 * SNOOZE_MS, w)
        assertEquals(Decision(Alert.Unplug(82)), w.report(82, powered = true, now = 1_000L + 4 * SNOOZE_MS))
    }

    @Test
    fun unchangedBatteryAfterSleepRemindsOnlyOnce() {
        val w = seen()
        w.report(80, powered = true, now = 0L)
        snooze(0L, w)
        assertEquals(false, w.reminderDue(SNOOZE_MS - 1))
        assertEquals(true, w.reminderDue(2 * SNOOZE_MS))
        assertEquals(Decision(Alert.Unplug(80)), w.report(80, powered = true, now = 2 * SNOOZE_MS))
        assertEquals(false, w.reminderDue(2 * SNOOZE_MS))
    }

    @Test
    fun unpluggingCancelsASnoozedReminder() {
        val w = seen()
        w.report(80, powered = true, now = 0L)
        snooze(0L, w)
        assertEquals(Decision(clearUpper = true), w.report(80, powered = false, now = 10L))
        assertNull(w.remindAt)
        assertEquals(nothing, w.report(70, powered = false, now = SNOOZE_MS))
    }

    @Test
    fun snoozeDoesNothingWithoutAnAlert() {
        val w = seen()
        snooze(0L, w)
        assertNull(w.remindAt)
    }

    @Test
    fun quietHoursRunFromTenAtNightToSevenInTheMorning() {
        for (hour in listOf(22, 23, 0, 3, 6)) assertTrue("$hour", isNightHour(hour))
        for (hour in listOf(7, 12, 18, 21)) assertFalse("$hour", isNightHour(hour))
    }

    @Test
    fun limitsAreOffByDefaultAndOnlyGoToPcsWhenAsked() {
        val defaults = BatteryLimits()
        assertFalse(defaults.enabled)
        assertNull(defaults.unplugAt)
        assertNull(defaults.plugInAt)
        assertNull(defaults.unplugAtForPc)

        val on = defaults.copy(enabled = true)
        assertEquals(80, on.unplugAt)
        assertEquals(20, on.plugInAt)
        assertEquals(80, on.unplugAtForPc)
        assertEquals(20, on.plugInAtForPc)
        assertNull(on.copy(alertPc = false).unplugAtForPc)
        assertNull(on.copy(alertPc = false).plugInAtForPc)
        assertNull(on.copy(upperOn = false).unplugAt)
        assertNull(on.copy(lowerOn = false).plugInAtForPc)
        assertTrue(80 in BatteryLimits.UPPER_CHOICES && 20 in BatteryLimits.LOWER_CHOICES)
    }

    @Test
    fun whereTheBatteryStandsAgainstTheLimits() {
        val on = BatteryLimits(enabled = true)
        assertEquals(BatteryLimits.Reached.Unplug, on.reached(80, powered = true))
        assertNull(on.reached(80, powered = false))
        assertNull(on.reached(79, powered = true))
        assertEquals(BatteryLimits.Reached.PlugIn, on.reached(20, powered = false))
        assertEquals(BatteryLimits.Reached.Critical, on.reached(BatteryLimits.CRITICAL_AT, powered = false))
        assertNull(on.reached(9, powered = true))
        assertNull(BatteryLimits().reached(5, powered = false))
    }
}
