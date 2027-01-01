// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.content.Context
import android.os.SystemClock
import android.provider.Settings
import app.nectarlink.android.elevated.DeviceControl
import app.nectarlink.android.elevated.InputServer

/**
 * Whether someone here still touches this phone, while another device touches it too. To Android
 * every touch is one, so with a viewer at work the screen would never go off by itself. This
 * keeps its own time: the viewer's touches don't count.
 *
 * After a break of the viewer's as long as the screen stays on, somebody or something here kept
 * it on: the time starts over. A video does that too, so only [BREAKS] times between two touches
 * of someone here.
 */
internal class OwnTouch {
    private var viewerAt = 0L
    private var ownAt = 0L
    private var breaks = 0

    fun viewer(now: Long, staysOnMs: Long) {
        if ((viewerAt == 0L || now - viewerAt >= staysOnMs) && breaks < BREAKS) {
            breaks++
            ownAt = maxOf(ownAt, now)
        }
        viewerAt = now
    }

    fun own(now: Long) {
        breaks = 0
        ownAt = maxOf(ownAt, now)
    }

    /** Whether only the viewer touched the phone for [staysOnMs]. */
    fun isOver(now: Long, staysOnMs: Long): Boolean = viewerAt > ownAt && now - ownAt >= staysOnMs

    companion object {
        /** The viewer's first touch is one of them. */
        const val BREAKS = 3
    }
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

    /** How long the screen stays on by itself, as it was when the view began: the viewer could change it. */
    private var staysOnMs = DEFAULT_MS

    /** Whether the helper reads the touchscreen itself, which is surer than what our windows feel. */
    @Volatile private var helperWatches = false

    /** Whether another phone sees this screen now. */
    @Volatile var viewed = false
        private set

    /** Whether its viewer touched or typed anything. */
    @Volatile var used = false
        private set

    @Synchronized
    fun viewStarts(context: Context) {
        touch = OwnTouch()
        staysOnMs = screenStaysOnMs(context)
        used = false
        helperWatches = false
        // A touchpad's pointer goes, with a button it holds: it rests from here on.
        DeviceControl.stop()
        viewed = true
        InputService.feelTouches()
    }

    fun viewEnds() {
        viewed = false
        InputService.feelTouches()
    }

    /** The viewer touches or types. */
    @Synchronized
    fun viewer(now: Long = SystemClock.uptimeMillis()) {
        used = true
        fromElsewhereAt = now
        touch.viewer(now, staysOnMs)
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
     * Not asked while the helper watches.
     */
    fun felt(at: Long) {
        if (helperWatches) return
        if (at - fromElsewhereAt >= MAYBE_THEIRS_MS) own(at)
    }

    /** What the helper says of touches, in a [line] of its own; false for any other line. */
    fun helperSaid(line: String): Boolean {
        when (line) {
            InputServer.TOUCHED_HERE -> own()
            InputServer.WATCHING -> helperWatches = true
            InputServer.VIEWER_PLAYS -> played()
            else -> return false
        }
        return true
    }

    /** The helper is gone: our windows are asked again. */
    fun helperGone() {
        helperWatches = false
    }

    @Synchronized
    fun isOver(now: Long = SystemClock.uptimeMillis()): Boolean = viewed && touch.isOver(now, staysOnMs)

    /** By Android's setting. */
    private fun screenStaysOnMs(context: Context): Long =
        runCatching { Settings.System.getLong(context.contentResolver, Settings.System.SCREEN_OFF_TIMEOUT, DEFAULT_MS) }
            .getOrDefault(DEFAULT_MS).takeIf { it > 0 }?.coerceAtLeast(SHORTEST_MS) ?: DEFAULT_MS
}
