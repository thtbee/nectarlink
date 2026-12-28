// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.content.Context
import android.os.SystemClock
import android.provider.Settings
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.elevated.Elevated

/**
 * Whether someone here still touches this phone, while another device touches it too. To Android
 * every touch is one, so with a viewer at work the screen would never go off by itself. This
 * keeps its own time: the viewer's touches don't count.
 *
 * Without a viewer's touch for as long as the screen stays on, Android's own time is right
 * again: the screen would have gone off, had nobody here used the phone.
 */
internal class OwnTouch {
    private var viewerAt = 0L
    private var ownAt = 0L

    fun viewer(now: Long, staysOnMs: Long) {
        if (viewerAt == 0L || now - viewerAt >= staysOnMs) ownAt = maxOf(ownAt, now)
        viewerAt = now
    }

    fun own(now: Long) {
        ownAt = maxOf(ownAt, now)
    }

    /** Whether only the viewer touched the phone for [staysOnMs]. */
    fun isOver(now: Long, staysOnMs: Long): Boolean = viewerAt > ownAt && now - ownAt >= staysOnMs
}

/** [OwnTouch] for the view there is now, and whether its viewer touched anything. */
internal object ViewerTouches {
    /** A touch this soon after one from another device may be that one's. */
    internal const val MAYBE_THEIRS_MS = 1_500L
    /** Android's shortest is 15 seconds. */
    private const val SHORTEST_MS = 15_000L
    private const val DEFAULT_MS = 30_000L

    private var touch = OwnTouch()
    @Volatile private var fromElsewhereAt = 0L

    /** Whether another phone sees this screen now. */
    @Volatile var viewed = false
        private set

    /** Whether its viewer touched or typed anything. */
    @Volatile var used = false
        private set

    @Synchronized
    fun viewStarts() {
        touch = OwnTouch()
        used = false
        viewed = true
        InputService.feelTouches()
    }

    fun viewEnds() {
        viewed = false
        InputService.feelTouches()
    }

    /** The viewer touches or types. */
    @Synchronized
    fun viewer(context: Context, now: Long = SystemClock.uptimeMillis()) {
        used = true
        fromElsewhereAt = now
        touch.viewer(now, staysOnMs(context))
    }

    /** Another device's touch is played now, later than it came. */
    fun played(now: Long = SystemClock.uptimeMillis()) {
        fromElsewhereAt = now
    }

    /** A finger on this phone's own glass, as its kernel says (the Elevated helper). */
    @Synchronized
    fun own(now: Long = SystemClock.uptimeMillis()) = touch.own(now)

    /**
     * A touch somewhere on the screen at [at], as a window of ours feels it: it doesn't say whose.
     * Not asked where the helper knows better.
     */
    fun felt(at: Long) {
        if (!BuildConfig.PLAY && Elevated.supportsMultiTouch && Elevated.takesInput(InputService.running)) return
        if (at - fromElsewhereAt >= MAYBE_THEIRS_MS) own(at)
    }

    @Synchronized
    fun isOver(context: Context, now: Long = SystemClock.uptimeMillis()): Boolean =
        viewed && touch.isOver(now, staysOnMs(context))

    /** How long the screen stays on by itself, by Android's setting. */
    private fun staysOnMs(context: Context): Long =
        runCatching { Settings.System.getLong(context.contentResolver, Settings.System.SCREEN_OFF_TIMEOUT, DEFAULT_MS) }
            .getOrDefault(DEFAULT_MS).takeIf { it > 0 }?.coerceAtLeast(SHORTEST_MS) ?: DEFAULT_MS
}
