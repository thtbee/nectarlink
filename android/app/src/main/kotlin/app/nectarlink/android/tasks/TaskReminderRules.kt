// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.tasks

import java.time.LocalDateTime
import java.time.ZoneId

/**
 * When the Desk clock's tasks remind (#1470), apart from Android's alarms. A task's time is
 * what the clock on the wall says ([DeskTask.due]), so 14:30 stays 14:30 after a flight or
 * when the phone's clock is set. Each time reminds once, however late it's noticed.
 */
internal object TaskReminderRules {
    const val SNOOZE_MS = 10 * 60_000L

    /** Rings no longer than this with nobody there; the reminder then stays, quietly. */
    const val RING_MS = 10 * 60_000L

    /** Later than this it was missed, not just slow. */
    const val LATE_MS = 5 * 60_000L

    /** Why the reminders are looked at. */
    enum class Trigger {
        /** The alarm set for one. However late Android made it, that's the reminder. */
        Alarm,

        /** The phone restarted or the app was updated: what rang then no longer does. */
        Restart,

        /** The app started, or the clock, the time zone or the alarm permission changed. */
        Check,
    }

    /** A reminder that has come: [late] when it was missed at its time. */
    data class Come(val task: DeskTask, val late: Boolean)

    /** The list after a look at it, what has [come], and what shows on without a sound. */
    data class Round(val tasks: List<DeskTask>, val come: List<Come>, val quiet: List<DeskTask>)

    /** When [task] reminds next, or null. */
    fun at(task: DeskTask, zone: ZoneId): Long? = when {
        task.done -> null
        task.snoozedUntil != null -> task.snoozedUntil
        task.reminded -> null
        else -> task.due?.epoch(zone)
    }

    /** When there's next something to do: a reminder, or ringing that ends. */
    fun next(tasks: List<DeskTask>, zone: ZoneId): Long? =
        tasks.mapNotNull { task -> listOfNotNull(at(task, zone), task.ringingSince?.plus(RING_MS)).minOrNull() }.minOrNull()

    /**
     * What has come by [now]. One missed while the phone was off comes once, and only shows:
     * a task that rings doesn't start hours later, just because the phone was turned on.
     */
    fun round(tasks: List<DeskTask>, now: Long, zone: ZoneId, trigger: Trigger): Round {
        val come = mutableListOf<Come>()
        val quiet = mutableListOf<DeskTask>()
        val after = tasks.map { was ->
            // The clock was set back: a snooze is never longer than a snooze.
            val task = if ((was.snoozedUntil ?: 0L) - now > SNOOZE_MS) was.copy(snoozedUntil = now + SNOOZE_MS) else was
            val at = at(task, zone)
            when {
                at != null && at <= now -> {
                    val late = now - at > LATE_MS
                    val rings = task.ring && (!late || trigger == Trigger.Alarm)
                    task.copy(reminded = true, snoozedUntil = null, alerting = true, ringingSince = if (rings) now else null)
                        .also { come += Come(it, late) }
                }
                task.ringingSince != null && (trigger == Trigger.Restart || now - task.ringingSince !in 0 until RING_MS) ->
                    task.copy(ringingSince = null).also { quiet += it }
                // Its notification went with the restart, and nobody has seen it yet.
                task.alerting && trigger == Trigger.Restart -> task.also { quiet += it }
                else -> task
            }
        }
        return Round(after, come, quiet)
    }

    /** [task] with a new time (or none), which starts afresh; the same time keeps what happened to it. */
    fun timed(task: DeskTask, due: LocalDateTime?, ring: Boolean): DeskTask {
        val rings = ring && due != null
        return if (due == task.due) {
            task.copy(ring = rings)
        } else {
            answered(task).copy(due = due, ring = rings, reminded = false, snoozedUntil = null)
        }
    }

    /** Its reminder was seen: it no longer shows or rings. */
    fun answered(task: DeskTask): DeskTask = task.copy(alerting = false, ringingSince = null)

    /** Again in [SNOOZE_MS], if its reminder still shows. */
    fun snoozed(task: DeskTask, now: Long): DeskTask =
        if (task.alerting && !task.done) answered(task).copy(snoozedUntil = now + SNOOZE_MS) else task

    /** Ticked, with its reminder: done tasks don't remind. */
    fun ticked(task: DeskTask, now: Long): DeskTask =
        answered(task).copy(done = true, doneAt = now, snoozedUntil = null)

    /** To do again. A time that passed while it was done isn't made up for. */
    fun unticked(task: DeskTask, now: Long, zone: ZoneId): DeskTask {
        val passed = task.due != null && task.due.epoch(zone) <= now
        return task.copy(done = false, doneAt = null, reminded = task.reminded || passed)
    }

    fun LocalDateTime.epoch(zone: ZoneId): Long = atZone(zone).toInstant().toEpochMilli()
}
