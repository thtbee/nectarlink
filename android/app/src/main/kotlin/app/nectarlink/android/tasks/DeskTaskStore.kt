// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.tasks

import android.content.Context
import android.util.AtomicFile
import android.util.Log
import java.io.File
import java.util.UUID
import java.util.concurrent.Executor
import java.util.concurrent.Executors
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import org.json.JSONArray
import org.json.JSONObject

/** The list as JSON. Kept apart from the file for tests. */
internal object DeskTaskJson {
    private const val VERSION = 1

    fun write(tasks: List<DeskTask>): String {
        val list = JSONArray()
        for (task in tasks) {
            list.put(
                JSONObject().apply {
                    put("id", task.id)
                    put("text", task.text)
                    if (task.done) put("done", true)
                    task.doneAt?.let { put("done_at", it) }
                },
            )
        }
        return JSONObject().put("version", VERSION).put("tasks", list).toString()
    }

    /** The tasks in [json]; one that can't be read is left out, and the others stay. */
    fun read(json: String): List<DeskTask> {
        val list = runCatching { JSONObject(json).getJSONArray("tasks") }.getOrNull() ?: return emptyList()
        return (0 until list.length()).mapNotNull { list.optJSONObject(it)?.let(::task) }.distinctBy { it.id }
    }

    private fun task(json: JSONObject): DeskTask? {
        val id = json.optString("id").ifEmpty { return null }
        val text = DeskTaskRules.clean(json.optString("text")).ifEmpty { return null }
        val done = json.optBoolean("done")
        return DeskTask(
            id = id,
            text = text,
            done = done,
            doneAt = if (done) json.optLong("done_at", 0L) else null,
        )
    }
}

/**
 * The Desk clock's tasks (#1470), in a file of their own in the app's private storage. The
 * folder is the one Android never backs up or moves to another phone, and nothing sends the
 * list to a PC. What the tasks say is never logged, not even with an error.
 */
class DeskTaskStore internal constructor(
    private val file: File,
    private val writer: Executor,
    private val now: () -> Long = System::currentTimeMillis,
) {
    private val _tasks = MutableStateFlow(load())

    /** The tasks in the user's order; [DeskTaskRules.ordered] is how they're shown. */
    val tasks: StateFlow<List<DeskTask>> = _tasks.asStateFlow()

    /** Guards a change, apart from [write]: a tick never waits for the disk. */
    private val changes = Any()
    private var written: List<DeskTask> = _tasks.value

    /** Adds [text] at the end of the open ones; false when there's nothing in it. */
    fun add(text: String): Boolean {
        val clean = DeskTaskRules.clean(text).ifEmpty { return false }
        change { DeskTaskRules.added(it, DeskTask(id = UUID.randomUUID().toString(), text = clean)) }
        return true
    }

    fun toggle(id: String) = change { DeskTaskRules.toggled(it, id, now()) }

    fun edit(id: String, text: String) = change { DeskTaskRules.edited(it, id, text) }

    fun move(id: String, by: Int) = change { DeskTaskRules.moved(it, id, by) }

    fun reorder(openIds: List<String>) = change { DeskTaskRules.reordered(it, openIds) }

    /** Takes [id] off the list; what to give [restore] for Undo. */
    internal fun remove(id: String): List<RemovedTask> = take { it.id == id }

    /** Takes the done ones off the list; what to give [restore] for Undo. */
    internal fun clearDone(): List<RemovedTask> = take { it.done }

    internal fun restore(removed: List<RemovedTask>) = change { DeskTaskRules.restored(it, removed) }

    /** Takes off what was done before 4 in the morning. */
    fun clearDaily() = change { DeskTaskRules.clearedDaily(it, now(), java.time.ZoneId.systemDefault()) }

    /** Deletes every task (Settings › Storage and privacy). */
    fun clear() = change { emptyList() }

    private fun take(gone: (DeskTask) -> Boolean): List<RemovedTask> {
        var removed = emptyList<RemovedTask>()
        change { tasks ->
            removed = DeskTaskRules.removed(tasks, gone)
            tasks.filterNot(gone)
        }
        return removed
    }

    private fun change(edit: (List<DeskTask>) -> List<DeskTask>) {
        synchronized(changes) {
            val before = _tasks.value
            val after = edit(before)
            if (after == before) return
            _tasks.value = after
        }
        writer.execute(::write)
    }

    private fun load(): List<DeskTask> {
        val json = runCatching { AtomicFile(file).readFully().toString(Charsets.UTF_8) }.getOrNull() ?: return emptyList()
        return DeskTaskJson.read(json)
    }

    /** Writes the newest list; the writes that queued up behind it then have nothing left to do. */
    @Synchronized
    private fun write() {
        val tasks = _tasks.value
        if (tasks === written) return
        val target = AtomicFile(file)
        if (tasks.isEmpty()) {
            target.delete()
            written = tasks
            return
        }
        val stream = runCatching { target.startWrite() }.getOrElse { return failed(it) }
        runCatching {
            stream.write(DeskTaskJson.write(tasks).toByteArray(Charsets.UTF_8))
            target.finishWrite(stream)
        }.onSuccess { written = tasks }.onFailure {
            target.failWrite(stream)
            failed(it)
        }
    }

    /** Only the kind of error: its message could hold a piece of the file. */
    private fun failed(error: Throwable) {
        Log.w(TAG, "couldn't save the desk list: ${error.javaClass.simpleName}")
    }

    companion object {
        private const val TAG = "Nectarlink"
        private const val FILE = "desk_tasks.json"

        /** The list's file, in the folder Android leaves out of backups and phone transfers. */
        internal fun file(context: Context): File = File(context.noBackupFilesDir, FILE)

        @Volatile private var instance: DeskTaskStore? = null

        /** The phone's one list, shared by every PC it's paired with. */
        fun get(context: Context): DeskTaskStore = instance ?: synchronized(this) {
            instance ?: DeskTaskStore(
                file(context.applicationContext),
                Executors.newSingleThreadExecutor { Thread(it, "desk-tasks") },
            ).also { instance = it }
        }
    }
}
