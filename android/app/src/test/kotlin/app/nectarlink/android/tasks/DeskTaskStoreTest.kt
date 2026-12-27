// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.tasks

import android.app.Application
import java.io.File
import java.time.LocalDateTime
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** Where the to-do list is kept (#1470): in one private file, through restarts, and gone when cleared. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class DeskTaskStoreTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val file by lazy { File(folder.root, "desk_tasks.json") }

    private fun store() = DeskTaskStore(
        file,
        writer = {
            // AtomicFile renames over the old file, which Android can and a test on Windows can't.
            if (File.separatorChar == '\\') file.delete()
            it.run()
        },
        now = { 1_000L },
    )

    private fun DeskTaskStore.texts() = tasks.value.map { it.text }

    @Test
    fun theListSurvivesTheAppBeingClosed() {
        val store = store()
        assertTrue(store.add("  one "))
        assertTrue(store.add("two"))
        assertFalse(store.add("   "))
        store.toggle(store.tasks.value[0].id)
        store.move(store.tasks.value[1].id, 1)
        assertEquals(store.tasks.value, store().tasks.value)
        assertEquals(listOf("one", "two"), store().texts())
        assertEquals(1_000L, store().tasks.value[0].doneAt)
    }

    @Test
    fun aReminderSurvivesTheAppBeingClosed() {
        val due = LocalDateTime.of(1970, 1, 1, 0, 0)
        val store = store()
        store.add("meeting", due, ring = true)
        store.add("no time", null, ring = true)
        assertFalse(store.tasks.value[1].ring)
        // Everything about it, as it's kept.
        val task = store.tasks.value[0].copy(reminded = true, snoozedUntil = 5L, alerting = true, ringingSince = 7L)
        assertEquals(listOf(task), DeskTaskJson.read(DeskTaskJson.write(listOf(task))))
        assertEquals(due, store().tasks.value[0].due)
    }

    @Test
    fun anEmptyListLeavesNoFile() {
        val store = store()
        assertFalse(file.exists())
        store.add("one")
        assertTrue(file.exists())
        store.clear()
        assertFalse(file.exists())
        assertTrue(store().tasks.value.isEmpty())
    }

    @Test
    fun deletingAndClearingDoneCanBeUndone() {
        val store = store()
        listOf("one", "two", "three").forEach(store::add)
        val before = store.tasks.value
        store.restore(store.remove(before[1].id))
        assertEquals(before, store.tasks.value)
        store.toggle(before[0].id)
        val ticked = store.tasks.value
        val gone = store.clearDone()
        assertEquals(listOf("two", "three"), store.texts())
        store.restore(gone)
        assertEquals(ticked, store().tasks.value)
    }

    @Test
    fun aDamagedFileLosesOnlyWhatCannotBeRead() {
        file.writeText("not json")
        assertTrue(store().tasks.value.isEmpty())
        file.writeText("""{"version":9,"tasks":[{"id":"a","text":"kept","new":1},{"id":"b"},7,{"text":"no id"},{"id":"a","text":"twice"}]}""")
        assertEquals(listOf("kept"), store().texts())
    }

    @Test
    fun aDamagedFileIsSetAsideUntilTheListIsCleared() {
        val aside = File(folder.root, "desk_tasks.json.damaged")
        file.writeText("""{"version":1,"tasks":[{"id":"a","text":"cut o""")
        val store = store()
        store.add("new")
        assertTrue(aside.readText().endsWith("cut o"))
        assertEquals(listOf("new"), store().texts())
        store.clear()
        assertFalse(aside.exists())
    }

    @Test
    fun aListThatCouldNotBeSavedSaysSoAndIsSavedLater() {
        // No folder to write in, as when the phone won't take another file.
        val gone = File(folder.root, "gone")
        gone.writeText("a file where the folder should be")
        val store = DeskTaskStore(File(gone, "desk_tasks.json"), writer = { it.run() })
        assertTrue(store.saved.value)
        store.add("medicine")
        assertFalse(store.saved.value)
        assertEquals(listOf("medicine"), store.texts())

        assertTrue(gone.delete() && gone.mkdir())
        store.saveAgain()
        assertTrue(store.saved.value)
        assertEquals(listOf("medicine"), DeskTaskStore(File(gone, "desk_tasks.json"), writer = { it.run() }).texts())
    }

    @Test
    fun theAppsListIsWhereAndroidNeverBacksItUp() {
        val app = RuntimeEnvironment.getApplication()
        assertEquals(app.noBackupFilesDir, DeskTaskStore.file(app).parentFile)
    }
}
