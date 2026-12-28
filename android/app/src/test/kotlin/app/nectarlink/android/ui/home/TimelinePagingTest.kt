// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import app.nectarlink.android.ui.history.readTimeline
import app.nectarlink.core.TimelineEntry
import app.nectarlink.core.TimelineKind
import app.nectarlink.core.TimelinePage
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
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

    /** One phone's screen on another isn't called what a PC's mirroring is. */
    @Test
    fun aScreenOnAnotherPhoneHasItsOwnWords() {
        val session = entry(1).copy(kind = TimelineKind.SESSION, title = "Screen mirroring", target = "mirror")
        assertNull(sessionName(session))
        assertEquals(app.nectarlink.android.R.string.timeline_their_screen, sessionName(session.copy(target = "phone_screen")))
        assertEquals(
            app.nectarlink.android.R.string.timeline_your_screen,
            sessionName(session.copy(target = "phone_screen", incoming = false)),
        )
    }

    @Test
    fun repeatsInsideOnePageAreDroppedToo() {
        val ids = appendTimelinePage(entries(1L..2L), listOf(entry(3), entry(3), entry(4))).map { it.id }
        assertEquals(listOf(1L, 2L, 3L, 4L), ids)
    }

    @Test
    fun afterAChangeItsReadAgainAsFarAsItWasShown() = runBlocking {
        val all = entries(1L..250L)
        val page = { offset: UInt ->
            val items = all.drop(offset.toInt()).take(100)
            TimelinePage(items = items, hasMore = offset.toInt() + items.size < all.size, total = all.size.toUInt())
        }
        val (first, moreAfterFirst) = readTimeline(1) { page(it) }!!
        assertEquals(100, first.size)
        assertTrue(moreAfterFirst)
        val (again, more) = readTimeline(200) { page(it) }!!
        assertEquals((1L..200L).toList(), again.map { it.id })
        assertTrue(more)
        assertEquals(250 to false, readTimeline(1_000) { page(it) }!!.let { it.first.size to it.second })
        assertNull(readTimeline(1) { null })
    }
}
