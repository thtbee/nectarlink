// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import app.nectarlink.core.TimelineEntry
import app.nectarlink.core.TimelineKind
import java.text.DateFormat
import java.util.Calendar
import java.util.Date

/**
 * Whether a clip in the timeline is a picture. The core leaves pictures out of the
 * page (#1621); the detail names the image's type, also for a picture no longer
 * in history.
 */
internal fun isPictureClip(entry: TimelineEntry): Boolean =
    entry.kind == TimelineKind.CLIP &&
        (entry.imageDataUrl != null || entry.detail.startsWith("image", ignoreCase = true))

/** What a timeline entry shows as its title: a note's text, which it keeps in `detail` (#698). */
internal fun timelineTitle(entry: TimelineEntry): String =
    if (entry.kind == TimelineKind.MESSAGE) entry.detail else entry.title

/**
 * [page] after [shown], each entry once: paging by offset repeats a row when
 * the timeline changed between pages, and the list's keys must be unique.
 */
internal fun appendTimelinePage(shown: List<TimelineEntry>, page: List<TimelineEntry>): List<TimelineEntry> {
    val ids = shown.mapTo(HashSet()) { it.id }
    return shown + page.filter { ids.add(it.id) }
}

/** The day each of [entries] belongs under: today, yesterday, or its date. */
internal fun timelineDayLabels(
    entries: List<TimelineEntry>,
    todayLabel: String,
    yesterdayLabel: String,
): List<String> {
    if (entries.isEmpty()) return emptyList()
    val nowCal = Calendar.getInstance()
    val nowYear = nowCal.get(Calendar.YEAR)
    val nowDay = nowCal.get(Calendar.DAY_OF_YEAR)
    val itemCal = Calendar.getInstance()
    val fmt = DateFormat.getDateInstance(DateFormat.MEDIUM)
    val date = Date()
    return entries.map { entry ->
        val ms = entry.timestamp * 1000L
        itemCal.timeInMillis = ms
        val sameYear = nowYear == itemCal.get(Calendar.YEAR)
        val dayDiff = if (sameYear) nowDay - itemCal.get(Calendar.DAY_OF_YEAR) else -1
        when {
            sameYear && dayDiff == 0 -> todayLabel
            sameYear && dayDiff == 1 -> yesterdayLabel
            else -> {
                date.time = ms
                fmt.format(date)
            }
        }
    }
}

internal fun timelineDayLabel(timestampSecs: Long, todayLabel: String, yesterdayLabel: String): String {
    val nowCal = Calendar.getInstance()
    val itemCal = Calendar.getInstance().apply { timeInMillis = timestampSecs * 1000L }
    val sameYear = nowCal.get(Calendar.YEAR) == itemCal.get(Calendar.YEAR)
    val dayDiff = if (sameYear) nowCal.get(Calendar.DAY_OF_YEAR) - itemCal.get(Calendar.DAY_OF_YEAR) else -1
    return when {
        sameYear && dayDiff == 0 -> todayLabel
        sameYear && dayDiff == 1 -> yesterdayLabel
        else -> DateFormat.getDateInstance(DateFormat.MEDIUM).format(Date(timestampSecs * 1000L))
    }
}
