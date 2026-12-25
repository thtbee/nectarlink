// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.clipboard

import java.security.MessageDigest

/**
 * Decides whether a clip already on the phone's clipboard before NectarLink
 * started (or while the Elevated helper wasn't connected) should be synced
 * once when the app starts or the helper connects (#1315).
 *
 * Without Elevated running nothing changes: Android blocks background reads
 * and HyperOS hides pre-launch clips from the app itself. With Elevated
 * running and clipboard sharing on, the current clip is read once through the
 * shell helper and synced like a fresh copy only when it is newer than what
 * was last synced, never looping a clip NectarLink already synced or wrote.
 */
object StartupClipboardSync {
    /** How long after start or helper connect a newly-connecting PC still receives the startup clip. */
    const val CONNECT_WINDOW_MS: Long = 30_000L

    /** What was last synced between this phone and a paired device (in either direction). */
    data class LastSynced(
        /** Epoch ms when the last clip was synced (at least the clip's own timestamp when known), or 0 if never. */
        val timestampMs: Long = 0L,
        /** SHA-256 hex of the last synced text and HTML, or null if none was recorded yet. */
        val contentHash: String? = null,
    )

    /** The clip currently on the phone's clipboard as read through the Elevated helper. */
    data class Candidate(
        val text: String,
        val html: String?,
        val sensitive: Boolean,
        val own: Boolean,
        val timestampMs: Long,
    )

    sealed interface Decision {
        data class SyncText(val text: String, val html: String?) : Decision
        data class SyncSensitive(val text: String) : Decision
        data class Skip(val reason: SkipReason) : Decision
    }

    enum class SkipReason {
        ELEVATED_NOT_RUNNING,
        SHARING_OFF,
        EMPTY,
        OWN_CLIP,
        RECENT_ECHO,
        SENSITIVE_DISABLED,
        SAME_CONTENT,
        NOT_NEWER,
    }

    /**
     * Stable SHA-256 hex digest of normalized `(text, html)` so plaintext
     * clipboard contents (including passwords) are never written to preferences.
     */
    fun contentHash(text: String, html: String?): String {
        val normalized = text.replace("\r\n", "\n").replace('\r', '\n')
        val cleanHtml = html?.takeIf(String::isNotBlank).orEmpty()
        val digest = MessageDigest.getInstance("SHA-256")
        digest.update(normalized.toByteArray(Charsets.UTF_8))
        digest.update(0.toByte())
        digest.update(cleanHtml.toByteArray(Charsets.UTF_8))
        return digest.digest().joinToString("") { "%02x".format(it) }
    }

    /**
     * Seeds [LastSynced] from the newest clipboard history entry when no
     * persisted marker exists yet (for example right after upgrading from an
     * earlier version), so a clip synced before the upgrade isn't sent again.
     */
    fun effectiveLastSynced(
        persisted: LastSynced,
        latestHistoryTimestampSec: Long?,
        latestHistoryText: String?,
    ): LastSynced {
        if (persisted.timestampMs > 0L) return persisted
        val historySec = latestHistoryTimestampSec ?: return persisted
        if (historySec <= 0L) return persisted
        // History timestamps are whole seconds; use the end of that second so a
        // clip copied in the same second isn't treated as newer.
        val seededMs = historySec * 1_000L + 999L
        val seededHash = latestHistoryText?.takeIf(String::isNotBlank)?.let { contentHash(it, null) }
        return LastSynced(timestampMs = seededMs, contentHash = seededHash)
    }

    /** Pure decision for whether [candidate] should sync as a fresh copy on start/connect. */
    fun decide(
        elevatedRunning: Boolean,
        sharingEnabled: Boolean,
        candidate: Candidate?,
        lastSynced: LastSynced,
        recentEcho: Boolean,
        syncPasswords: Boolean,
        play: Boolean = false,
    ): Decision {
        if (!elevatedRunning) return Decision.Skip(SkipReason.ELEVATED_NOT_RUNNING)
        if (!sharingEnabled) return Decision.Skip(SkipReason.SHARING_OFF)
        if (candidate == null || candidate.text.isBlank()) return Decision.Skip(SkipReason.EMPTY)
        if (candidate.own) return Decision.Skip(SkipReason.OWN_CLIP)
        if (recentEcho) return Decision.Skip(SkipReason.RECENT_ECHO)
        if (candidate.sensitive && (play || !syncPasswords)) return Decision.Skip(SkipReason.SENSITIVE_DISABLED)

        val cleanHtml = if (candidate.sensitive) null else candidate.html?.takeIf(String::isNotBlank)
        val hash = contentHash(candidate.text, cleanHtml)
        if (lastSynced.contentHash != null && hash == lastSynced.contentHash) {
            return Decision.Skip(SkipReason.SAME_CONTENT)
        }
        if (lastSynced.timestampMs > 0L && candidate.timestampMs > 0L && candidate.timestampMs <= lastSynced.timestampMs) {
            return Decision.Skip(SkipReason.NOT_NEWER)
        }
        return if (candidate.sensitive) {
            Decision.SyncSensitive(candidate.text)
        } else {
            Decision.SyncText(candidate.text, cleanHtml)
        }
    }

    /**
     * Ensures the startup clip read runs at most once per `(coreRunId, helperGeneration)`
     * pair, waits briefly if the helper connects just before a PC finishes coming online,
     * and cancels itself if a live copy or incoming PC clip arrives first.
     */
    class Gate(private val connectWindowMs: Long = CONNECT_WINDOW_MS) {
        private var currentCoreRunId: Long = 0L
        private var settledKey: Pair<Long, Long>? = null
        private var inFlightKey: Pair<Long, Long>? = null
        private var windowKey: Pair<Long, Long>? = null
        private var windowOpenedAtMs: Long = 0L

        @Synchronized
        fun onCoreStarted(coreRunId: Long) {
            if (coreRunId > 0L) currentCoreRunId = coreRunId
        }

        /**
         * A live copy or incoming PC clip happened on [helperGeneration]:
         * no pre-start clip remains to sync for this run and helper connection.
         */
        @Synchronized
        fun onLiveActivity(helperGeneration: Long) {
            if (currentCoreRunId > 0L && helperGeneration > 0L) {
                settledKey = currentCoreRunId to helperGeneration
            }
        }

        @Synchronized
        fun isSettled(coreRunId: Long, helperGeneration: Long): Boolean =
            settledKey == (coreRunId to helperGeneration)

        /**
         * Returns `true` when the caller owns the single startup clipboard read for
         * `(coreRunId, helperGeneration)`. Must be paired with [finishAttempt].
         */
        @Synchronized
        fun beginAttempt(
            coreRunId: Long,
            helperGeneration: Long,
            elevatedRunning: Boolean,
            hasOnlineTarget: Boolean,
            nowElapsedMs: Long,
        ): Boolean {
            if (coreRunId <= 0L || helperGeneration <= 0L || !elevatedRunning) return false
            val key = coreRunId to helperGeneration
            if (key == settledKey || key == inFlightKey) return false
            if (windowKey != key) {
                windowKey = key
                windowOpenedAtMs = nowElapsedMs
            }
            val elapsed = nowElapsedMs - windowOpenedAtMs
            if (elapsed > connectWindowMs) {
                settledKey = key
                return false
            }
            if (!hasOnlineTarget) return false
            inFlightKey = key
            return true
        }

        @Synchronized
        fun finishAttempt(coreRunId: Long, helperGeneration: Long, settled: Boolean) {
            val key = coreRunId to helperGeneration
            if (inFlightKey == key) inFlightKey = null
            if (settled) settledKey = key
        }
    }
}
