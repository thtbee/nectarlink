// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

/**
 * The touchpad movement waiting to go to a PC. Touch samples come faster than
 * they're sent, so they add up here while one send is on its way.
 */
internal class PendingMove {
    data class Move(val pcId: String, val dx: Float, val dy: Float)

    private var waiting: Move? = null

    /** Adds a movement for [pcId]; true when nothing was waiting, so a send has to be queued. */
    @Synchronized
    fun add(pcId: String, dx: Float, dy: Float): Boolean {
        val before = waiting
        waiting = if (before?.pcId == pcId) Move(pcId, before.dx + dx, before.dy + dy) else Move(pcId, dx, dy)
        return before == null
    }

    /**
     * What's waiting, which then isn't any more: to send it, or to let it go when
     * its send never runs. Left waiting, no later movement would be sent (#1631).
     */
    @Synchronized
    fun take(): Move? = waiting.also { waiting = null }
}
