// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.Manifest
import android.app.Application
import android.app.NotificationManager
import android.net.Uri
import app.nectarlink.android.R
import app.nectarlink.android.files.ReceiveDestination
import app.nectarlink.android.files.UnsavedFiles
import app.nectarlink.android.recorder.RecordingsStore
import app.nectarlink.core.Event
import app.nectarlink.core.FileToSend
import app.nectarlink.core.Transfer
import app.nectarlink.core.TransferDirection
import app.nectarlink.core.TransferStatus
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** [CoreTransfers] after its run stopped, and the progress check it does before the fold. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class CoreTransfersTest {

    private val context = RuntimeEnvironment.getApplication()
    private val host = FakeCoreHost(context)
    private val notices = mutableListOf<Core.OfflineQueuedNotice>()
    private var queueReads = 0
    private var clockMs = 1_000L
    private val transfers = CoreTransfers(
        host,
        RecordingsStore(context),
        CoreTimeline(host, refreshClipboardHistory = {}, refreshSendQueue = {}),
        queued = { notices += it },
        onQueueRead = { queueReads++ },
        elapsedRealtime = { clockMs },
    )

    private fun transfer(id: String, status: TransferStatus, done: ULong = 10uL) = Transfer(
        id = id,
        deviceId = "pc",
        direction = TransferDirection.OUTGOING,
        names = listOf("$id.png"),
        files = 1u,
        total = 100uL,
        done = done,
        status = status,
        recording = false,
        markers = emptyList(),
        openOnArrival = false,
        shareOnArrival = false,
    )

    @Test
    fun aReceivedFileThatCantBeSavedStaysAndTheUserIsTold() {
        shadowOf(context).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        val file = context.cacheDir.resolve("received").apply { mkdirs() }.resolve("film.mp4")
        file.writeText("film")

        // No Downloads provider here, so the copy fails.
        val arrived = transfer("film", TransferStatus.Done(saved = listOf(file.absolutePath)))
            .copy(direction = TransferDirection.INCOMING)
        transfers.onTransfer(arrived)
        host.settle()

        assertEquals("film", file.readText())
        val told = shadowOf(context.getSystemService(NotificationManager::class.java)).allNotifications.single()
        assertEquals(context.getString(R.string.action_try_again), told.actions.single().title)
        val (left, _) = UnsavedFiles.all(context).single()
        assertEquals(listOf(file.absolutePath), (left.status as TransferStatus.Done).saved)

        // Once the file is gone there's nothing left to try.
        file.delete()
        assertNull(UnsavedFiles.get(context, "film"))
        assertTrue(UnsavedFiles.all(context).isEmpty())
    }

    @Test
    fun aFileThatCouldntBeSavedKeepsTheFolderPickedWhenItsTransferBegan() {
        fun pick(name: String): ReceiveDestination.Picked? {
            ReceiveDestination.choose(context, Uri.parse("content://com.android.externalstorage.documents/tree/1A2B-3C4D%3A$name"))
            return ReceiveDestination.current(context)
        }
        val file = context.cacheDir.resolve("received").apply { mkdirs() }.resolve("clip.mp4")
        file.writeText("clip")
        val films = pick("Films")
        val coming = transfer("clip", TransferStatus.Waiting).copy(direction = TransferDirection.INCOMING)
        transfers.onTransfer(coming)
        val other = pick("Other")
        transfers.onTransfer(coming.copy(done = 50uL))

        // Neither the card nor Downloads is there, so it stays for "Try again".
        transfers.onTransfer(coming.copy(done = 100uL, status = TransferStatus.Done(saved = listOf(file.absolutePath))))
        host.settle()
        assertEquals(films, UnsavedFiles.get(context, "clip")?.into)

        // Written down by a version that didn't keep the folder: the one picked now.
        val entry = context.noBackupFilesDir.resolve("unsaved").listFiles().orEmpty().single()
        entry.writeText(JSONObject(entry.readText()).apply { remove("tree") }.toString())
        assertEquals(other, UnsavedFiles.get(context, "clip")?.into)
    }

    @Test
    fun aQueueReadLeftFromAStoppedRunLetsGoSoTheNextRunCanRead() {
        val before = host.state.value

        transfers.refreshSendQueue()
        transfers.refreshSendQueue()
        host.settle()

        assertFalse(transfers.isRefreshingQueueForTest)
        assertSame(before, host.state.value)
        assertEquals(0, queueReads)

        // Asked again (the next run's first read): it starts, and finds no node either.
        transfers.refreshSendQueue()
        host.settle()
        assertFalse(transfers.isRefreshingQueueForTest)
        assertEquals(0, host.stateUpdates)
    }

    @Test
    fun aSendLeftFromAStoppedRunReachesNoNodeAndLetsGoOfItsFiles() {
        var settled = 0
        transfers.send(
            "pc",
            listOf(FileToSend.Path(path = "/sdcard/a.png", name = "a.png", folder = null)),
            onSettled = { settled++ },
        )
        host.settle()

        assertEquals(1, settled)
        assertEquals(1, host.starts)
        assertEquals(emptyList<String>(), host.messages)
        assertEquals(emptyList<Core.OfflineQueuedNotice>(), notices)
        assertFalse(transfers.isRefreshingQueueForTest)
    }

    @Test
    fun queueChangesWithNoNodeOnlyReadTheQueueAgain() {
        transfers.cancelQueueItem("q1")
        transfers.cancelAllQueueItems(null)
        transfers.retryQueueItem("q2")
        transfers.clearFinishedQueueItems("pc")
        transfers.acceptTransfer("t1")
        transfers.cancelTransfer("t1")
        host.settle()

        assertEquals(4, host.starts)
        assertEquals(0, host.stateUpdates)
        assertEquals(emptyList<String>(), host.messages)
        assertFalse(transfers.isRefreshingQueueForTest)
    }

    @Test
    fun progressOnATransferShownRunningIsFoldedAtMostEvery100Ms() {
        val running = transfer("t", TransferStatus.Running)
        // Not shown running yet: folded.
        assertFalse(transfers.skipsProgress(running))
        host.updateState { it.reduce(Event.Transfer(running)) }

        // More progress within 100 ms: skipped.
        clockMs += 99
        assertTrue(transfers.skipsProgress(running.copy(done = 20uL)))
        // 100 ms after the last one folded: folded, and the wait starts again from there.
        clockMs += 1
        assertFalse(transfers.skipsProgress(running.copy(done = 30uL)))
        clockMs += 50
        assertTrue(transfers.skipsProgress(running.copy(done = 40uL)))
        // Anything but progress always folds.
        assertFalse(transfers.skipsProgress(running.copy(status = TransferStatus.Paused)))
    }
}
