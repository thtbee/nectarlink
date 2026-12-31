// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

/**
 * The starts of the phone's sound in one mirroring. Opening its stream can take a while, and
 * meanwhile the sound may be turned off, or the mirroring stopped: at most one start waits at a
 * time, and only the one that still does may begin a capture.
 */
internal class SoundStarts {
    private var newest = 0L
    /** The start that waits for its stream, or 0. */
    private var waiting = 0L

    /** A new start's number, or null while another one waits. */
    @Synchronized
    fun begin(): Long? {
        if (waiting != 0L) return null
        waiting = ++newest
        return waiting
    }

    /** A new start's number, in place of any other. */
    @Synchronized
    fun restart(): Long {
        waiting = ++newest
        return waiting
    }

    /** Whether [start] still waits. */
    @Synchronized
    fun waits(start: Long): Boolean = waiting == start

    /** Whether [start] may go on; it no longer waits. */
    @Synchronized
    fun take(start: Long): Boolean {
        if (waiting != start) return false
        waiting = 0L
        return true
    }

    /** Whatever waits doesn't go on. */
    @Synchronized
    fun cancel() {
        waiting = 0L
    }
}
