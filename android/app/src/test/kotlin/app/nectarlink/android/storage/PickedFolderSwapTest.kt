// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.storage

import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayInputStream
import java.io.FileNotFoundException
import java.io.IOException
import java.io.InputStream

/** Saving over a file in a picked folder, with folders that refuse one step or another. */
class PickedFolderSwapTest {
    private class Folder : PickedDocs {
        class Doc(var parent: String, var name: String, var bytes: ByteArray)

        val files = linkedMapOf<String, Doc>()
        var canRename = true
        var canMove = true

        /** What a write keeps of the bytes it's given, by the file's name. */
        var keeps: (String, ByteArray) -> ByteArray = { _, bytes -> bytes }

        /** Names this folder won't give a file. */
        var refusesName: (String) -> Boolean = { false }
        private var next = 0

        fun put(parent: String, name: String, text: String): String =
            "doc${next++}".also { files[it] = Doc(parent, name, text.toByteArray()) }

        fun text(parent: String, name: String): String? =
            files.values.firstOrNull { it.parent == parent && it.name == name }?.bytes?.decodeToString()

        fun names(parent: String): List<String> = files.values.filter { it.parent == parent }.map { it.name }

        private fun doc(id: String) = files[id] ?: throw IOException("no such file")

        /** As Android's own folders do: a taken name gets a number. */
        private fun free(parent: String, name: String): String =
            if (files.values.none { it.parent == parent && it.name.equals(name, ignoreCase = true) }) name else "$name (1)"

        override fun create(parentId: String, name: String): String = put(parentId, free(parentId, name), "")

        // A path is the ID on Android's own folders, so a rename changes it.
        override fun rename(id: String, name: String): String {
            val doc = doc(id)
            if (!canRename || refusesName(name)) throw IOException("can't rename")
            files.remove(id)
            doc.name = free(doc.parent, name)
            return "doc${next++}".also { files[it] = doc }
        }

        override fun move(id: String, fromParentId: String, toParentId: String): String {
            val doc = doc(id)
            if (!canMove || free(toParentId, doc.name) != doc.name) throw IOException("can't move")
            files.remove(id)
            doc.parent = toParentId
            return "doc${next++}".also { files[it] = doc }
        }

        override fun delete(id: String) {
            files.remove(id) ?: throw IOException("no such file")
        }

        override fun name(id: String): String = doc(id).name
        override fun length(id: String): Long = doc(id).bytes.size.toLong()
        override fun read(id: String): InputStream = ByteArrayInputStream(doc(id).bytes)
        override fun write(id: String, from: InputStream) {
            val doc = doc(id)
            doc.bytes = keeps(doc.name, from.readBytes())
        }
    }

    private val folder = Folder()
    private var ids = 0
    private val swap = PickedFolderSwap(folder, newId = { "id${ids++}" }, settle = {})

    private fun save(name: String, existing: String?, text: String): String {
        val bytes = text.toByteArray()
        return swap.save("dir", name, existing, bytes.size.toLong()) { ByteArrayInputStream(bytes) }
    }

    private fun failure(block: () -> Unit): String =
        assertThrows(IOException::class.java) { block() }.message.orEmpty()

    @Test
    fun `a save replaces the file and leaves nothing else behind`() {
        val old = folder.put("dir", "notes.txt", "old")
        val id = save("notes.txt", old, "the new text")
        assertEquals(listOf("notes.txt"), folder.names("dir"))
        assertEquals("the new text", folder.text("dir", "notes.txt"))
        assertEquals("notes.txt", folder.name(id))
    }

    @Test
    fun `a new file arrives whole under its own name, or not at all`() {
        save("notes.txt", null, "text")
        assertEquals(listOf("notes.txt"), folder.names("dir"))

        folder.keeps = { _, bytes -> bytes.copyOf(1) }
        failure { save("other.txt", null, "text") }
        assertEquals(listOf("notes.txt"), folder.names("dir"))
    }

    @Test
    fun `a copy cut short is a failure and the old file stays`() {
        val old = folder.put("dir", "notes.txt", "old")
        folder.keeps = { _, bytes -> bytes.copyOf(bytes.size / 2) }
        failure { save("notes.txt", old, "the new text") }
        assertEquals(listOf("notes.txt"), folder.names("dir"))
        assertEquals("old", folder.text("dir", "notes.txt"))
    }

    @Test
    fun `the old file goes back when the new one can't take its name`() {
        val old = folder.put("dir", "notes.txt", "old")
        var refused = false
        folder.refusesName = { name -> (name == "notes.txt" && !refused).also { if (it) refused = true } }
        failure { save("notes.txt", old, "new") }
        assertEquals(listOf("notes.txt"), folder.names("dir"))
        assertEquals("old", folder.text("dir", "notes.txt"))
    }

    @Test
    fun `the old file is kept under another name when it can't go back`() {
        val old = folder.put("dir", "notes.txt", "old")
        folder.refusesName = { it == "notes.txt" }
        val message = failure { save("notes.txt", old, "new") }
        val kept = folder.names("dir").single()
        assertTrue(kept, kept.startsWith(".nectarlink-old-"))
        assertEquals("old", folder.text("dir", kept))
        assertTrue(message, message.contains(kept))
    }

    @Test
    fun `a folder that can't rename is written over`() {
        folder.canRename = false
        val old = folder.put("dir", "notes.txt", "old")
        assertEquals(old, save("notes.txt", old, "new text"))
        assertEquals(listOf("notes.txt"), folder.names("dir"))
        assertEquals("new text", folder.text("dir", "notes.txt"))

        save("more.txt", null, "more")
        assertEquals("more", folder.text("dir", "more.txt"))
        assertEquals(2, folder.files.size)
    }

    @Test
    fun `a folder that can't rename gets the old content back after a cut write`() {
        folder.canRename = false
        val old = folder.put("dir", "notes.txt", "old")
        folder.keeps = { name, bytes ->
            if (name == "notes.txt" && bytes.decodeToString() == "new text") bytes.copyOf(2) else bytes
        }
        failure { save("notes.txt", old, "new text") }
        assertEquals(listOf("notes.txt"), folder.names("dir"))
        assertEquals("old", folder.text("dir", "notes.txt"))
    }

    @Test
    fun `a move takes the place of a file in another folder, also one of the same name`() {
        val old = folder.put("dir", "notes.txt", "old")
        val new = folder.put("tmp", "notes.txt", "new")
        swap.moveOver(new, "tmp", "dir", old, "notes.txt")
        assertEquals("new", folder.text("dir", "notes.txt"))
        assertEquals(1, folder.files.size)
    }

    @Test
    fun `a move that fails leaves both files where they were`() {
        val old = folder.put("dir", "notes.txt", "old")
        val new = folder.put("tmp", "notes.tmp", "new")
        folder.canMove = false
        failure { swap.moveOver(new, "tmp", "dir", old, "notes.txt") }
        assertEquals("old", folder.text("dir", "notes.txt"))
        assertEquals("new", folder.text("tmp", "notes.tmp"))

        folder.canMove = true
        var refused = false
        folder.refusesName = { name -> (name == "notes.txt" && !refused).also { if (it) refused = true } }
        val oldNow = folder.files.entries.first { it.value.parent == "dir" }.key
        failure { swap.moveOver(new, "tmp", "dir", oldNow, "notes.txt") }
        assertEquals("old", folder.text("dir", "notes.txt"))
        assertEquals("new", folder.text("tmp", "notes.tmp"))
        assertEquals(2, folder.files.size)
    }

    @Test
    fun `a move in a folder that can't rename copies the content over`() {
        folder.canRename = false
        val old = folder.put("dir", "notes.txt", "old")
        val new = folder.put("dir", "notes.tmp", "new")
        swap.moveOver(new, "dir", "dir", old, "notes.txt")
        assertEquals(listOf("notes.txt"), folder.names("dir"))
        assertEquals("new", folder.text("dir", "notes.txt"))
    }

    @Test
    fun `names a disk can't hold still count as the name asked for`() {
        assertEquals("what_ a_b.txt", PickedFolderSwap.storableName("what? a:b.txt"))
        assertEquals("Ünï 名.txt", PickedFolderSwap.storableName("Ünï 名.txt"))
    }

    @Test
    fun whatTheAppsEndLeftOfASaveIsClearedUp() {
        val before = "0f8fad5b-d9cb-469f-a165-70867728950e"
        val long = "x".repeat(70) + ".txt"
        folder.put("p", ".nectarlink-part-$before-film.mp4", "half")
        folder.put("p", ".nectarlink-old-$before-notes.txt", "the only copy")
        // Something has its name: the new one, or one the user made since.
        folder.put("p", ".nectarlink-old-$before-list.txt", "old list")
        folder.put("p", "List.txt", "new list")
        folder.put("p", ".nectarlink-old-$before-${long.takeLast(60)}", "a name cut short")
        folder.put("p", ".nectarlink-staging", "something else")
        fun children() = folder.files.filterValues { it.parent == "p" }.map { (id, doc) -> id to doc.name }

        assertTrue(swap.tidy(children()))
        assertEquals("the only copy", folder.text("p", "notes.txt"))
        // Nothing stays hidden, and neither of two is taken for the other.
        assertEquals("old list", folder.text("p", "list (1).txt"))
        assertEquals("new list", folder.text("p", "List.txt"))
        assertEquals("a name cut short", folder.text("p", long.takeLast(60)))
        assertEquals(
            setOf("notes.txt", "list (1).txt", "List.txt", long.takeLast(60), ".nectarlink-staging"),
            folder.names("p").toSet(),
        )
        assertEquals(false, swap.tidy(children()))

        // Two of one name, and a cut that begins with a dot.
        val other = "1b9d6bcd-bbfd-4b2d-9b5d-ab8dfbbd4bed"
        val dotted = "." + "y".repeat(55) + ".txt"
        folder.put("q", ".nectarlink-old-$before-.profile", "one")
        folder.put("q", ".nectarlink-old-$other-.profile", "two")
        folder.put("q", ".nectarlink-old-$before-$dotted", "cut")
        assertTrue(swap.tidy(folder.files.filterValues { it.parent == "q" }.map { (id, doc) -> id to doc.name }))
        assertEquals(setOf(".profile", ".profile (1)", dotted.drop(1)), folder.names("q").toSet())

        // A folder that can't rename keeps it as it is, and nothing goes.
        folder.canRename = false
        folder.put("r", ".nectarlink-old-$before-list.txt", "old list")
        assertEquals(false, swap.tidy(folder.files.filterValues { it.parent == "r" }.map { (id, doc) -> id to doc.name }))
        assertEquals("old list", folder.text("r", ".nectarlink-old-$before-list.txt"))
        folder.canRename = true

        // A save that's going on keeps its files.
        val now = "7c9e6679-7425-40de-944b-e07fc1f90ae7"
        var during: Boolean? = null
        folder.keeps = { _, bytes -> bytes.also { during = swap.tidy(children()) } }
        val saving = PickedFolderSwap(folder, newId = { now }, settle = {})
        saving.save("p", "new.txt", null, 3) { ByteArrayInputStream("new".toByteArray()) }
        assertEquals(false, during)
        assertEquals("new", folder.text("p", "new.txt"))
    }

    @Test
    fun aFolderAppsOwnWordsNeverReachTheMessage() {
        val named = "Missing file for primary:Private/Dr Smith.pdf"
        for (thrown in listOf(FileNotFoundException(named), SecurityException(named), IllegalStateException(named))) {
            val said = assertThrows(IOException::class.java) { askFolderApp<Unit>("can't rename") { throw thrown } }
            assertEquals("can't rename: ${thrown.javaClass.simpleName}", said.message)
        }
        // NectarLink's own words stay.
        val own = assertThrows(IOException::class.java) { askFolderApp<Unit>("can't write") { throw IOException("a full disk") } }
        assertEquals("a full disk", own.message)
        assertEquals(3, askFolderApp("can't count") { 3 })
    }
}
