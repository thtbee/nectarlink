// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import java.util.concurrent.Executor
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock

/**
 * Finds the virtual mouse's pointer position in `dumpsys input` output without
 * matching another input device's pointer (#1455).
 */
internal object PointerPositionParser {
    private val POINTER_CALL = Regex(
        """(?i)Pointer\s*\(([^)]*)\)\s*(?:at\s*)?\(\s*([0-9]+(?:\.[0-9]+)?)\s*,\s*([0-9]+(?:\.[0-9]+)?)\s*\)""",
    )
    // The pointer's own id only: a bare first argument or `id=`, never `displayId=0`.
    private val ID_ZERO = Regex("""(?i)(?:^|,)\s*(?:id\s*=\s*)?0\s*(?:,|$)""")
    private val TOOL_MOUSE = Regex("""(?i)(?:^|[^A-Za-z0-9_])(?:tool(?:Type)?\s*=\s*)?(?:TOOL_TYPE_)?MOUSE\b""")
    private val POSITION_AT = Regex(
        """(?i)\bPosition\s*[:=]\s*\(\s*([0-9]+(?:\.[0-9]+)?)\s*,\s*([0-9]+(?:\.[0-9]+)?)\s*\)""",
    )
    private val ANY_DEVICE_ID = Regex("""\bDeviceId\s*\(\s*(\d+)\s*\)""")
    private val READER_DEVICE_LINE = Regex("""^\s*Device\s+\d+\s*:""")

    /**
     * The numbers Android gave the devices called [deviceName]: it lists one
     * once it reads its moves. Each device added gets a new number, so one just
     * taken away and still listed can be told from the next.
     */
    fun deviceIds(dump: String, deviceName: String): List<String> =
        Regex("""(?m)^\s*Device\s+(\d+)\s*:\s*${Regex.escape(deviceName)}\s*$""")
            .findAll(dump).map { it.groupValues[1] }.distinct().toList()

    /**
     * Returns `(x, y)` in pixels for [deviceName], or `null` when the device or
     * its pointer position isn't listed. Prefers an explicit `Pointer(...)`
     * entry and falls back to a `Position: (x, y)` line inside the matching
     * `DeviceId(<id>)` block (as emitted by some Android 14 / OEM dumps).
     */
    fun parse(dump: String, deviceName: String): Pair<Float, Float>? {
        if (deviceName.isEmpty()) return null
        val ids = deviceIds(dump, deviceName)
        if (ids.isEmpty()) return null

        val lines = dump.lines()
        var fallback: Pair<Float, Float>? = null

        for (id in ids) {
            val headerRegex = Regex("""\bDeviceId\s*\(\s*$id\s*\)\s*:?""")
            for (i in lines.indices) {
                val line = lines[i]
                val header = headerRegex.find(line) ?: continue
                val sameLine = sliceUntilOtherDevice(line.substring(header.range.last + 1), id)
                findPointer(sameLine)?.let { return it }
                if (fallback == null) fallback = findPosition(sameLine)

                val headerIndent = line.indexOfFirst { !it.isWhitespace() }.coerceAtLeast(0)
                for (j in (i + 1) until lines.size) {
                    val next = lines[j]
                    if (next.isBlank()) break
                    val indent = next.indexOfFirst { !it.isWhitespace() }
                    if (indent <= headerIndent) break
                    if (READER_DEVICE_LINE.containsMatchIn(next)) break
                    val other = ANY_DEVICE_ID.find(next)
                    if (other != null && other.groupValues[1] != id) break
                    val slice = sliceUntilOtherDevice(next, id)
                    findPointer(slice)?.let { return it }
                    if (fallback == null) fallback = findPosition(slice)
                }
            }
        }
        return fallback
    }

    private fun sliceUntilOtherDevice(text: String, id: String): String {
        val other = ANY_DEVICE_ID.findAll(text).firstOrNull { it.groupValues[1] != id } ?: return text
        return text.substring(0, other.range.first)
    }

    private fun findPointer(text: String): Pair<Float, Float>? {
        for (match in POINTER_CALL.findAll(text)) {
            val args = match.groupValues[1]
            if (ID_ZERO.containsMatchIn(args) && TOOL_MOUSE.containsMatchIn(args)) {
                toCoords(match.groupValues[2], match.groupValues[3])?.let { return it }
            }
        }
        return null
    }

    private fun findPosition(text: String): Pair<Float, Float>? {
        val match = POSITION_AT.find(text) ?: return null
        return toCoords(match.groupValues[1], match.groupValues[2])
    }

    private fun toCoords(xs: String, ys: String): Pair<Float, Float>? {
        val x = xs.toFloatOrNull() ?: return null
        val y = ys.toFloatOrNull() ?: return null
        return if (x.isFinite() && y.isFinite() && x >= 0f && y >= 0f) x to y else null
    }
}

/**
 * Runs slow `pointer.where` queries off the input loop on [executor], keeping
 * at most one query in flight and one waiting, and dropping replies that were
 * superseded by a newer request or invalidated by [cancel] (#1455).
 */
internal class PointerWhereRunner(
    private val query: () -> String,
    private val executor: Executor,
) {
    private val lock = Any()
    private var lastTicket = 0L
    private var cancelledBefore = 0L
    private var running = false
    private var pendingTicket: Long? = null
    private var pendingReply: ((String) -> Unit)? = null

    fun request(reply: (String) -> Unit) {
        val start: Boolean
        synchronized(lock) {
            val ticket = ++lastTicket
            pendingTicket = ticket
            pendingReply = reply
            start = !running
            if (start) running = true
        }
        if (start) {
            try {
                executor.execute(::drain)
            } catch (_: RejectedExecutionException) {
                synchronized(lock) {
                    running = false
                    pendingTicket = null
                    pendingReply = null
                }
            }
        }
    }

    fun cancel() {
        synchronized(lock) {
            cancelledBefore = ++lastTicket
            pendingTicket = null
            pendingReply = null
        }
    }

    private fun drain() {
        while (true) {
            val ticket: Long
            val reply: (String) -> Unit
            synchronized(lock) {
                val nextTicket = pendingTicket
                val nextReply = pendingReply
                if (nextTicket == null || nextReply == null) {
                    running = false
                    return
                }
                pendingTicket = null
                pendingReply = null
                ticket = nextTicket
                reply = nextReply
            }
            val answer = try {
                query()
            } catch (_: Throwable) {
                UNKNOWN
            }
            val deliver = synchronized(lock) { ticket >= cancelledBefore && ticket == lastTicket }
            if (deliver) {
                try {
                    reply(answer)
                } catch (_: Throwable) {
                }
            }
        }
    }

    companion object {
        const val UNKNOWN = "FP -1 -1"
    }
}

/**
 * Buffers control lines read from the helper socket so a busy injector doesn't
 * stall reading, and coalesces consecutive pure-motion `FM` lines (same held
 * buttons, no wheel, not crossing a button transition) by summing `dx`/`dy`
 * instead of replaying every stale move in a burst (#1455).
 */
internal class InputCommandQueue(private val maxEntries: Int = DEFAULT_MAX_ENTRIES) {
    private sealed interface Entry {
        data class Raw(val line: String) : Entry
        data class Move(
            val dx: Int,
            val dy: Int,
            val buttons: Int,
            val wheel: Int,
            val buttonChange: Boolean,
        ) : Entry
    }

    private data class ParsedMove(val dx: Int, val dy: Int, val buttons: Int, val wheel: Int)

    private val lock = ReentrantLock()
    private val notEmpty = lock.newCondition()
    private val notFull = lock.newCondition()
    private val entries = ArrayDeque<Entry>()
    private var closed = false
    private var lastButtons = 0

    /** Enqueues [line], coalescing into the tail `FM` when possible. Returns false once closed. */
    fun put(line: String): Boolean {
        val move = parseMove(line)
        lock.withLock {
            while (!closed) {
                if (move != null) {
                    val buttonChange = move.buttons != lastButtons
                    val tail = entries.lastOrNull()
                    if (!buttonChange &&
                        tail is Entry.Move &&
                        !tail.buttonChange &&
                        tail.buttons == move.buttons &&
                        tail.wheel == 0 &&
                        move.wheel == 0
                    ) {
                        entries[entries.lastIndex] = tail.copy(
                            dx = saturatingAdd(tail.dx, move.dx),
                            dy = saturatingAdd(tail.dy, move.dy),
                        )
                        return true
                    }
                    if (entries.size < maxEntries) {
                        lastButtons = move.buttons
                        entries.addLast(Entry.Move(move.dx, move.dy, move.buttons, move.wheel, buttonChange))
                        notEmpty.signal()
                        return true
                    }
                } else if (entries.size < maxEntries) {
                    if (line == "FX" || line.startsWith("FS ")) {
                        lastButtons = 0
                    }
                    entries.addLast(Entry.Raw(line))
                    notEmpty.signal()
                    return true
                }
                try {
                    notFull.await()
                } catch (_: InterruptedException) {
                    Thread.currentThread().interrupt()
                    return false
                }
            }
            return false
        }
    }

    /** Blocks until the next command is ready, or returns `null` when closed or interrupted. */
    fun take(): String? {
        lock.withLock {
            while (entries.isEmpty() && !closed) {
                try {
                    notEmpty.await()
                } catch (_: InterruptedException) {
                    Thread.currentThread().interrupt()
                    return null
                }
            }
            if (closed) return null
            val entry = entries.removeFirst()
            notFull.signal()
            return format(entry)
        }
    }

    /** Removes and returns the next queued command without blocking, or `null` if empty. */
    fun pollNow(): String? {
        lock.withLock {
            if (entries.isEmpty()) return null
            val entry = entries.removeFirst()
            notFull.signal()
            return format(entry)
        }
    }

    /** Discards queued commands and wakes any waiting reader or producer. */
    fun close() {
        lock.withLock {
            if (closed) return
            closed = true
            entries.clear()
            notEmpty.signalAll()
            notFull.signalAll()
        }
    }

    private fun format(entry: Entry): String = when (entry) {
        is Entry.Raw -> entry.line
        is Entry.Move -> "FM ${entry.dx} ${entry.dy} ${entry.buttons} ${entry.wheel}"
    }

    companion object {
        const val DEFAULT_MAX_ENTRIES = 1024

        private fun parseMove(line: String): ParsedMove? {
            if (!line.startsWith("FM ")) return null
            val parts = line.substring(3).split(' ')
            if (parts.size != 4) return null
            val dx = parts[0].toIntOrNull() ?: return null
            val dy = parts[1].toIntOrNull() ?: return null
            val buttons = parts[2].toIntOrNull() ?: return null
            val wheel = parts[3].toIntOrNull() ?: return null
            return ParsedMove(dx, dy, buttons, wheel)
        }

        private fun saturatingAdd(a: Int, b: Int): Int =
            (a.toLong() + b.toLong()).coerceIn(Int.MIN_VALUE.toLong(), Int.MAX_VALUE.toLong()).toInt()
    }
}
