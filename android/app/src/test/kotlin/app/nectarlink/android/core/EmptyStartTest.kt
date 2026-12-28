// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.core.Transfer
import app.nectarlink.core.TransferDirection
import app.nectarlink.core.TransferStatus
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/** Start empty (#1810): once for each time the app was closed, and only what was chosen. */
class EmptyStartTest {

    @Test
    fun aNewProcessStartsEmptyOnceAndOpeningTheAppAgainDoesnt() {
        val start = EmptyStart()
        val close = checkNotNull(start.due())
        start.done(close)
        // The core stops in the background and starts as the app is opened again.
        assertNull(start.due())
        assertNull(start.due())
    }

    @Test
    fun quitMakesTheNextStartANewOne() {
        val start = EmptyStart()
        start.done(checkNotNull(start.due()))
        start.closed()
        start.done(checkNotNull(start.due()))
        assertNull(start.due())
    }

    @Test
    fun aStartThatFailedLeavesItForTheNext() {
        val start = EmptyStart()
        assertNotNull(start.due())
        assertNotNull(start.due())
    }

    @Test
    fun quitWhileTheCoreIsStartingIsntMissed() {
        val start = EmptyStart()
        val close = checkNotNull(start.due())
        start.closed()
        start.done(close)
        assertNotNull(start.due())
    }

    @Test
    fun nothingIsChosenByDefaultAndUnknownWordsChooseNothing() {
        assertEquals(emptySet<StartEmptyKind>(), StartEmptyKind.read(null))
        assertEquals(emptySet<StartEmptyKind>(), StartEmptyKind.read(""))
        assertEquals(setOf(StartEmptyKind.CHATS), StartEmptyKind.read("photos,chats,all"))
        val all = StartEmptyKind.entries.toSet()
        assertEquals("clipboard,transfers,chats,timeline", StartEmptyKind.write(all))
        assertEquals(all, StartEmptyKind.read(StartEmptyKind.write(all)))
    }

    @Test
    fun theCoreIsToldEachKindByItself() {
        val none = emptySet<StartEmptyKind>().forCore()
        assertFalse(none.clipboard || none.transfers || none.chats || none.timeline)
        for (kind in StartEmptyKind.entries) {
            val one = setOf(kind).forCore()
            assertEquals(
                StartEmptyKind.entries.map { it == kind },
                listOf(one.clipboard, one.transfers, one.chats, one.timeline),
            )
        }
    }

    private fun transfer(id: String, status: TransferStatus) = Transfer(
        id = id,
        deviceId = "pc",
        direction = TransferDirection.INCOMING,
        names = listOf(id),
        files = 1u,
        total = 4uL,
        done = 4uL,
        status = status,
        recording = false,
        markers = emptyList(),
        openOnArrival = false,
        shareOnArrival = false,
    )

    @Test
    fun whatTheLastSessionShowedIsGoneButNotWhatIsUnderWay() {
        val state = CoreState(
            transfers = listOf(transfer("done", TransferStatus.Done(saved = emptyList())), transfer("waits", TransferStatus.Waiting)),
            timelineTotal = 7u,
            timelineHasMore = true,
        )
        assertSame(state, state.withoutHistory(emptySet()))

        val emptied = state.withoutHistory(StartEmptyKind.entries.toSet())
        assertEquals(listOf("waits"), emptied.transfers.map { it.id })
        assertEquals(0u, emptied.timelineTotal)
        assertFalse(emptied.timelineHasMore)

        assertEquals(2, state.withoutHistory(setOf(StartEmptyKind.CHATS)).transfers.size)
        assertTrue(state.withoutHistory(setOf(StartEmptyKind.CHATS)).timeline.isEmpty())
    }
}
