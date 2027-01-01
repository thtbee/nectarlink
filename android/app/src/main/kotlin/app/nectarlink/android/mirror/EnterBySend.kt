// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

/**
 * When a PC hears that its Enter left the text beside a Send button, so it can ask whether Enter
 * should send. The PC asks its user only once, so it's told once for a window, and again only after
 * [AGAIN_MS]. Finding the button means going through the app's screen: Enters that come quickly
 * are looked at only once.
 */
internal class EnterBySend {
    private val told = HashMap<Pair<String, UInt>, Long>()
    private var lookedAt: Long? = null

    /** Whether to look now, after an Enter from [pcId] in its window [session]. */
    @Synchronized
    fun look(pcId: String, session: UInt, nowMs: Long): Boolean {
        told.values.removeAll { nowMs - it >= AGAIN_MS }
        if ((pcId to session) in told || lookedAt?.let { nowMs - it < LOOK_EVERY_MS } == true) return false
        lookedAt = nowMs
        return true
    }

    /** The PC [pcId] is told now about its window [session]. */
    @Synchronized
    fun told(pcId: String, session: UInt, nowMs: Long) {
        told[pcId to session] = nowMs
    }

    companion object {
        const val AGAIN_MS = 60_000L
        const val LOOK_EVERY_MS = 1_000L
    }
}
