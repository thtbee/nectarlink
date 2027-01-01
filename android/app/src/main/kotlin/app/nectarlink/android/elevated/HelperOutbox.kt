// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.TouchPhase
import java.util.concurrent.Executor
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.thread
import kotlin.concurrent.withLock

/**
 * What the app has for the helper, sent in order on one thread of its own. A
 * helper that's slow for a moment gets the newest state rather than every step
 * to it: of a finger's moves, scrolls, mouse moves and gamepad states that wait
 * in a row, those for the same thing become one. Presses, lifts, keys and
 * commands always go as they are. With [maxEntries] waiting the helper isn't
 * reading any more: [onFull] is told, and nothing more is taken until there's
 * room.
 */
internal class HelperOutbox(private val maxEntries: Int = MAX_ENTRIES, private val onFull: () -> Unit) : Executor {
    /** One thing to send. */
    abstract class Item {
        /** What moves (a finger, a wheel), or null for anything that isn't a move. */
        open val key: String? = null
        /** What has to stay the same for two moves of [key] to become one: the buttons held. */
        open val hold: Any = Unit
        /** The first one with this [hold], a press or a lift: moves after it aren't put into it. */
        internal var starts = false

        /** The one that stands for [earlier], which still waits, and this one. Called when both have the same [key] and [hold]. */
        open fun after(earlier: Item): Item = this
        abstract fun run()
    }

    private class Task(private val block: Runnable) : Item() {
        override fun run() = block.run()
    }

    private val lock = ReentrantLock()
    private val notEmpty = lock.newCondition()
    private val waiting = ArrayDeque<Item>()
    private val lastHold = HashMap<String, Any>()

    /** The thread everything here runs on. */
    val sender: Thread = thread(isDaemon = true, name = "elevated-send") {
        while (true) {
            val next = lock.withLock {
                while (waiting.isEmpty()) notEmpty.await()
                waiting.removeFirst()
            }
            // One that fails (a phone's own service gone) doesn't end the ones after it.
            runCatching { next.run() }
        }
    }

    val size: Int get() = lock.withLock { waiting.size }

    /** Takes [item] to be sent; false when there's no room for it. */
    fun post(item: Item): Boolean {
        val taken = lock.withLock {
            val key = item.key
            if (key != null) {
                if (lastHold.size > MAX_KEYS) lastHold.clear()
                item.starts = lastHold.put(key, item.hold) != item.hold
                if (!item.starts && mergeLocked(key, item)) return true
            }
            if (waiting.size >= maxEntries) {
                false
            } else {
                waiting.addLast(item)
                notEmpty.signal()
                true
            }
        }
        if (!taken) onFull()
        return taken
    }

    /** Puts [item] into the last one of [key] that waits, with nothing but other moves after it. */
    private fun mergeLocked(key: String, item: Item): Boolean {
        for (i in waiting.indices.reversed()) {
            val earlier = waiting[i]
            val its = earlier.key ?: return false
            if (its != key) continue
            if (earlier.starts || earlier.hold != item.hold) return false
            waiting[i] = item.after(earlier)
            return true
        }
        return false
    }

    override fun execute(command: Runnable) {
        post(Task(command))
    }

    companion object {
        const val MAX_ENTRIES = 1024
        private const val MAX_KEYS = 64
    }
}

/** A line for the helper, sent with [send]. */
internal class HelperLine(val to: Any, val line: String, private val send: (String) -> Unit) : HelperOutbox.Item() {
    private val move = Move.of(line)
    override val key = move?.let { "${System.identityHashCode(to)} ${it.key}" }
    override val hold: Any = move?.hold.orEmpty()

    override fun after(earlier: HelperOutbox.Item): HelperOutbox.Item =
        if (earlier is HelperLine && move != null && earlier.move != null) HelperLine(to, move.after(earlier.move), send) else this

    override fun run() = send(line)

    /** A line that moves something: [added] to where it is ([parts] with the sums last), or a place or state of its own. */
    private class Move(val key: String, val hold: String, private val line: String, private val added: Pair<Float, Float>?, private val build: (Float, Float) -> String) {
        /** The line for [earlier] and this one together. */
        fun after(earlier: Move): String {
            val mine = added ?: return line
            val its = earlier.added ?: return line
            return build(its.first + mine.first, its.second + mine.second)
        }

        companion object {
            fun of(line: String): Move? {
                val display = if (line.startsWith("@")) line.substringBefore(' ') + " " else ""
                val p = line.removePrefix(display).split(' ')
                fun state(key: String, hold: String = "") = Move(display + key, hold, line, null) { _, _ -> line }
                return when {
                    p[0] == "M" && p.size == 3 -> state("M 0")
                    p[0] == "MT" && p.size == 5 && p[2] == "M" -> state("M ${p[1]}")
                    p[0] == "G" && p.size == 8 -> state("G", hold = p[1])
                    // The PC's mouse where it is now, with what the wheel turned in all. Its going away stands alone.
                    p[0] == MouseEvents.NAME && p.size == 7 && p[6] == "0" -> {
                        val by = (p[4].toFloatOrNull() ?: return null) to (p[5].toFloatOrNull() ?: return null)
                        Move(display + p[0], p[3], line, by) { dx, dy -> "$display${p[0]} ${p[1]} ${p[2]} ${p[3]} $dx $dy 0" }
                    }
                    p[0] == "S" && p.size == 5 -> {
                        val by = (p[3].toFloatOrNull() ?: return null) to (p[4].toFloatOrNull() ?: return null)
                        Move(display + "S", "", line, by) { dx, dy -> "${display}S ${p[1]} ${p[2]} $dx $dy" }
                    }
                    // The wheel as a finger: `SF x y dx dy` and the display's size and density.
                    p[0] == "SF" && p.size == 8 -> {
                        val by = (p[3].toFloatOrNull() ?: return null) to (p[4].toFloatOrNull() ?: return null)
                        Move(display + "SF", p.drop(5).joinToString(" "), line, by) { dx, dy ->
                            "${display}SF ${p[1]} ${p[2]} $dx $dy ${p[5]} ${p[6]} ${p[7]}"
                        }
                    }
                    // The PC's mouse in counts. The wheel goes by notches, as they are.
                    p[0] == "FM" && p.size == 5 && p[4] == "0" -> {
                        val by = (p[1].toFloatOrNull() ?: return null) to (p[2].toFloatOrNull() ?: return null)
                        Move("FM", p[3], line, by) { dx, dy -> "FM ${dx.toInt()} ${dy.toInt()} ${p[3]} 0" }
                    }
                    else -> null
                }
            }
        }
    }
}

/** The PC's input for [target] (the phone's screen, or an app window's display), done with [handle] once it's its turn. */
internal class HelperInput(
    private val target: String,
    val event: MirrorInputEvent,
    private val handle: (MirrorInputEvent) -> Unit,
) : HelperOutbox.Item() {
    override val key: String? = when (event) {
        is MirrorInputEvent.Touch -> if (event.action == TouchPhase.MOVE) "$target touch ${event.pointer}" else null
        // Each page is one of its own.
        is MirrorInputEvent.Scroll -> if (event.page) null else "$target scroll"
        is MirrorInputEvent.Gamepad -> "$target gamepad"
        is MirrorInputEvent.Mouse -> if (event.away) null else "$target mouse"
        else -> null
    }
    override val hold: Any = when (event) {
        is MirrorInputEvent.Gamepad -> event.buttons
        is MirrorInputEvent.Mouse -> event.buttons
        else -> Unit
    }

    override fun after(earlier: HelperOutbox.Item): HelperOutbox.Item {
        val was = (earlier as? HelperInput)?.event
        if (was is MirrorInputEvent.Mouse && event is MirrorInputEvent.Mouse) {
            return HelperInput(target, event.copy(dx = was.dx + event.dx, dy = was.dy + event.dy), handle)
        }
        val before = was as? MirrorInputEvent.Scroll ?: return this
        val now = event as? MirrorInputEvent.Scroll ?: return this
        return HelperInput(target, now.copy(dx = before.dx + now.dx, dy = before.dy + now.dy), handle)
    }

    override fun run() = handle(event)
}
