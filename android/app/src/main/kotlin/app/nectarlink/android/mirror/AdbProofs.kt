// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

/**
 * Which PCs showed that they have USB debugging access to this phone, and when to ask one
 * again ([PcAdbAccess]). A proof counts for [HOLDS_MS] from when it was asked for, so taking
 * the access away on the phone shows within that time, and never past a [changed] cable or
 * debugging setting. [now] is a clock that only goes forward, in milliseconds.
 */
internal class AdbProofs(private val now: () -> Long) {
    private class Pc {
        var askedAt = 0L
        var asking = false
        var provedAt: Long? = null
        /** When it last didn't show it, or null: it may be asked at once. */
        var refusedAt: Long? = null
    }

    private val pcs = HashMap<String, Pc>()
    private var changes = 0L

    /** Whether [pcId] has shown it, recently enough to count. */
    @Synchronized
    fun holds(pcId: String): Boolean = pcs[pcId]?.let { holds(it) } == true

    private fun holds(pc: Pc): Boolean = pc.provedAt?.let { now() - it < HOLDS_MS } == true

    /**
     * Whether to ask [pcId] now: not while it's being asked, not while its proof is fresh, and
     * not again at once after a no, but sooner when that no is in its way ([blocked]). Returns
     * the ticket for [answered], which has to follow; null to leave it.
     */
    @Synchronized
    fun ask(pcId: String, blocked: Boolean): Long? {
        val pc = pcs.getOrPut(pcId) { Pc() }
        if (pc.asking) return null
        val refusedAt = pc.refusedAt
        val due = when {
            holds(pc) -> now() - (pc.provedAt ?: 0L) >= RENEW_MS
            refusedAt != null -> now() - refusedAt >= if (blocked) RETRY_BLOCKED_MS else RETRY_MS
            else -> true
        }
        if (!due) return null
        pc.asking = true
        pc.askedAt = now()
        return changes
    }

    /**
     * What came of the question with [ticket]. It counts only if nothing [changed] meanwhile;
     * returns whether it does. One that doesn't says nothing either way: ask again.
     */
    @Synchronized
    fun answered(pcId: String, ticket: Long, proved: Boolean): Boolean {
        val pc = pcs[pcId] ?: return false
        pc.asking = false
        if (ticket != changes) return false
        pc.provedAt = pc.askedAt.takeIf { proved }
        pc.refusedAt = if (proved) null else now()
        return true
    }

    /** How long ago the question [pcId] is still answering was asked, or null when there's none. */
    @Synchronized
    fun askingFor(pcId: String): Long? = pcs[pcId]?.takeIf { it.asking }?.let { now() - it.askedAt }

    /** The cable came out, or debugging was turned on or off: nothing shown before counts, and all may be asked again. */
    @Synchronized
    fun changed() {
        changes++
        for (pc in pcs.values) {
            pc.provedAt = null
            pc.refusedAt = null
        }
    }

    internal companion object {
        const val HOLDS_MS = 3 * 60_000L
        /** Asked again from here on, while the PC still acts here, so its proof doesn't run out under it. */
        const val RENEW_MS = 2 * 60_000L
        const val RETRY_MS = 60_000L
        const val RETRY_BLOCKED_MS = 5_000L
    }
}
