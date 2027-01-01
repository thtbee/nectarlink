// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import java.io.IOException
import java.io.Reader
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.thread
import kotlin.concurrent.withLock

/**
 * The app's control connection as the helper serves it: reads its lines and
 * hands input to one thread and shell commands and the screen's power
 * ([isCommand]) to another, each in order. So a command that takes seconds
 * (uninstalling an app, Wi-Fi) holds up no touch, key or pasted text.
 */
internal class HelperControl(
    private val reader: Reader,
    private val input: (String) -> Unit,
    private val command: (String) -> Unit,
    /** Sends a line back to the app. */
    private val reply: (String) -> Unit,
    private val stuckMs: Long = STUCK_MS,
    private val now: () -> Long = { System.nanoTime() / 1_000_000 },
) {
    private val inputs = InputCommandQueue()
    private val commands = HelperCommands()
    /** Since when the input thread is on one line; null between lines. */
    @Volatile private var inputSince: Long? = null

    /**
     * Serves the connection until it ends, starting with [first]. True when
     * the app told the helper to stop ([InputServer.QUIT]). What was still
     * waiting is dropped, and what's being done gets a moment to finish.
     */
    fun run(first: String?): Boolean {
        val inputThread = thread(isDaemon = true, name = "input-dispatch") {
            while (true) {
                val line = inputs.take() ?: break
                inputSince = now()
                runCatching { input(line) }.onFailure { System.err.println("input failed: ${InputDiag.unwrapCause(it)}") }
                inputSince = null
            }
        }
        val commandThread = thread(isDaemon = true, name = "helper-commands") {
            while (true) {
                val line = commands.take() ?: break
                runCatching { command(line) }.onFailure { System.err.println("command failed: ${InputDiag.unwrapCause(it)}") }
            }
        }
        try {
            var line = if (first == "H") next() else first
            while (line != null) {
                if (line == InputServer.QUIT) return true
                val taken = when {
                    line == "H" -> true
                    line.startsWith("PING ") -> {
                        answerPing(line)
                        true
                    }
                    isCommand(line) -> commands.put(line)
                    else -> inputs.put(line)
                }
                if (!taken) break
                line = next()
            }
            return false
        } finally {
            inputs.close()
            commands.close()
            runCatching {
                inputThread.join(FINISH_MS)
                commandThread.join(FINISH_MS)
            }
        }
    }

    /**
     * `PING <seq>`: the app checks this connection is still served (#528).
     * Answered here, so a long queue doesn't make the helper look gone, but
     * not while the input thread hangs on one line: then it is as good as gone.
     */
    private fun answerPing(line: String) {
        val seq = line.removePrefix("PING ").trim().toLongOrNull() ?: return
        val since = inputSince
        if (since == null || now() - since < stuckMs) runCatching { reply("SW $seq ok") }
    }

    /** The next line, or null when the connection ended. One that's too long is left out, saying so if it's waited for. */
    private fun next(): String? = with(InputServer) {
        try {
            reader.nextLineThatFits { start ->
                System.err.println("left out a line longer than $MAX_LINE_CHARS")
                val (verb, seq) = start.split(' ', limit = 3).takeIf { it.size > 1 } ?: return@nextLineThatFits
                if (verb == "BW") seq.toLongOrNull()?.let { runCatching { this@HelperControl.reply("SW $it fail") } }
            }
        } catch (_: IOException) {
            null
        }
    }

    companion object {
        /** How long the input thread may take over one line before the helper counts as stuck. */
        const val STUCK_MS = 10_000L
        private const val FINISH_MS = 2_000L

        /** A shell command (`C`, `CW`) or the screen's power (`P`), for the phone itself. */
        fun isCommand(line: String): Boolean = line.startsWith("C ") || line.startsWith("CW ") || line.startsWith("P ")
    }
}

/**
 * The commands waiting for the helper's command thread, in order. A slider
 * sends many: of values in a row for the same thing (the brightness, the
 * screen's power), only the newest is kept.
 */
internal class HelperCommands(private val maxEntries: Int = MAX_ENTRIES) {
    private val lock = ReentrantLock()
    private val changed = lock.newCondition()
    private val waiting = ArrayDeque<String>()
    private var closed = false

    /** Adds [line], waiting while there's no room. False once closed. */
    fun put(line: String): Boolean = lock.withLock {
        val what = settingOf(line)
        if (!closed && what != null && waiting.lastOrNull()?.let { settingOf(it) } == what) {
            waiting[waiting.lastIndex] = line
            return true
        }
        while (!closed && waiting.size >= maxEntries) changed.await()
        if (closed) return false
        waiting.addLast(line)
        changed.signalAll()
        true
    }

    /** The next one, waiting for it; null once closed. */
    fun take(): String? = lock.withLock {
        while (!closed && waiting.isEmpty()) changed.await()
        if (closed) return null
        waiting.removeFirst().also { changed.signalAll() }
    }

    fun close() = lock.withLock {
        closed = true
        waiting.clear()
        changed.signalAll()
    }

    companion object {
        const val MAX_ENTRIES = 256

        /** What [line] sets, when a later value makes it pointless. */
        private fun settingOf(line: String): String? = when {
            line.startsWith("P ") -> "P"
            line.startsWith("C ${HelperAllowedCommands.BRIGHTNESS_PREFIX}") -> HelperAllowedCommands.BRIGHTNESS_PREFIX
            else -> null
        }
    }
}
