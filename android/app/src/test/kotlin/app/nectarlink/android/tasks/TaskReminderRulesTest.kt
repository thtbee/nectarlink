// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.tasks

import app.nectarlink.android.tasks.TaskReminderRules.Trigger
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.ZoneId
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** When tasks remind (#1470): once each, on the wall's time, through restarts, travel and a clock set by hand. */
class TaskReminderRulesTest {
    private val berlin = ZoneId.of("Europe/Berlin")
    private val london = ZoneId.of("Europe/London")
    private val tokyo = ZoneId.of("Asia/Tokyo")
    private val due = LocalDateTime.of(2026, 12, 22, 14, 30)
    private val minute = 60_000L

    private fun ms(at: LocalDateTime, zone: ZoneId = berlin) = at.atZone(zone).toInstant().toEpochMilli()

    private val now = ms(due)
    private val task = DeskTask("a", "Meeting", due = due)

    private fun round(task: DeskTask, now: Long, trigger: Trigger = Trigger.Alarm, zone: ZoneId = berlin) =
        TaskReminderRules.round(listOf(task), now, zone, trigger)

    @Test
    fun itComesOnceAtItsTime() {
        assertEquals(now, TaskReminderRules.next(listOf(task), berlin))
        assertTrue(round(task, now - 1).come.isEmpty())
        val first = round(task, now)
        val come = first.come.single()
        assertFalse(come.late)
        assertTrue(come.task.alerting)
        assertNull(come.task.ringingSince)
        assertNull(TaskReminderRules.next(first.tasks, berlin))
        for (trigger in Trigger.entries) assertTrue(round(first.tasks.single(), now + minute, trigger).come.isEmpty())
    }

    @Test
    fun oneMissedWhileThePhoneWasOffShowsOnceAndDoesNotRing() {
        val hoursLater = now + 5 * 60 * minute
        val missed = round(task.copy(ring = true), hoursLater, Trigger.Restart)
        assertTrue(missed.come.single().late)
        assertNull(missed.come.single().task.ringingSince)
        assertTrue(round(missed.tasks.single(), hoursLater, Trigger.Restart).come.isEmpty())
        // Android held the alarm back while the phone slept: late, but still the alarm.
        val slow = round(task.copy(ring = true), now + 40 * minute, Trigger.Alarm).come.single()
        assertTrue(slow.late)
        assertEquals(now + 40 * minute, slow.task.ringingSince)
        // A restart just then isn't a miss.
        assertEquals(now + minute, round(task.copy(ring = true), now + minute, Trigger.Restart).come.single().task.ringingSince)
    }

    @Test
    fun ringingEndsByItselfAndTheReminderStays() {
        val ringing = round(task.copy(ring = true), now).tasks.single()
        assertEquals(now + TaskReminderRules.RING_MS, TaskReminderRules.next(listOf(ringing), berlin))
        assertTrue(round(ringing, now + minute).quiet.isEmpty())
        val quiet = round(ringing, now + TaskReminderRules.RING_MS).quiet.single()
        assertNull(quiet.ringingSince)
        assertTrue(quiet.alerting)
        // A restart ended the sound; a clock set back would never end it.
        assertEquals(1, round(ringing, now + minute, Trigger.Restart).quiet.size)
        assertEquals(1, round(ringing, now - 60 * minute, Trigger.Check).quiet.size)
    }

    @Test
    fun oneNobodyAnsweredShowsAgainAfterARestart() {
        val showing = round(task, now).tasks.single()
        assertEquals(listOf(showing), round(showing, now + minute, Trigger.Restart).quiet)
        assertTrue(round(showing, now + minute, Trigger.Check).quiet.isEmpty())
        assertTrue(round(TaskReminderRules.answered(showing), now + minute, Trigger.Restart).quiet.isEmpty())
    }

    @Test
    fun theTimeIsTheOneOnTheWallWhereverThePhoneIs() {
        assertEquals(60 * minute, ms(due, london) - ms(due, berlin))
        // Landed in Tokyo: half past two there is long over, so it comes now, once.
        val flown = round(task, now - 60 * minute, Trigger.Check, tokyo)
        assertTrue(flown.come.single().late)
        // West again, and it's before half past two: not a second time.
        assertNull(TaskReminderRules.next(flown.tasks, london))
        // It had come in Berlin; in London it's half past one again.
        assertTrue(round(round(task, now).tasks.single(), now, Trigger.Check, london).come.isEmpty())
    }

    @Test
    fun summerTimeMovesAnHourThatIsNotThere() {
        val skipped = DeskTask("a", "x", due = LocalDateTime.of(2027, 3, 28, 2, 30))
        assertEquals(ms(LocalDateTime.of(2027, 3, 28, 3, 30)), TaskReminderRules.next(listOf(skipped), berlin))
    }

    @Test
    fun snoozeComesAgainInTenMinutesEvenWhenTheClockIsSetBack() {
        val alerting = round(task, now).tasks.single()
        val snoozed = TaskReminderRules.snoozed(alerting, now)
        assertFalse(snoozed.alerting)
        assertEquals(now + 10 * minute, TaskReminderRules.next(listOf(snoozed), berlin))
        assertEquals(1, round(snoozed, now + 10 * minute).come.size)
        val back = now - 120 * minute
        val moved = round(snoozed, back, Trigger.Check).tasks
        assertEquals(back + 10 * minute, TaskReminderRules.next(moved, berlin))
        // Nothing to snooze once it's answered.
        val answered = TaskReminderRules.answered(alerting)
        assertEquals(answered, TaskReminderRules.snoozed(answered, now))
    }

    @Test
    fun aDoneTaskIsQuietAndUntickingDoesNotMakeUpForIt() {
        val done = TaskReminderRules.ticked(round(task.copy(ring = true), now).tasks.single(), now)
        assertFalse(done.alerting)
        assertNull(TaskReminderRules.next(listOf(done), berlin))
        val early = TaskReminderRules.ticked(task, now - 60 * minute)
        // Unticked in time, it still reminds; after its time, it doesn't.
        assertEquals(now, TaskReminderRules.next(listOf(TaskReminderRules.unticked(early, now - minute, berlin)), berlin))
        assertNull(TaskReminderRules.next(listOf(TaskReminderRules.unticked(early, now + minute, berlin)), berlin))
    }

    @Test
    fun aNewTimeStartsAfreshAndTheSameOneDoesNot() {
        val over = TaskReminderRules.answered(round(task, now).tasks.single())
        assertNull(TaskReminderRules.next(listOf(TaskReminderRules.timed(over, due, ring = true)), berlin))
        val later = due.plusHours(1)
        assertEquals(ms(later), TaskReminderRules.next(listOf(TaskReminderRules.timed(over, later, ring = false)), berlin))
        val none = TaskReminderRules.timed(over, null, ring = true)
        assertNull(none.due)
        assertFalse(none.ring)
    }

    @Test
    fun theSoonestTimeIsNext() {
        val tasks = listOf(task.copy(id = "b", due = due.plusHours(2)), task, DeskTask("c", "no time"))
        assertEquals(now, TaskReminderRules.next(tasks, berlin))
        assertNull(TaskReminderRules.next(listOf(DeskTask("c", "no time")), berlin))
    }

    @Test
    fun aPickedTimeIsNeverInThePast() {
        val at = LocalDateTime.of(2026, 12, 22, 15, 0)
        val today = at.toLocalDate()
        assertEquals(today.atTime(16, 0), TaskTimes.pick(today, LocalTime.of(16, 0), at))
        assertEquals(today.plusDays(1).atTime(9, 0), TaskTimes.pick(today, LocalTime.of(9, 0), at))
        assertEquals(today.plusDays(1).atTime(16, 0), TaskTimes.pick(today.plusDays(1), LocalTime.of(16, 0), at))
        // An old task's time, changed to later today.
        assertEquals(today.atTime(16, 0), TaskTimes.pick(today.minusDays(3), LocalTime.of(16, 0), at))
    }

    @Test
    fun aTimeSaysItsDayOnlyWhenItIsNotToday() {
        val today = LocalDate.of(2026, 12, 22)
        assertEquals("", TaskTimes.daySkeleton(today, today))
        assertEquals("EEE", TaskTimes.daySkeleton(today.plusDays(6), today))
        assertEquals("MMMd", TaskTimes.daySkeleton(today.plusDays(7), today))
        assertEquals("MMMd", TaskTimes.daySkeleton(today.minusDays(1), today))
        assertEquals(TaskTimes.Tone.Later, TaskTimes.tone(due, due.minusMinutes(61)))
        assertEquals(TaskTimes.Tone.Soon, TaskTimes.tone(due, due.plusSeconds(40)))
        assertEquals(TaskTimes.Tone.Overdue, TaskTimes.tone(due, due.plusMinutes(1)))
    }
}
