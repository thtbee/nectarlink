// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.annotation.SuppressLint
import android.app.ActivityManager
import android.content.ComponentName
import android.os.Build
import android.view.Display
import java.util.concurrent.TimeUnit
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock

/**
 * What the app of an app window has open on the phone's own screen: taken over by the window
 * where the PC asks for that ([take]), and given back when the window closes ([giveBack]). An app
 * that allows only one copy of itself comes over with any window, so it's given back too.
 *
 * One for each window, in the shell-side helper. Its app starts its screen again when the display
 * changes, unless it handles that itself, so it mostly comes back where it was.
 */
internal class OpenOnPhone(
    private val pkg: String,
    private val userId: Int,
    private val tasks: Tasks = AndroidTasks,
    private val waitMs: Long = HANDOVER_MS,
) {
    /** A task of Android's, with those inside it ([inside]: split screen) and whose app began it. */
    class Task(
        val id: Int,
        val pkg: String?,
        val userId: Int,
        /** An app's own, not the home screen or the recent apps. */
        val ofApp: Boolean = true,
        /** Picture-in-picture. */
        val pinned: Boolean = false,
        /** Not in split screen, a floating window or a phone maker's small one. */
        val fullScreen: Boolean = true,
        val visible: Boolean = true,
        val inside: Set<Int> = emptySet(),
    )

    /** What this asks of Android. */
    interface Tasks {
        /** The tasks on [display], the front one first; null when Android can't tell. */
        fun on(display: Int): List<Task>?
        /** Moves a task to [display], in front of what's there. */
        fun move(task: Int, display: Int)
        fun toFront(task: Int)
        fun remove(task: Int)
    }

    /** The tasks on the phone's screen when the window's app was about to start. */
    private var onPhone: Set<Int> = emptySet()
    private var holds = false

    private fun phoneTasks(): List<Task> = tasks.on(Display.DEFAULT_DISPLAY).orEmpty()

    private fun isOurs(task: Task) = task.ofApp && task.pkg == pkg && task.userId == userId

    /** Whether the phone's screen shows the app now. False when Android can't tell. */
    fun inFront(): Boolean = phoneTasks().any { it.visible && isOurs(it) }

    /**
     * The app's task on the phone that a window can take over, or null: only one in full screen,
     * as the others belong to what's beside them. While another window gives the app back, as when
     * its PC starts it again, this waits for that.
     */
    fun find(): Int? {
        lock.withLock {
            var left = TimeUnit.MILLISECONDS.toNanos(waitMs)
            while ((pkg to userId) in held) {
                if (left <= 0) return null
                left = givenBack.awaitNanos(left)
            }
        }
        return phoneTasks().firstOrNull { isOurs(it) && it.fullScreen && it.inside.size <= 1 }?.id
    }

    /** Notes what's on the phone's screen, for [giveBack]: before the window's app starts or is taken over. */
    fun note() {
        onPhone = phoneTasks().filter { it.ofApp }.flatMapTo(HashSet()) { it.inside + it.id }
    }

    /** Moves [task] from the phone's screen to the window's [display]. False when it isn't there afterwards. */
    fun take(task: Int, display: Int): Boolean {
        tasks.move(task, display)
        if (tasks.on(display)?.any { it.id == task } != true) return false
        lock.withLock { holds = held.add(pkg to userId) }
        return true
    }

    /**
     * The window on [display] closes: what came from the phone goes back there, behind what the
     * phone shows now. With [endOthers], what else runs on the display ends, as it does by itself
     * on one that doesn't keep its tasks.
     */
    fun giveBack(display: Int, endOthers: Boolean) {
        try {
            val (back, others) = tasks.on(display).orEmpty().filter { it.ofApp }.partition { it.id in onPhone }
            if (back.isNotEmpty()) {
                // On a phone that sleeps none is visible: the front one is what it wakes to.
                val there = phoneTasks().filter { !it.pinned }
                val shown = there.firstOrNull { it.visible } ?: there.firstOrNull()
                // The front one last, so they keep their order.
                back.asReversed().forEach { tasks.move(it.id, Display.DEFAULT_DISPLAY) }
                shown?.let { tasks.toFront(it.id) }
            }
            if (endOthers) others.forEach { tasks.remove(it.id) }
        } finally {
            lock.withLock {
                if (holds) held.remove(pkg to userId)
                holds = false
                givenBack.signalAll()
            }
        }
    }

    companion object {
        /** Android 12: tasks as this reads and moves them. */
        const val MIN_SDK = Build.VERSION_CODES.S

        /** How long a window waits for the one before it to give the app back. */
        private const val HANDOVER_MS = 2_000L

        /** The apps, with their users, that windows took over and still have. */
        private val held = HashSet<Pair<String, Int>>()
        private val lock = ReentrantLock()
        private val givenBack = lock.newCondition()

        /** For [pkg]'s window, where Android can do this. */
        fun forWindow(pkg: String, userId: Int): OpenOnPhone? =
            if (Build.VERSION.SDK_INT >= MIN_SDK) OpenOnPhone(pkg, userId) else null
    }
}

/** Android's own tasks, through its activity task manager, which lets the shell read and move them. */
@SuppressLint("PrivateApi", "DiscouragedPrivateApi", "BlockedPrivateApi", "MissingPermission")
private object AndroidTasks : OpenOnPhone.Tasks {
    // WindowConfiguration.WINDOWING_MODE_UNDEFINED and _FULLSCREEN, _PINNED, and
    // ACTIVITY_TYPE_UNDEFINED and _STANDARD.
    private val FULL_SCREEN = setOf(0, 1)
    private const val PINNED = 2
    private val APP_TYPES = setOf(0, 1)
    private val int = Int::class.javaPrimitiveType

    private fun service(): Any =
        Class.forName("android.app.ActivityTaskManager").getMethod("getService").invoke(null)!!

    override fun on(display: Int): List<OpenOnPhone.Task>? = runCatching {
        val service = service()
        val found = service.javaClass.getMethod("getAllRootTaskInfosOnDisplay", int).invoke(service, display) as List<*>
        found.filterNotNull().map(::read)
    }.onFailure { say("can't read the tasks of display $display", it) }.getOrNull()

    private fun read(info: Any): OpenOnPhone.Task {
        val type = info.javaClass
        val mode = BackToFullScreen.windowingMode(info)
        val app = runCatching { type.getField("baseActivity").get(info) as ComponentName? }.getOrNull()
        return OpenOnPhone.Task(
            id = type.getField("taskId").getInt(info),
            pkg = app?.packageName,
            userId = type.getField("userId").getInt(info),
            ofApp = activityType(info) in APP_TYPES,
            pinned = mode == PINNED,
            fullScreen = mode in FULL_SCREEN,
            visible = runCatching { type.getField("visible").getBoolean(info) }.getOrDefault(false),
            inside = runCatching { (type.getField("childTaskIds").get(info) as IntArray).toSet() }.getOrDefault(emptySet()),
        )
    }

    /** An app's own when it can't be read: only the home screen and the recent apps say otherwise. */
    private fun activityType(info: Any): Int = runCatching {
        val configuration = info.javaClass.getField("configuration").get(info)!!
        val window = configuration.javaClass.getField("windowConfiguration").get(configuration)!!
        window.javaClass.getMethod("getActivityType").invoke(window) as Int
    }.getOrDefault(0)

    override fun move(task: Int, display: Int) {
        runCatching {
            val service = service()
            service.javaClass.getMethod("moveRootTaskToDisplay", int, int).invoke(service, task, display)
        }.onFailure { say("can't move an app to display $display", it) }
    }

    override fun toFront(task: Int) {
        runCatching {
            ShellContext.get().getSystemService(ActivityManager::class.java)
                .moveTaskToFront(task, ActivityManager.MOVE_TASK_NO_USER_ACTION)
        }.onFailure { say("can't put the phone's app back in front", it) }
    }

    override fun remove(task: Int) {
        runCatching {
            val service = service()
            service.javaClass.getMethod("removeTask", int).invoke(service, task)
        }.onFailure { say("can't end an app of a window that closed", it) }
    }

    private fun say(what: String, why: Throwable) = InputServer.diag("app window: $what: ${why.cause ?: why}")
}
