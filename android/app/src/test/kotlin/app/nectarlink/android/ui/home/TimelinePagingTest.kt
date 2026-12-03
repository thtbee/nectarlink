// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import app.nectarlink.core.TimelineEntry
import app.nectarlink.core.TimelineKind
import org.junit.Assert.assertEquals
import org.junit.Test

/** The timeline dialog's keys are entry ids, and a repeated key crashes the app (#907, #918). */
class TimelinePagingTest {
    private fun entry(id: Long) = TimelineEntry(
        id = id,
        kind = TimelineKind.LINK,
        deviceId = "pc",
        deviceName = "Desk",
        incoming = true,
        timestamp = 1_700_000_000L - id,
        title = "",
        detail = "",
        target = "",
        sizeBytes = 0uL,
        durationSecs = 0uL,
        refId = null,
        clipAvailable = false,
        imageDataUrl = null,
    )

    private fun entries(ids: LongRange) = ids.map(::entry)

    @Test
    fun aPageAppendedTwiceAddsItsEntriesOnce() {
        val first = entries(1L..100L)
        val next = entries(101L..200L)
        val once = appendTimelinePage(first, next)
        assertEquals((1L..200L).toList(), appendTimelinePage(once, next).map { it.id })
    }

    @Test
    fun aPageThatOverlapsWhatIsShownKeepsEachEntryOnce() {
        // A new row before the offset moves every later one down a place.
        val shown = entries(1L..100L)
        val shifted = entries(100L..199L)
        val ids = appendTimelinePage(shown, shifted).map { it.id }
        assertEquals((1L..199L).toList(), ids)
    }

    @Test
    fun repeatsInsideOnePageAreDroppedToo() {
        val ids = appendTimelinePage(entries(1L..2L), listOf(entry(3), entry(3), entry(4))).map { it.id }
        assertEquals(listOf(1L, 2L, 3L, 4L), ids)
    }
}
