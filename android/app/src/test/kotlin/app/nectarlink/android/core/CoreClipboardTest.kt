// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.app.Application
import app.nectarlink.android.R
import app.nectarlink.android.recorder.RecordingsStore
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** [CoreClipboard] across runs: what a stopped run left finds no node, and each start is a new run. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class CoreClipboardTest {

    private val context = RuntimeEnvironment.getApplication()
    private val host = FakeCoreHost(context)
    private val notices = mutableListOf<Core.OfflineQueuedNotice>()
    private val suggestions = mutableListOf<Core.ClipSuggestionNotice>()
    /** Stands in for the two seconds a PC gets before a failed clip goes again. */
    private val settled = CompletableDeferred<Unit>()
    private val timeline = CoreTimeline(host, refreshClipboardHistory = {}, refreshSendQueue = {})
    private val transfers = CoreTransfers(
        host,
        RecordingsStore(context),
        timeline,
        queued = { notices += it },
        onQueueRead = {},
    )
    private val clipboard = CoreClipboard(
        host,
        timeline,
        transfers,
        queued = { notices += it },
        suggested = { suggestions += it },
        resendSettle = { settled.await() },
    )

    @Test
    fun eachStartIsANewRunForTheStartupSync() {
        assertEquals(0L, clipboard.startupRunForTest)
        clipboard.onRunStarted()
        assertEquals(1L, clipboard.startupRunForTest)
        // Stopped and started again: the sync looks for this run, not the last one.
        clipboard.onRunStarted()
        assertEquals(2L, clipboard.startupRunForTest)
        host.settle()
        assertFalse(clipboard.isLocalHistoryCopy())
    }

    @Test
    fun aLookAtQueuedClipsFromAStoppedRunLetsGoSoTheNextOneRuns() {
        clipboard.settleQueuedClips("pc", mayResend = true)
        assertTrue(clipboard.isSettlingForTest("pc"))
        // A second look while the first runs is the same look.
        clipboard.settleQueuedClips("pc", mayResend = true)
        settled.complete(Unit)
        host.settle()

        assertFalse(clipboard.isSettlingForTest("pc"))
        assertEquals(1, host.starts)
        assertEquals(0, host.stateUpdates)
        assertFalse(transfers.isRefreshingQueueForTest)
    }

    @Test
    fun aClipSentWithNoNodeRunningGoesNowhereAndSaysSo() = runBlocking {
        assertEquals(context.getString(R.string.clip_no_pc), clipboard.sendClipboard("hello"))
        assertEquals(context.getString(R.string.clip_no_pc), clipboard.sendClipboardSensitive("secret"))
        assertEquals(emptyList<Core.OfflineQueuedNotice>(), notices)
        assertEquals(0, host.stateUpdates)
    }

    @Test
    fun historyChangesFromAStoppedRunLeaveTheStateAlone() = runBlocking {
        val before = host.state.value

        clipboard.refreshClipboardHistory()
        clipboard.requestHistoryReload()
        clipboard.setClipboardHistoryEnabled(false)
        clipboard.pinClipboardHistory("c1", true)
        clipboard.deleteClipboardHistory("c2")
        clipboard.clearClipboardHistory()
        clipboard.copyClipboardHistory("c3")
        host.settle()

        assertNull(clipboard.clipboardHistoryImage("c4"))
        assertNull(clipboard.saveClipboardHistoryImage("c4"))
        assertSame(before, host.state.value)
        assertEquals(0, timeline.revision.value)
        assertEquals(emptyList<String>(), host.messages)
        assertEquals(emptyList<Core.ClipSuggestionNotice>(), suggestions)
    }
}
