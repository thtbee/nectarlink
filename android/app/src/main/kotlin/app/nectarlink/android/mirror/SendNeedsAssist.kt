// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

/**
 * When a PC whose Enter should press the app's Send is told that this phone only pressed Enter,
 * because Assist is off. Someone may type many lines that way on purpose, so it's told once for a
 * window, and again only after [AGAIN_MS].
 */
internal class SendNeedsAssist {
    private val told = HashMap<Pair<String, UInt>, Long>()

    /** Whether to tell [pcId] now about its window [session]. [comes]: Assist turns itself on for PCs. */
    @Synchronized
    fun tell(pcId: String, session: UInt, assistRunning: Boolean, comes: Boolean, nowMs: Long): Boolean {
        if (assistRunning || comes) return false
        told.values.removeAll { nowMs - it >= AGAIN_MS }
        return told.putIfAbsent(pcId to session, nowMs) == null
    }

    companion object {
        const val AGAIN_MS = 10 * 60_000L
    }
}
