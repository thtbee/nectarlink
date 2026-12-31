// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.app.Application
import app.nectarlink.android.files.ReceivedFiles
import app.nectarlink.android.files.UnsavedFiles
import app.nectarlink.android.tasks.DeskTask
import app.nectarlink.android.tasks.DeskTaskStore
import app.nectarlink.core.Transfer
import app.nectarlink.core.TransferDirection
import app.nectarlink.core.TransferStatus
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** [CoreTimeline] after its run stopped: what's left over finds no node and changes nothing. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class CoreTimelineTest {

    private val host = FakeCoreHost(RuntimeEnvironment.getApplication())
    private var clipboardReloads = 0
    private var queueReloads = 0
    private val timeline = CoreTimeline(
        host,
        refreshClipboardHistory = { clipboardReloads++ },
        refreshSendQueue = { queueReloads++ },
    )

    @Test
    fun reloadsFromAStoppedRunLeaveTheStateAndRevisionAlone() {
        val before = host.state.value

        timeline.refresh()
        timeline.requestReload()
        timeline.requestReload()
        timeline.setRetentionDays(30u)
        timeline.deleteEntry(7L)
        timeline.clear()
        host.settle()

        assertSame(before, host.state.value)
        assertEquals(0, host.stateUpdates)
        assertEquals(0, timeline.revision.value)
        assertEquals(emptyList<String>(), host.messages)
    }

    @Test
    fun chatsWithNoNodeRunningAnswerNothingAndSayNothing() = runBlocking {
        assertNull(timeline.chatEntries("pc", 20))
        assertFalse(timeline.sendChat("pc", "hi"))
        assertFalse(timeline.editChat("pc", "note", "hi again"))
        assertNull(timeline.queryPage(null, null, null, 0u, 100u))
        timeline.deleteChat("pc", "note")
        host.settle()

        // Each waited for a start in progress first, as Core's own code did.
        assertEquals(5, host.starts)
        assertEquals(emptyList<String>(), host.messages)
        assertEquals(emptySet<String>(), timeline.chatUnsupported.value)
    }

    @Test
    fun clearEverythingWithNoNodeStillEmptiesTheLocalListsAndSaysSo() {
        val tasks = DeskTaskStore.get(RuntimeEnvironment.getApplication())
        tasks.add("private")
        timeline.clearEverything()
        host.settle()

        assertEquals(emptyList<DeskTask>(), tasks.tasks.value)

        // The local caches and lists go even when the core's half can't run.
        assertEquals(1, clipboardReloads)
        assertEquals(1, queueReloads)
        assertEquals(0, timeline.revision.value)
        assertEquals(1, host.messages.size)
    }

    private val context = RuntimeEnvironment.getApplication()

    private fun received(name: String): File =
        ReceivedFiles.cached(context).resolve(name).apply {
            parentFile?.mkdirs()
            writeText(name)
        }

    private fun incoming(id: String, status: TransferStatus) = Transfer(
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
    fun clearingKeepsReceivedFilesThatStillWaitToBeSaved() {
        for (clear in listOf(timeline::clearReceivedFileHistory, timeline::clearEverything)) {
            val film = received("film.mp4")
            val album = received("Album/Day 1/a.jpg")
            for ((id, saved) in listOf("film" to film, "Album" to ReceivedFiles.cached(context).resolve("Album"))) {
                UnsavedFiles.add(context, incoming(id, TransferStatus.Done(saved = listOf(saved.absolutePath))), "PC", null)
            }
            // It ended just now, and nobody wrote it down yet.
            val landed = received("landed.txt")
            host.updateState {
                it.copy(transfers = listOf(incoming("landed", TransferStatus.Done(saved = listOf(landed.absolutePath)))))
            }
            val leftover = received("leftover.txt")

            clear()
            host.settle()

            assertFalse(leftover.exists())
            assertEquals("film.mp4", film.readText())
            assertEquals("Album/Day 1/a.jpg", album.readText())
            assertEquals("landed.txt", landed.readText())
            // So Try again still has them.
            assertEquals(2, UnsavedFiles.all(context).size)
            assertNotNull(UnsavedFiles.get(context, "film"))
        }
    }

    @Test
    fun clearingLeavesTheCacheAloneWhileAFileArrives() {
        val landing = received("landing.txt")
        host.updateState { it.copy(transfers = listOf(incoming("landing", TransferStatus.Running))) }
        timeline.clearReceivedFileHistory()
        host.settle()
        assertEquals("landing.txt", landing.readText())

        host.updateState { it.copy(transfers = emptyList()) }
        timeline.clearReceivedFileHistory()
        host.settle()
        assertFalse(landing.exists())
    }
}
