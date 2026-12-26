// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.clipboard

import java.security.MessageDigest

/**
 * Decision logic for automatic background phone-to-PC clipboard image sync (#1499),
 * shared with screenshot sync so the same picture is never echoed back or sent twice.
 */
object AutoClipboardImage {
    /** Automatic background image sync cap in MiB (under the 32 MiB wire limit). */
    const val MAX_MIB: Int = 20

    /** Maximum image size sent automatically from the phone clipboard (20 MiB). */
    const val MAX_BYTES: Long = MAX_MIB.toLong() * 1024L * 1024L

    /** Burst dedupe window for repeated clipboard callbacks of the same image. */
    const val AUTO_DEDUP_WINDOW_MS: Long = 5_000L

    /**
     * Cross-source dedupe window between clipboard sync and screenshot sync
     * (matches [app.nectarlink.android.photos.isFreshScreenshot]'s 15 s window).
     */
    const val SCREENSHOT_DEDUP_WINDOW_MS: Long = 15_000L

    /** How many recent auto-sent images to remember for dedupe. */
    private const val MAX_RECENT_ENTRIES = 8

    private val PNG_MAGIC = byteArrayOf(
        0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A,
    )

    enum class Source { CLIPBOARD, SCREENSHOT }

    enum class SkipReason {
        NO_TARGETS,
        SENSITIVE,
        OWN_CLIP,
        RECENT_ECHO,
        DUPLICATE,
        SCREENSHOT_ALREADY_SENT,
        UNREADABLE,
    }

    sealed interface Decision {
        data class Proceed(val targetIds: List<String>) : Decision
        data class Skip(val reason: SkipReason) : Decision
        data class NotifyTooLarge(val showNotice: Boolean) : Decision
    }

    /**
     * Sniffs whether [bytes] already holds a valid PNG or JPEG header, so it can
     * go straight onto the `clip.image` stream without decoding/re-encoding.
     * Returns `null` for other formats (WebP, HEIC, GIF, BMP, etc.).
     */
    fun detectWireMime(bytes: ByteArray): String? {
        if (bytes.size >= PNG_MAGIC.size) {
            var png = true
            for (i in PNG_MAGIC.indices) {
                if (bytes[i] != PNG_MAGIC[i]) {
                    png = false
                    break
                }
            }
            if (png) return "image/png"
        }
        if (bytes.size >= 3 &&
            bytes[0] == 0xFF.toByte() &&
            bytes[1] == 0xD8.toByte() &&
            bytes[2] == 0xFF.toByte()
        ) {
            return "image/jpeg"
        }
        return null
    }

    /** Stable SHA-256 hex digest of [bytes] so raw image data is never kept or logged. */
    fun imageHash(bytes: ByteArray): String =
        MessageDigest.getInstance("SHA-256")
            .digest(bytes)
            .joinToString("") { "%02x".format(it) }

    /**
     * Tracks recently auto-sent images across both Elevated clipboard sync and
     * screenshot sync to suppress duplicate callbacks and cross-source double-sends
     * per target device.
     */
    class Tracker(
        private val maxBytes: Long = MAX_BYTES,
        private val autoDedupWindowMs: Long = AUTO_DEDUP_WINDOW_MS,
        private val screenshotDedupWindowMs: Long = SCREENSHOT_DEDUP_WINDOW_MS,
    ) {
        private data class SentEntry(
            val uri: String?,
            val contentHash: String,
            val targetIds: Set<String>,
            val source: Source,
            val timestampMs: Long,
            val sentAtElapsedMs: Long,
        )

        private val recent = ArrayDeque<SentEntry>()
        private var lastTooLargeKey: String? = null
        private var lastTooLargeAtElapsedMs: Long = 0L

        /**
         * Cheap pre-read decision (before fetching bytes from the shell helper or
         * opening a MediaStore descriptor).
         */
        @Synchronized
        fun preflight(
            source: Source,
            uri: String?,
            targetIds: List<String>,
            sizeBytes: Long?,
            timestampMs: Long,
            sensitive: Boolean,
            own: Boolean,
            recentUriEcho: Boolean,
            nowElapsedMs: Long,
        ): Decision {
            prune(nowElapsedMs)
            if (targetIds.isEmpty()) return Decision.Skip(SkipReason.NO_TARGETS)
            if (sensitive) return Decision.Skip(SkipReason.SENSITIVE)
            if (own) return Decision.Skip(SkipReason.OWN_CLIP)
            if (recentUriEcho) return Decision.Skip(SkipReason.RECENT_ECHO)
            if (sizeBytes != null && sizeBytes > maxBytes) {
                return Decision.NotifyTooLarge(showNotice = shouldNotifyTooLarge(uri, timestampMs, nowElapsedMs))
            }
            if (uri.isNullOrBlank()) return Decision.Proceed(targetIds)

            val (remaining, skippedByScreenshot) = filterTargets(
                targetIds = targetIds,
                source = source,
                nowElapsedMs = nowElapsedMs,
                matches = { entry ->
                    entry.uri == uri && isWithinWindow(entry, source, timestampMs, nowElapsedMs, matchByContent = false)
                },
            )
            if (remaining.isEmpty()) {
                return Decision.Skip(if (skippedByScreenshot) SkipReason.SCREENSHOT_ALREADY_SENT else SkipReason.DUPLICATE)
            }
            return Decision.Proceed(remaining)
        }

        /**
         * Post-read decision once the prepared image bytes (PNG or JPEG) and their
         * SHA-256 [contentHash] are known.
         */
        @Synchronized
        fun decideAfterRead(
            source: Source,
            uri: String?,
            contentHash: String,
            sizeBytes: Long,
            targetIds: List<String>,
            timestampMs: Long,
            recentImageHashEcho: Boolean,
            nowElapsedMs: Long,
            maxBytes: Long = this.maxBytes,
        ): Decision {
            prune(nowElapsedMs)
            if (targetIds.isEmpty()) return Decision.Skip(SkipReason.NO_TARGETS)
            if (sizeBytes <= 0L) return Decision.Skip(SkipReason.UNREADABLE)
            if (sizeBytes > maxBytes) {
                return Decision.NotifyTooLarge(showNotice = shouldNotifyTooLarge(uri, timestampMs, nowElapsedMs))
            }
            if (recentImageHashEcho) return Decision.Skip(SkipReason.RECENT_ECHO)

            val (remaining, skippedByScreenshot) = filterTargets(
                targetIds = targetIds,
                source = source,
                nowElapsedMs = nowElapsedMs,
                matches = { entry ->
                    entry.contentHash == contentHash &&
                        isWithinWindow(entry, source, timestampMs, nowElapsedMs, matchByContent = true)
                },
            )
            if (remaining.isEmpty()) {
                return Decision.Skip(if (skippedByScreenshot) SkipReason.SCREENSHOT_ALREADY_SENT else SkipReason.DUPLICATE)
            }
            return Decision.Proceed(remaining)
        }

        /** Records that an image was sent to [targetIds] from [source]. */
        @Synchronized
        fun recordSent(
            uri: String?,
            contentHash: String,
            targetIds: Set<String>,
            source: Source,
            timestampMs: Long,
            nowElapsedMs: Long,
        ) {
            if (targetIds.isEmpty()) return
            prune(nowElapsedMs)
            recent.addLast(
                SentEntry(
                    uri = uri?.takeIf(String::isNotBlank),
                    contentHash = contentHash,
                    targetIds = targetIds.toSet(),
                    source = source,
                    timestampMs = timestampMs.coerceAtLeast(0L),
                    sentAtElapsedMs = nowElapsedMs,
                ),
            )
            while (recent.size > MAX_RECENT_ENTRIES) {
                recent.removeFirst()
            }
        }

        /** Records that a "too large" notice was shown so duplicate callbacks don't repeat it. */
        @Synchronized
        fun recordTooLargeNotice(uri: String?, timestampMs: Long, nowElapsedMs: Long) {
            lastTooLargeKey = tooLargeKey(uri, timestampMs)
            lastTooLargeAtElapsedMs = nowElapsedMs
        }

        private fun shouldNotifyTooLarge(uri: String?, timestampMs: Long, nowElapsedMs: Long): Boolean {
            val key = tooLargeKey(uri, timestampMs)
            if (key == lastTooLargeKey && (nowElapsedMs - lastTooLargeAtElapsedMs) in 0..autoDedupWindowMs) {
                return false
            }
            return true
        }

        private fun tooLargeKey(uri: String?, timestampMs: Long): String =
            "${uri.orEmpty()}\u0000${timestampMs.coerceAtLeast(0L)}"

        private fun isWithinWindow(
            entry: SentEntry,
            source: Source,
            timestampMs: Long,
            nowElapsedMs: Long,
            matchByContent: Boolean,
        ): Boolean {
            val age = nowElapsedMs - entry.sentAtElapsedMs
            if (age < 0L) return false
            // Cross-source (clipboard <-> screenshot): suppress double-send for the full screenshot window.
            if (entry.source != source) {
                return age <= screenshotDedupWindowMs
            }
            // Same source: suppress rapid duplicate callbacks within the burst window, or an
            // identical positive clipboard timestamp (same copy event re-delivered).
            if (age <= autoDedupWindowMs) return true
            if (!matchByContent && timestampMs > 0L && entry.timestampMs == timestampMs) return true
            return false
        }

        private fun filterTargets(
            targetIds: List<String>,
            source: Source,
            nowElapsedMs: Long,
            matches: (SentEntry) -> Boolean,
        ): Pair<List<String>, Boolean> {
            val alreadySent = HashSet<String>()
            var crossSource = false
            for (entry in recent) {
                if (!matches(entry)) continue
                alreadySent.addAll(entry.targetIds)
                if (entry.source != source) crossSource = true
            }
            val remaining = targetIds.filter { it !in alreadySent }
            return remaining to crossSource
        }

        private fun prune(nowElapsedMs: Long) {
            val retention = maxOf(autoDedupWindowMs, screenshotDedupWindowMs)
            while (recent.isNotEmpty()) {
                val age = nowElapsedMs - recent.first().sentAtElapsedMs
                if (age < 0L || age > retention) {
                    recent.removeFirst()
                } else {
                    break
                }
            }
        }
    }
}
