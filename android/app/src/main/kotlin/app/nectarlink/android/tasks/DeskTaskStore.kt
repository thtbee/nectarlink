// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.tasks

import android.content.Context
import android.util.AtomicFile
import android.util.Log
import java.io.File
import java.time.LocalDateTime
import java.time.ZoneId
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
                    task.due?.let { put("due", it.toString()) }
                    if (task.ring) put("ring", true)
                    if (task.reminded) put("reminded", true)
                    task.snoozedUntil?.let { put("snoozed_until", it) }
                    if (task.alerting) put("alerting", true)
                    task.ringingSince?.let { put("ringing_since", it) }
                },
            )
        }
        return JSONObject().put("version", VERSION).put("tasks", list).toString()
    }

    /** Whether [json] is a list at all; a damaged file isn't. */
    fun isList(json: String): Boolean = runCatching { JSONObject(json).getJSONArray("tasks") }.isSuccess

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
            due = json.optString("due").ifEmpty { null }?.let { runCatching { LocalDateTime.parse(it) }.getOrNull() },
            ring = json.optBoolean("ring"),
            reminded = json.optBoolean("reminded"),
            snoozedUntil = json.time("snoozed_until"),
            alerting = json.optBoolean("alerting"),
            ringingSince = json.time("ringing_since"),
        )
    }

    private fun JSONObject.time(key: String): Long? = optLong(key, 0L).takeIf { it > 0L }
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
    /** Hears the list before and after each change, for the alarm and the notifications. */
    private val onChange: (List<DeskTask>, List<DeskTask>) -> Unit = { _, _ -> },
) {
    private val _tasks = MutableStateFlow(load())

    /** The tasks in the user's order; [DeskTaskRules.ordered] is how they're shown. */
    val tasks: StateFlow<List<DeskTask>> = _tasks.asStateFlow()

    private val _saved = MutableStateFlow(true)

    /** Whether the list is kept: false once writing it failed (a full phone, mostly), until it worked. */
    val saved: StateFlow<Boolean> = _saved.asStateFlow()

    /** Guards a change, apart from [flush]: a tick never waits for the disk. */
    private val changes = Any()
    private var written: List<DeskTask> = _tasks.value

    /** Adds [text] at the end of the open ones; false when there's nothing in it. */
    fun add(text: String, due: LocalDateTime? = null, ring: Boolean = false): Boolean {
        val clean = DeskTaskRules.clean(text).ifEmpty { return false }
        val task = DeskTask(id = UUID.randomUUID().toString(), text = clean, due = due, ring = ring && due != null)
        change { DeskTaskRules.added(it, task) }
        return true
    }

    fun toggle(id: String) = change { DeskTaskRules.toggled(it, id, now(), ZoneId.systemDefault()) }

    fun edit(id: String, text: String, due: LocalDateTime?, ring: Boolean) =
        change { DeskTaskRules.edited(it, id, text, due, ring) }

    /** Marks [id] done; already done, it stays so. */
    fun finish(id: String) = change { tasks ->
        DeskTaskRules.changed(tasks, id) { if (it.done) it else TaskReminderRules.ticked(it, now()) }
    }

    /** Puts [id]'s reminder off for ten minutes. */
    fun snooze(id: String) = change { tasks -> DeskTaskRules.changed(tasks, id) { TaskReminderRules.snoozed(it, now()) } }

    /** Ends [id]'s reminder; the task stays on the list. */
    fun answer(id: String) = change { tasks -> DeskTaskRules.changed(tasks, id, TaskReminderRules::answered) }

    /** Marks the reminders that have come, each once whoever looks first, and says which. */
    internal fun remind(trigger: TaskReminderRules.Trigger): TaskReminderRules.Round {
        var round = TaskReminderRules.Round(emptyList(), emptyList(), emptyList())
        change { tasks ->
            round = TaskReminderRules.round(tasks, now(), ZoneId.systemDefault(), trigger)
            round.tasks
        }
        return round
    }

    fun move(id: String, by: Int) = change { DeskTaskRules.moved(it, id, by) }

    fun reorder(openIds: List<String>) = change { DeskTaskRules.reordered(it, openIds) }

    /** Takes [id] off the list; what to give [restore] for Undo. */
    internal fun remove(id: String): List<RemovedTask> = take { it.id == id }

    /** Takes the done ones off the list; what to give [restore] for Undo. */
    internal fun clearDone(): List<RemovedTask> = take { it.done }

    internal fun restore(removed: List<RemovedTask>) = change { DeskTaskRules.restored(it, removed) }

    /** Takes off what was done before 4 in the morning. */
    fun clearDaily() = change { DeskTaskRules.clearedDaily(it, now(), ZoneId.systemDefault()) }

    /** Deletes every task (Settings › Storage and privacy). */
    fun clear() {
        change { emptyList() }
        writer.execute { damaged().delete() }
    }

    /** Writes the list once more if that failed before; the phone may have room again. */
    internal fun saveAgain() {
        if (!_saved.value) writer.execute(::flush)
    }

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
            // In here, so the alarm set last is for the newest list.
            onChange(before, after)
        }
        writer.execute(::flush)
    }

    private fun load(): List<DeskTask> {
        val json = runCatching { AtomicFile(file).readFully().toString(Charsets.UTF_8) }.getOrNull() ?: return emptyList()
        if (!DeskTaskJson.isList(json)) {
            // Set aside: the next change would write over what may still be in it.
            Log.w(TAG, "the desk list can't be read")
            runCatching { file.copyTo(damaged(), overwrite = true) }
        }
        return DeskTaskJson.read(json)
    }

    private fun damaged() = File(file.path + ".damaged")

    /**
     * Writes the newest list now, if it isn't yet; the writes queued up behind it then have
     * nothing left to do. A receiver calls it: Android may end the app right after one.
     */
    @Synchronized
    internal fun flush() {
        val tasks = _tasks.value
        if (tasks === written) return
        val target = AtomicFile(file)
        if (tasks.isEmpty()) {
            target.delete()
            written = tasks
            _saved.value = true
            return
        }
        val stream = runCatching { target.startWrite() }.getOrElse { return failed(it) }
        runCatching {
            stream.write(DeskTaskJson.write(tasks).toByteArray(Charsets.UTF_8))
            target.finishWrite(stream)
        }.onSuccess {
            written = tasks
            _saved.value = true
        }.onFailure {
            target.failWrite(stream)
            failed(it)
        }
    }

    /** Only the kind of error: its message could hold a piece of the file. */
    private fun failed(error: Throwable) {
        _saved.value = false
        Log.w(TAG, "couldn't save the desk list: ${error.javaClass.simpleName}")
    }

    companion object {
        private const val TAG = "Nectarlink"
        private const val FILE = "desk_tasks.json"

        /** The list's file, in the folder Android leaves out of backups and phone transfers. */
        internal fun file(context: Context): File = File(context.noBackupFilesDir, FILE)

        @Volatile private var instance: DeskTaskStore? = null

        /** For tests, where each has an app and files of its own. */
        internal fun forget() {
            instance = null
        }

        /** The phone's one list, shared by every PC it's paired with. */
        fun get(context: Context): DeskTaskStore = instance ?: synchronized(this) {
            val app = context.applicationContext
            instance ?: DeskTaskStore(
                file(app),
                Executors.newSingleThreadExecutor { Thread(it, "desk-tasks") },
                onChange = { before, after -> TaskReminders.onChange(app, before, after) },
            ).also { instance = it }
        }
    }
}
