// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

import java.lang.reflect.InvocationTargetException

/**
 * Per-display diagnostics for [InputServer]'s input injection (#1509).
 *
 * Logs the first successful injection on each display, every transition between
 * working and failing, and repeated failures at most once per [REPEAT_FAILURE_MS]
 * so a drag or key burst never floods the log. Records display IDs, event kinds,
 * and error types only, never coordinates, typed text, or package names.
 */
internal class InputDiag(private val repeatFailureMs: Long = REPEAT_FAILURE_MS) {
    private data class Last(val key: String, val atMs: Long)

    private val byDisplay = HashMap<Int, Last>()

    /**
     * Notes a call to `injectInputEvent` on [display] for an event of [kind]
     * (`touch`, `scroll`, `key`, `gamepad`) that returned [injected] (`true`
     * when accepted, `false` when rejected by Android's input dispatcher).
     * Returns a log line when this outcome should be recorded, or null.
     */
    @Synchronized
    fun recordResult(
        display: Int,
        kind: String,
        injected: Boolean,
        hasSetDisplayId: Boolean,
        eventDisplay: Int?,
        nowMs: Long,
    ): String? {
        val mismatch = display > 0 && (!hasSetDisplayId || (eventDisplay != null && eventDisplay != display))
        val key = when {
            !injected -> "false:$kind:set=$hasSetDisplayId:ev=$eventDisplay"
            mismatch -> "mismatch:$kind:set=$hasSetDisplayId:ev=$eventDisplay"
            else -> "ok"
        }
        val prev = byDisplay[display]
        val isProblem = !injected || mismatch
        val shouldLog = when {
            prev == null -> true
            prev.key != key -> true
            isProblem && nowMs - prev.atMs >= repeatFailureMs -> true
            else -> false
        }
        if (!shouldLog) return null
        trimIfFull(display)
        byDisplay[display] = Last(key, nowMs)
        return when {
            !injected -> {
                val extra = buildString {
                    append("setDisplayId=$hasSetDisplayId")
                    if (eventDisplay != null) append(", eventDisplay=$eventDisplay")
                }
                "inject display=$display $kind returned false ($extra)"
            }
            mismatch -> "inject display=$display $kind ok, but setDisplayId=$hasSetDisplayId eventDisplay=$eventDisplay"
            else -> "inject display=$display $kind ok"
        }
    }

    /**
     * Notes an exception thrown by `injectInputEvent` on [display] for [kind].
     * Unwraps reflection wrappers so the real cause (such as `SecurityException`)
     * is logged, rate-limited per display.
     */
    @Synchronized
    fun recordFailure(display: Int, kind: String, error: Throwable, nowMs: Long): String? {
        val cause = unwrapCause(error)
        val name = cause.javaClass.simpleName.ifEmpty { cause.javaClass.name }
        val detail = cause.message?.replace('\n', ' ')?.replace('\r', ' ')?.trim()?.take(160).orEmpty()
        val key = "err:$name:$detail"
        val prev = byDisplay[display]
        if (prev != null && prev.key == key && nowMs - prev.atMs < repeatFailureMs) return null
        trimIfFull(display)
        byDisplay[display] = Last(key, nowMs)
        return if (detail.isNotEmpty()) {
            "inject display=$display $kind threw $name: $detail"
        } else {
            "inject display=$display $kind threw $name"
        }
    }

    /** Drops tracking for a closed display so a future reuse starts fresh. */
    @Synchronized
    fun forget(display: Int) {
        byDisplay.remove(display)
    }

    private fun trimIfFull(keeping: Int) {
        if (byDisplay.size >= MAX_DISPLAYS && keeping !in byDisplay) {
            val oldest = byDisplay.entries.minByOrNull { it.value.atMs }?.key
            if (oldest != null) byDisplay.remove(oldest)
        }
    }

    companion object {
        const val REPEAT_FAILURE_MS = 30_000L
        private const val MAX_DISPLAYS = 32

        /** Unwraps [InvocationTargetException] chains to the underlying cause. */
        fun unwrapCause(error: Throwable): Throwable {
            var current = error
            while (current is InvocationTargetException) {
                val next = current.targetException ?: current.cause ?: break
                if (next === current) break
                current = next
            }
            return current
        }
    }
}
