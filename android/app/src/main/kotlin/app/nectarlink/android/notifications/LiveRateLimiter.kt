// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import app.nectarlink.core.Notification as Mirrored

/**
 * Coalesces rapid updates to live/ongoing notifications to at most one update
 * per [windowMs] (1 second) per notification `key`, and silent updates to
 * other notifications to at most one per [silentWindowMs] (2 seconds).
 *
 * - The first post of a key goes out immediately.
 * - Updates arriving within the window of the last sent post for that key
 *   replace the pending state and schedule a single runnable for the end of
 *   the window so the final state is always delivered.
 * - A non-live notification that alerts (not silent) cancels any pending
 *   runnable for that key and goes out immediately, so the PC alerts with it.
 * - [cancel] and [clear] immediately unschedule pending runnables so no timers
 *   run when idle or after a notification is removed.
 */
internal class LiveRateLimiter(
    private val windowMs: Long = DEFAULT_WINDOW_MS,
    private val silentWindowMs: Long = DEFAULT_SILENT_WINDOW_MS,
    private val nowMs: () -> Long = SystemClock::elapsedRealtime,
    private val schedule: (Runnable, Long) -> Unit,
    private val unschedule: (Runnable) -> Unit,
    private val deliver: (Mirrored) -> Unit,
) {
    constructor(
        handler: Handler = Handler(Looper.getMainLooper()),
        deliver: (Mirrored) -> Unit,
    ) : this(
        windowMs = DEFAULT_WINDOW_MS,
        silentWindowMs = DEFAULT_SILENT_WINDOW_MS,
        nowMs = SystemClock::elapsedRealtime,
        schedule = { r, delayMs -> handler.postDelayed(r, delayMs) },
        unschedule = { r -> handler.removeCallbacks(r) },
        deliver = deliver,
    )

    private class Entry(
        var lastSentAtMs: Long,
        /** How long after a sent post the next one for this key waits. */
        var windowMs: Long,
        var pending: Mirrored? = null,
        var runnable: Runnable? = null,
    )

    private val entries = HashMap<String, Entry>()

    @Synchronized
    fun onPosted(notification: Mirrored) {
        val now = nowMs()
        pruneExpired(now)
        val key = notification.key

        val live = notification.live
        val window = when {
            live != null -> windowMs
            // Apps post these again for changes the PC doesn't show (a timer, a
            // progress bar), each time with the picture and avatars.
            notification.silent -> silentWindowMs
            else -> {
                cancel(key)
                deliver(notification)
                return
            }
        }

        val progress = live?.progress
        val max = live?.max
        val isComplete = live != null && !live.indeterminate && progress != null && max != null &&
            max > 0u && progress >= max
        val existing = entries[key]
        // The window of the post last sent: one that goes from live to plain
        // silent still waits out the shorter one it started with.
        if (existing == null || isComplete || now - existing.lastSentAtMs >= minOf(existing.windowMs, window)) {
            existing?.runnable?.let(unschedule)
            entries[key] = Entry(lastSentAtMs = now, windowMs = window)
            deliver(notification)
            return
        }

        existing.pending = notification
        val tightened = window < existing.windowMs
        existing.windowMs = minOf(existing.windowMs, window)
        if (existing.runnable == null || tightened) {
            existing.runnable?.let(unschedule)
            val delayMs = (existing.windowMs - (now - existing.lastSentAtMs)).coerceAtLeast(1L)
            lateinit var task: Runnable
            task = Runnable { flush(key, task) }
            existing.runnable = task
            schedule(task, delayMs)
        }
    }

    @Synchronized
    private fun flush(key: String, task: Runnable) {
        val entry = entries[key] ?: return
        if (entry.runnable !== task) return
        entry.runnable = null
        val latest = entry.pending ?: return
        entry.pending = null
        entry.lastSentAtMs = nowMs()
        deliver(latest)
    }

    /** How long until an update of [key] would go out, 0 when it would at once. */
    @Synchronized
    fun waitFor(key: String): Long {
        val entry = entries[key] ?: return 0L
        return (entry.windowMs - (nowMs() - entry.lastSentAtMs)).coerceIn(0L, entry.windowMs)
    }

    /** Cancels any pending throttled update for [key] and forgets its timer state. */
    @Synchronized
    fun cancel(key: String) {
        val removed = entries.remove(key) ?: return
        removed.runnable?.let(unschedule)
        removed.runnable = null
        removed.pending = null
    }

    /** Cancels all pending throttled updates and clears all state. */
    @Synchronized
    fun clear() {
        for (entry in entries.values) {
            entry.runnable?.let(unschedule)
        }
        entries.clear()
    }

    @Synchronized
    internal fun pendingCountForTest(): Int = entries.values.count { it.runnable != null }

    private fun pruneExpired(now: Long) {
        val iter = entries.entries.iterator()
        while (iter.hasNext()) {
            val e = iter.next().value
            if (e.runnable == null && e.pending == null && now - e.lastSentAtMs >= e.windowMs) {
                iter.remove()
            }
        }
    }

    companion object {
        const val DEFAULT_WINDOW_MS = 1_000L
        const val DEFAULT_SILENT_WINDOW_MS = 2_000L
    }
}
