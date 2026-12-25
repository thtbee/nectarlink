// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.recorder

import android.app.Application
import app.nectarlink.core.RecordingMarker
import java.io.File
import java.io.IOException
import java.nio.ByteBuffer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** Recordings on this phone: what a run that never finished left behind, and deleting with Undo. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class RecordingsStoreTest {
    @get:Rule
    val folder = TemporaryFolder()

    private var phoneFull = false

    /** A new run of the app: reads the list and looks for leftovers. */
    private fun store() = RecordingsStore(folder.root) { part, m4a ->
        if (phoneFull) throw IOException("no space")
        AdtsFile.read(part)?.also { m4a.writeBytes(finished()) }
    }.apply { settleForTest() }

    private fun RecordingsStore.record(frames: Int = 47): File {
        val file = newRecordingFile(nowMs = 0L)
        AdtsWriter(partOf(file), AdtsFile.Format(48_000, 1)).use { out ->
            repeat(frames) { out.write(ByteBuffer.wrap(ByteArray(100))) }
        }
        return file
    }

    /** The boxes of a closed `.m4a`: `ftyp`, then a `moov` that says 2.5 seconds. */
    private fun finished(): ByteArray = ByteBuffer.allocate(8 + 40).apply {
        putInt(8).put("ftyp".toByteArray())
        putInt(40).put("moov".toByteArray())
        putInt(32).put("mvhd".toByteArray())
        putInt(0).putInt(0).putInt(0).putInt(1_000).putInt(2_500).putInt(0)
    }.array()

    private val markers = listOf(RecordingMarker(atMs = 400uL, label = "start"))

    @Test
    fun `a finished recording is listed and leaves nothing else behind`() {
        val store = store()
        val file = store.record()
        store.note(file, "pc", markers)
        assertEquals(1_002L, store.finish(file))
        store.add(file, 1_002L, markers, "pc", waiting = false)
        store.settleForTest()
        assertEquals(setOf(file.name, "recordings.json"), folder.root.list()!!.toSet())
        assertEquals(listOf(file.name), store().recordings.value.map { it.fileName })
    }

    @Test
    fun `a recording the app never finished is there at the next start, with its markers`() {
        val before = store()
        val file = before.record()
        before.note(file, "pc", markers)

        val found = store().recordings.value.single()
        assertEquals(file.name, found.fileName)
        assertEquals(1_002L, found.durationMs)
        assertEquals("pc", found.targetPcId)
        assertEquals(markers, found.markers)
        assertEquals(DeliveryState.Idle, found.delivery)
        assertTrue(file.exists())
        // It's in the list for good.
        assertEquals(found.id, store().recordings.value.single().id)
    }

    @Test
    fun `one that can't be finished yet waits for the next start`() {
        store().record()
        phoneFull = true
        assertTrue(store().recordings.value.isEmpty())
        phoneFull = false
        assertEquals(1, store().recordings.value.size)
    }

    @Test
    fun `one being recorded isn't a leftover`() {
        val store = RecordingsStore(folder.root) { _, _ -> null }
        val file = store.record()
        store.settleForTest()
        assertTrue(store.partOf(file).exists())
        assertFalse(store.newRecordingFile(nowMs = 0L).name == file.name)
    }

    @Test
    fun `an unlisted file that plays comes back, and only one nothing can play is deleted`() {
        val plays = folder.newFile("Recording a.m4a").apply { writeBytes(finished()) }
        val cutOff = folder.newFile("Recording b.m4a").apply {
            writeBytes(ByteBuffer.allocate(100).putInt(8).put("ftyp".toByteArray()).putInt(5_000).put("mdat".toByteArray()).array())
        }
        val found = store().recordings.value.single()
        assertEquals(plays.name, found.fileName)
        assertEquals(2_500L, found.durationMs)
        assertFalse(cutOff.exists())
    }

    @Test
    fun `undo brings a deleted recording back`() {
        val store = store()
        val file = store.record()
        store.finish(file)
        val saved = store.add(file, 1_000L, markers, "pc", waiting = true)
        store.delete(saved.id)
        assertNull(store.get(saved.id))
        assertTrue(store.waitingForPc("pc").isEmpty())
        store.restore(saved.id)
        store.purge(saved.id)
        store.settleForTest()
        assertEquals(saved, store.get(saved.id))
        assertTrue(file.exists())
    }

    @Test
    fun `a deleted recording is gone once undo is, also when the app closed meanwhile`() {
        val store = store()
        val first = store.record().also { store.finish(it) }
        val second = store.record().also { store.finish(it) }
        val a = store.add(first, 1_000L, emptyList(), null, waiting = false)
        val b = store.add(second, 1_000L, emptyList(), null, waiting = false)
        store.delete(a.id)
        store.purge(a.id)
        store.delete(b.id)
        store.settleForTest()
        assertFalse(first.exists())
        assertTrue(second.exists())

        assertTrue(store().recordings.value.isEmpty())
        assertFalse(second.exists())
    }
}
