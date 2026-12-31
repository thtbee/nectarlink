// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.files

import app.nectarlink.android.storage.PickedDocs
import java.io.ByteArrayInputStream
import java.io.File
import java.io.IOException
import java.io.InputStream
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** Received files on their way into a picked folder: names, subfolders and copies that fail. */
class PickedFolderSaverTest {
    @get:Rule
    val temp = TemporaryFolder()

    private class Card : PickedDocs, PickedListing {
        class Doc(val parent: String, var name: String, val dir: Boolean, var bytes: ByteArray, val modified: Long)

        val docs = linkedMapOf<String, Doc>()
        var full = false
        var lists = 0
        private var next = 0

        fun put(parent: String, name: String, text: String? = null, modified: Long = NOW): String =
            "doc${next++}".also { docs[it] = Doc(parent, name, text == null, text.orEmpty().toByteArray(), modified) }

        /** Everything here by its path, folders with a slash after them. */
        fun paths(parent: String = "root", at: String = ""): Set<String> =
            docs.filterValues { it.parent == parent }.flatMapTo(sortedSetOf()) { (id, doc) ->
                if (doc.dir) paths(id, "$at${doc.name}/") + "$at${doc.name}/" else setOf(at + doc.name)
            }

        private fun doc(id: String) = docs[id] ?: throw IOException("no such file")
        override fun children(parentId: String): List<PickedChild> {
            lists++
            return docs.filterValues { it.parent == parentId }.map { (id, d) -> PickedChild(id, d.name, d.dir, d.modified) }
        }
        override fun makeDir(parentId: String, name: String) = put(parentId, name)
        override fun create(parentId: String, name: String) = put(parentId, name, "")
        override fun rename(id: String, name: String) = id.also { doc(id).name = name }
        override fun move(id: String, fromParentId: String, toParentId: String): String = throw IOException("not here")
        override fun delete(id: String) {
            docs.remove(id) ?: throw IOException("no such file")
        }
        override fun name(id: String) = doc(id).name
        override fun length(id: String) = doc(id).bytes.size.toLong()
        override fun read(id: String): InputStream = ByteArrayInputStream(doc(id).bytes)
        override fun write(id: String, from: InputStream) {
            doc(id).bytes = from.readBytes().let { if (full) it.copyOf(it.size / 2) else it }
        }
    }

    private val card = Card()
    private val saver = PickedFolderSaver(card, card, "root", now = { NOW })

    private fun file(name: String, text: String = "text"): File =
        temp.newFolder().resolve(name).apply { writeText(text) }

    @Test
    fun `a name that's there gets a number, whatever its case`() {
        card.put("root", "Notes.TXT", "mine")
        val id = saver.save(file("notes.txt", "new"), null)
        assertEquals("new", card.read(id).readBytes().decodeToString())
        saver.save(file("notes.txt"), null)
        assertEquals(setOf("Notes.TXT", "notes (2).txt", "notes (3).txt"), card.paths())
        assertEquals("the folder's list is read once", 1, card.lists)
    }

    @Test
    fun `subfolders are kept, and one that's there is used`() {
        card.put("root", "trip")
        saver.save(file("a.jpg"), "Trip/Day 1")
        saver.save(file("b.jpg"), "Trip/Day 1")
        saver.save(file("c.jpg"), "Trip")
        assertEquals(setOf("trip/", "trip/Day 1/", "trip/Day 1/a.jpg", "trip/Day 1/b.jpg", "trip/c.jpg"), card.paths())
    }

    @Test
    fun `a folder doesn't take the place of a file`() {
        card.put("root", "Trip", "a file")
        saver.save(file("a.jpg"), "Trip")
        saver.save(file("b.jpg"), "Trip")
        assertEquals(setOf("Trip", "Trip (2)/", "Trip (2)/a.jpg", "Trip (2)/b.jpg"), card.paths())
    }

    @Test
    fun `nothing is left of a copy cut short, and the received file stays`() {
        card.full = true
        val received = file("film.mp4", "a long film")
        assertThrows(IOException::class.java) { saver.save(received, null) }
        assertTrue(card.paths().isEmpty())
        assertEquals("a long film", received.readText())
    }

    @Test
    fun `an old unfinished copy goes, a new one and the user's files stay`() {
        val day = 24L * 60 * 60 * 1000
        card.put("root", ".nectarlink-part-1-a.mp4", "half", modified = NOW - 2 * day)
        card.put("root", ".nectarlink-part-2-b.mp4", "half", modified = NOW - 1000)
        card.put("root", "old.txt", "mine", modified = NOW - 9 * day)
        saver.save(file("c.txt"), null)
        assertEquals(setOf(".nectarlink-part-2-b.mp4", "old.txt", "c.txt"), card.paths())
    }

    private companion object {
        const val NOW = 1_800_000_000_000L
    }
}
