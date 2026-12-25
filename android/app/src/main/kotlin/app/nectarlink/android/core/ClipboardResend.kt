// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.core.FfiQueueStatus

/**
 * What to do with clips still in the send queue for one PC (#1197).
 *
 * A clip whose send failed (a PC back from sleep often times out on the
 * first try) is sent again by itself while the PC is connected: once per
 * connection, and only the newest. It's dropped instead when something newer
 * already went to that PC, or when it's older than [FRESH_MS], since an old
 * clip landing on the PC's clipboard would replace whatever is there now.
 * Clips older than the newest one are always dropped: only the newest would
 * be left on the PC's clipboard anyway.
 */
internal object ClipboardResend {
    /** How long a failed clip is still worth sending again by itself. */
    const val FRESH_MS: Long = 5 * 60 * 1000L

    /** [resend] goes back in the queue; [drop] come off it. */
    data class Plan(val resend: String? = null, val drop: List<String> = emptyList()) {
        val isEmpty: Boolean get() = resend == null && drop.isEmpty()
    }

    /**
     * @param queue the send queue (any PCs; only [peerId]'s clips count).
     * @param lastSentAtMs when the user last started sending a clip to [peerId]
     *   that went or was queued, or `null`.
     * @param resent queue items already sent again by themselves on this connection.
     * @param mayResend [peerId] is connected and a failed clip may go again now;
     *   otherwise only what's replaced comes off.
     */
    fun plan(
        queue: List<QueueItemUi>,
        peerId: String,
        nowMs: Long,
        lastSentAtMs: Long?,
        resent: Set<String>,
        mayResend: Boolean,
    ): Plan {
        val clips = queue.filter { it.peerId == peerId && it.kind.isClipboard() }
        if (clips.isEmpty()) return Plan()
        // The newest by when it was queued; the queue's own order breaks a tie.
        val newest = clips.withIndex()
            .maxWithOrNull(compareBy<IndexedValue<QueueItemUi>>({ it.value.createdAtMs }, { it.index }))
            ?.value ?: return Plan()
        // One on its way is left alone, whatever its age.
        val older = clips.filter { it.id != newest.id && it.status !is FfiQueueStatus.Sending }.map { it.id }
        val finished = newest.status is FfiQueueStatus.Failed || newest.status is FfiQueueStatus.Expired
        if (!finished) return Plan(drop = older)
        val superseded = lastSentAtMs != null && lastSentAtMs > newest.createdAtMs
        val stale = newest.status is FfiQueueStatus.Expired || nowMs - newest.createdAtMs > FRESH_MS
        return when {
            superseded || stale -> Plan(drop = older + newest.id)
            mayResend && newest.id !in resent -> Plan(resend = newest.id, drop = older)
            else -> Plan(drop = older)
        }
    }
}
