// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.tasks

import androidx.compose.runtime.Immutable
import java.time.Instant
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.ZoneId

/** One task on the Desk clock's list (#1470). It stays on this phone. */
@Immutable
data class DeskTask(
    val id: String,
    val text: String,
    val done: Boolean = false,
    /** When it was ticked (UTC, ms), for the order of the done ones and clearing them daily. */
    val doneAt: Long? = null,
    /** When to remind, as the clock on the wall shows it; null for no reminder. */
    val due: LocalDateTime? = null,
    /** Whether it rings until it's stopped, instead of one short sound. */
    val ring: Boolean = false,
    /** The reminder for [due] has come. */
    val reminded: Boolean = false,
    /** It comes again then (UTC, ms). */
    val snoozedUntil: Long? = null,
    /** Its reminder shows, and waits for an answer. */
    val alerting: Boolean = false,
    /** Ringing since then (UTC, ms); null when it isn't. */
    val ringingSince: Long? = null,
) {
    /** Without the text: what a person writes here never ends up in a log or a crash report. */
    override fun toString(): String = "DeskTask($id)"
}

/** A task taken off the list and where it was, so Undo can put it back. */
@Immutable
internal data class RemovedTask(val index: Int, val task: DeskTask)

/**
 * What can be done with the list, apart from its storage and its look. The list keeps the
 * order the user gave it; [ordered] is how it's shown, with the done ones at the end.
 */
internal object DeskTaskRules {
    const val MAX_TEXT = 200

    /** Done tasks go at this hour when they're cleared each day: past midnight, before the morning. */
    val CLEAR_AT: LocalTime = LocalTime.of(4, 0)

    private val BLANKS = Regex("[\\s\\p{Cc}]+")

    /** [raw] as one line of at most [MAX_TEXT] characters, or empty when nothing is left. */
    fun clean(raw: String): String {
        val line = raw.replace(BLANKS, " ").trim()
        if (line.length <= MAX_TEXT) return line
        // An emoji is two chars: never cut one in half.
        val end = if (line[MAX_TEXT - 1].isHighSurrogate()) MAX_TEXT - 1 else MAX_TEXT
        return line.substring(0, end).trimEnd()
    }

    /** Open tasks in the user's order, then the done ones, the last ticked first. */
    fun ordered(tasks: List<DeskTask>): List<DeskTask> {
        val (done, open) = tasks.partition { it.done }
        return open + done.sortedByDescending { it.doneAt ?: 0L }
    }

    fun added(tasks: List<DeskTask>, task: DeskTask): List<DeskTask> =
        if (task.text.isEmpty() || tasks.any { it.id == task.id }) tasks else tasks + task

    /** Ticks [id], or unticks it. */
    fun toggled(tasks: List<DeskTask>, id: String, now: Long, zone: ZoneId): List<DeskTask> = changed(tasks, id) {
        if (it.done) TaskReminderRules.unticked(it, now, zone) else TaskReminderRules.ticked(it, now)
    }

    /** The list with [id] changed by [change]. */
    fun changed(tasks: List<DeskTask>, id: String, change: (DeskTask) -> DeskTask): List<DeskTask> =
        tasks.map { if (it.id == id) change(it) else it }

    /** [id] with a new [text], time ([due]) and [ring]; an empty text changes nothing. */
    fun edited(tasks: List<DeskTask>, id: String, text: String, due: LocalDateTime?, ring: Boolean): List<DeskTask> {
        val clean = clean(text)
        return if (clean.isEmpty()) tasks else changed(tasks, id) { TaskReminderRules.timed(it.copy(text = clean), due, ring) }
    }

    /** The open tasks in the order of [openIds]; any it doesn't name follow, then the done ones. */
    fun reordered(tasks: List<DeskTask>, openIds: List<String>): List<DeskTask> {
        val (done, open) = tasks.partition { it.done }
        val place = openIds.withIndex().associate { (index, id) -> id to index }
        return open.sortedBy { place[it.id] ?: Int.MAX_VALUE } + done
    }

    /** [id] moved [by] places among the open tasks, as far as there is room. */
    fun moved(tasks: List<DeskTask>, id: String, by: Int): List<DeskTask> {
        val open = tasks.filterNot { it.done }.map { it.id }.toMutableList()
        val from = open.indexOf(id)
        if (from < 0) return tasks
        val to = (from + by).coerceIn(0, open.lastIndex)
        if (to == from) return tasks
        open.add(to, open.removeAt(from))
        return reordered(tasks, open)
    }

    /** The tasks [gone] says go, and where they were. */
    fun removed(tasks: List<DeskTask>, gone: (DeskTask) -> Boolean): List<RemovedTask> =
        tasks.withIndex().filter { gone(it.value) }.map { RemovedTask(it.index, it.value) }

    /** [removed] back where they were, without the reminder they showed; one that's on the list again is left alone. */
    fun restored(tasks: List<DeskTask>, removed: List<RemovedTask>): List<DeskTask> {
        val back = tasks.toMutableList()
        for ((index, task) in removed.sortedBy { it.index }) {
            if (back.none { it.id == task.id }) back.add(index.coerceAtMost(back.size), TaskReminderRules.answered(task))
        }
        return back
    }

    /** Without the tasks ticked before the last [CLEAR_AT] in [zone]. */
    fun clearedDaily(tasks: List<DeskTask>, now: Long, zone: ZoneId): List<DeskTask> {
        val at = Instant.ofEpochMilli(now).atZone(zone)
        val today = at.toLocalDate().atTime(CLEAR_AT).atZone(zone)
        val last = if (at.isBefore(today)) at.toLocalDate().minusDays(1).atTime(CLEAR_AT).atZone(zone) else today
        val before = last.toInstant().toEpochMilli()
        return if (tasks.none { it.clearable(before) }) tasks else tasks.filterNot { it.clearable(before) }
    }

    private fun DeskTask.clearable(before: Long): Boolean = done && (doneAt ?: 0L) < before
}
