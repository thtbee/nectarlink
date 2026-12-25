// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.tasks

import android.content.Context
import android.text.format.DateFormat
import java.text.SimpleDateFormat
import java.time.Instant
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.ZoneId
import java.time.temporal.ChronoUnit
import java.util.Date
import java.util.Locale

/** How a task's time is picked and written: short, and with the day only when it isn't today. */
internal object TaskTimes {
    /** Within this many minutes a time stands out. */
    private const val SOON_MINUTES = 60L

    enum class Tone { Later, Soon, Overdue }

    /** The time [task] shows: when it reminds again if it's snoozed, else its own. */
    fun shown(task: DeskTask, zone: ZoneId): LocalDateTime? =
        task.snoozedUntil?.let { Instant.ofEpochMilli(it).atZone(zone).toLocalDateTime() } ?: task.due

    fun tone(due: LocalDateTime, now: LocalDateTime): Tone {
        val minutes = ChronoUnit.MINUTES.between(now.truncatedTo(ChronoUnit.MINUTES), due.truncatedTo(ChronoUnit.MINUTES))
        return when {
            minutes < 0 -> Tone.Overdue
            minutes <= SOON_MINUTES -> Tone.Soon
            else -> Tone.Later
        }
    }

    /** [time] on [day], or when that has passed, the next time the clock shows it. */
    fun pick(day: LocalDate, time: LocalTime, now: LocalDateTime): LocalDateTime {
        val today = now.toLocalDate()
        return listOf(day, today).map { it.atTime(time) }.firstOrNull { it.isAfter(now) } ?: today.plusDays(1).atTime(time)
    }

    /** The day before the time: none today, the weekday in the coming week, else the date. */
    fun daySkeleton(day: LocalDate, today: LocalDate): String = when {
        day == today -> ""
        day.isAfter(today) && day.isBefore(today.plusDays(7)) -> "EEE"
        else -> "MMMd"
    }

    fun text(context: Context, locale: Locale, due: LocalDateTime, now: LocalDateTime): String {
        val time = if (DateFormat.is24HourFormat(context)) "Hmm" else "hmm"
        val pattern = DateFormat.getBestDateTimePattern(locale, daySkeleton(due.toLocalDate(), now.toLocalDate()) + time)
        return SimpleDateFormat(pattern, locale).format(Date.from(due.atZone(ZoneId.systemDefault()).toInstant()))
    }
}
