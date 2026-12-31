// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import app.nectarlink.android.R
import app.nectarlink.core.TimelineEntry
import app.nectarlink.core.TimelineKind
import app.nectarlink.core.timelineFileDetail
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

/** What the core noted about a file, in the phone's language; `null` when that's only that it's a file. */
@Composable
internal fun timelineFileNote(entry: TimelineEntry): String? {
    val detail = when (entry.kind) {
        TimelineKind.FILE, TimelineKind.PHOTO, TimelineKind.RECORDING -> timelineFileDetail(entry.detail)
        else -> null
    } ?: return null
    val count = detail.count.toInt()
    val all = detail.partlyOf
    return listOfNotNull(
        when {
            detail.folder -> stringResource(R.string.timeline_detail_folder)
            detail.recording -> stringResource(R.string.timeline_detail_recording)
            detail.document -> stringResource(R.string.timeline_detail_document)
            else -> null
        },
        when {
            all != null -> stringResource(R.string.timeline_detail_partly, count, all.toInt())
            detail.document || (detail.recording && count == 0) -> null
            detail.recording -> pluralStringResource(R.plurals.recorder_markers_count, count, count)
            detail.folder || count > 1 -> pluralStringResource(R.plurals.transfer_files, count, count)
            else -> null
        },
        "LocalSend".takeIf { detail.localsend },
    ).joinToString(" · ").ifEmpty { null }
}

/** What a timeline entry shows as its title. */
@Composable
internal fun entryTitle(entry: TimelineEntry): String = sessionName(entry)?.let { stringResource(it) } ?: timelineTitle(entry)

/** One phone's screen on another in this phone's language; null for what the core's own title says. */
@StringRes
internal fun sessionName(entry: TimelineEntry): Int? = when {
    entry.kind != TimelineKind.SESSION || entry.target != "phone_screen" -> null
    entry.incoming -> R.string.timeline_their_screen
    else -> R.string.timeline_your_screen
}

/** The title the core gave [entry]: a note's text, which it keeps in `detail` (#698). */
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
