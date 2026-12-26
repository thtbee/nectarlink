// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.clipboard

import app.nectarlink.android.clipboard.AutoClipboardImage.Decision
import app.nectarlink.android.clipboard.AutoClipboardImage.SkipReason
import app.nectarlink.android.clipboard.AutoClipboardImage.Source
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Test

class AutoClipboardImageTest {

    @Test
    fun detectWireMimeIdentifiesPngAndJpegHeadersOnly() {
        val png = byteArrayOf(0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00)
        val jpeg = byteArrayOf(0xFF.toByte(), 0xD8.toByte(), 0xFF.toByte(), 0xE0.toByte())
        val webp = "RIFF\u0000\u0000\u0000\u0000WEBP".toByteArray()

        assertEquals("image/png", AutoClipboardImage.detectWireMime(png))
        assertEquals("image/jpeg", AutoClipboardImage.detectWireMime(jpeg))
        assertNull(AutoClipboardImage.detectWireMime(webp))
        assertNull(AutoClipboardImage.detectWireMime(byteArrayOf()))
        assertNull(AutoClipboardImage.detectWireMime(byteArrayOf(0xFF.toByte(), 0xD8.toByte())))
    }

    @Test
    fun imageHashIsStableAndDistinct() {
        val a = AutoClipboardImage.imageHash(byteArrayOf(1, 2, 3, 4))
        val a2 = AutoClipboardImage.imageHash(byteArrayOf(1, 2, 3, 4))
        val b = AutoClipboardImage.imageHash(byteArrayOf(1, 2, 3, 5))
        assertEquals(64, a.length)
        assertEquals(a, a2)
        assertNotEquals(a, b)
    }

    @Test
    fun preflightRespectsPermissionsTargetsSensitiveOwnAndEcho() {
        val tracker = AutoClipboardImage.Tracker()

        assertEquals(
            Decision.Skip(SkipReason.NO_TARGETS),
            tracker.preflight(
                source = Source.CLIPBOARD,
                uri = "content://media/external/images/media/1",
                targetIds = emptyList(),
                sizeBytes = 1024L,
                timestampMs = 1_000L,
                sensitive = false,
                own = false,
                recentUriEcho = false,
                nowElapsedMs = 10_000L,
            ),
        )
        assertEquals(
            Decision.Skip(SkipReason.SENSITIVE),
            tracker.preflight(
                source = Source.CLIPBOARD,
                uri = "content://media/external/images/media/1",
                targetIds = listOf("pc-1"),
                sizeBytes = 1024L,
                timestampMs = 1_000L,
                sensitive = true,
                own = false,
                recentUriEcho = false,
                nowElapsedMs = 10_000L,
            ),
        )
        assertEquals(
            Decision.Skip(SkipReason.OWN_CLIP),
            tracker.preflight(
                source = Source.CLIPBOARD,
                uri = "content://media/external/images/media/1",
                targetIds = listOf("pc-1"),
                sizeBytes = 1024L,
                timestampMs = 1_000L,
                sensitive = false,
                own = true,
                recentUriEcho = false,
                nowElapsedMs = 10_000L,
            ),
        )
        assertEquals(
            Decision.Skip(SkipReason.RECENT_ECHO),
            tracker.preflight(
                source = Source.CLIPBOARD,
                uri = "content://app.nectarlink.files/clipboard/Image.png",
                targetIds = listOf("pc-1"),
                sizeBytes = 1024L,
                timestampMs = 1_000L,
                sensitive = false,
                own = false,
                recentUriEcho = true,
                nowElapsedMs = 10_000L,
            ),
        )
        assertEquals(
            Decision.Proceed(listOf("pc-1", "pc-2")),
            tracker.preflight(
                source = Source.CLIPBOARD,
                uri = "content://com.android.chrome.FileProvider/images/1.png",
                targetIds = listOf("pc-1", "pc-2"),
                sizeBytes = AutoClipboardImage.MAX_BYTES,
                timestampMs = 1_000L,
                sensitive = false,
                own = false,
                recentUriEcho = false,
                nowElapsedMs = 10_000L,
            ),
        )
    }

    @Test
    fun sizeCapSkipsImagesOver20MiBWithDeduplicatedNotice() {
        val tracker = AutoClipboardImage.Tracker()
        val uri = "content://com.example.photos/big.png"

        assertEquals(
            Decision.NotifyTooLarge(showNotice = true),
            tracker.preflight(
                source = Source.CLIPBOARD,
                uri = uri,
                targetIds = listOf("pc-1"),
                sizeBytes = AutoClipboardImage.MAX_BYTES + 1L,
                timestampMs = 5_000L,
                sensitive = false,
                own = false,
                recentUriEcho = false,
                nowElapsedMs = 10_000L,
            ),
        )
        tracker.recordTooLargeNotice(uri, timestampMs = 5_000L, nowElapsedMs = 10_000L)

        // Rapid duplicate callback for the same oversized copy does not re-notify.
        assertEquals(
            Decision.NotifyTooLarge(showNotice = false),
            tracker.preflight(
                source = Source.CLIPBOARD,
                uri = uri,
                targetIds = listOf("pc-1"),
                sizeBytes = AutoClipboardImage.MAX_BYTES + 1L,
                timestampMs = 5_000L,
                sensitive = false,
                own = false,
                recentUriEcho = false,
                nowElapsedMs = 11_000L,
            ),
        )

        // Copying it again later shows the notice once more.
        assertEquals(
            Decision.NotifyTooLarge(showNotice = true),
            tracker.preflight(
                source = Source.CLIPBOARD,
                uri = uri,
                targetIds = listOf("pc-1"),
                sizeBytes = AutoClipboardImage.MAX_BYTES + 1L,
                timestampMs = 9_000L,
                sensitive = false,
                own = false,
                recentUriEcho = false,
                nowElapsedMs = 20_000L,
            ),
        )

        // Post-conversion expansion past 20 MiB is also caught in decideAfterRead.
        assertEquals(
            Decision.NotifyTooLarge(showNotice = true),
            tracker.decideAfterRead(
                source = Source.CLIPBOARD,
                uri = "content://com.example.photos/webp.webp",
                contentHash = "hash-big",
                sizeBytes = AutoClipboardImage.MAX_BYTES + 100L,
                targetIds = listOf("pc-1"),
                timestampMs = 12_000L,
                recentImageHashEcho = false,
                nowElapsedMs = 25_000L,
            ),
        )
    }

    @Test
    fun decideAfterReadBlocksPcEchoByContentHashAndEmptyPayloads() {
        val tracker = AutoClipboardImage.Tracker()

        assertEquals(
            Decision.Skip(SkipReason.UNREADABLE),
            tracker.decideAfterRead(
                source = Source.CLIPBOARD,
                uri = "content://provider/empty",
                contentHash = "e3b0c442",
                sizeBytes = 0L,
                targetIds = listOf("pc-1"),
                timestampMs = 1_000L,
                recentImageHashEcho = false,
                nowElapsedMs = 10_000L,
            ),
        )
        assertEquals(
            Decision.Skip(SkipReason.RECENT_ECHO),
            tracker.decideAfterRead(
                source = Source.CLIPBOARD,
                uri = "content://other/rewritten-uri",
                contentHash = "hash-from-pc",
                sizeBytes = 4_096L,
                targetIds = listOf("pc-1"),
                timestampMs = 1_000L,
                recentImageHashEcho = true,
                nowElapsedMs = 10_000L,
            ),
        )
    }

    @Test
    fun duplicateClipboardCallbacksAreSuppressedWithinBurstWindowButAllowedLater() {
        val tracker = AutoClipboardImage.Tracker()
        val uri = "content://com.example.gallery/photo/7"
        val hash = "abc123"

        tracker.recordSent(
            uri = uri,
            contentHash = hash,
            targetIds = setOf("pc-1"),
            source = Source.CLIPBOARD,
            timestampMs = 1_000L,
            nowElapsedMs = 10_000L,
        )

        // Duplicate OS callback 1 second later is skipped by URI and by content hash.
        assertEquals(
            Decision.Skip(SkipReason.DUPLICATE),
            tracker.preflight(
                source = Source.CLIPBOARD,
                uri = uri,
                targetIds = listOf("pc-1"),
                sizeBytes = 2048L,
                timestampMs = 1_000L,
                sensitive = false,
                own = false,
                recentUriEcho = false,
                nowElapsedMs = 11_000L,
            ),
        )
        assertEquals(
            Decision.Skip(SkipReason.DUPLICATE),
            tracker.decideAfterRead(
                source = Source.CLIPBOARD,
                uri = "content://com.example.gallery/photo/7-copy",
                contentHash = hash,
                sizeBytes = 2048L,
                targetIds = listOf("pc-1"),
                timestampMs = 1_000L,
                recentImageHashEcho = false,
                nowElapsedMs = 12_000L,
            ),
        )

        // After the 5 s burst window, copying the same image explicitly again with a new timestamp succeeds.
        assertEquals(
            Decision.Proceed(listOf("pc-1")),
            tracker.preflight(
                source = Source.CLIPBOARD,
                uri = uri,
                targetIds = listOf("pc-1"),
                sizeBytes = 2048L,
                timestampMs = 8_000L,
                sensitive = false,
                own = false,
                recentUriEcho = false,
                nowElapsedMs = 16_000L,
            ),
        )
        assertEquals(
            Decision.Proceed(listOf("pc-1")),
            tracker.decideAfterRead(
                source = Source.CLIPBOARD,
                uri = uri,
                contentHash = hash,
                sizeBytes = 2048L,
                targetIds = listOf("pc-1"),
                timestampMs = 8_000L,
                recentImageHashEcho = false,
                nowElapsedMs = 16_000L,
            ),
        )
    }

    @Test
    fun screenshotSyncAndClipboardSyncNeverDoubleSendInEitherOrder() {
        val tracker = AutoClipboardImage.Tracker()
        val mediaUri = "content://media/external/images/media/99"
        val systemUiUri = "content://com.android.systemui.fileprovider/screenshots/Screenshot_1.png"
        val screenshotHash = "deadbeef"

        // Order 1: Screenshot sync sends to pc-1 first; clipboard auto-copy fires 2 s later.
        tracker.recordSent(
            uri = mediaUri,
            contentHash = screenshotHash,
            targetIds = setOf("pc-1"),
            source = Source.SCREENSHOT,
            timestampMs = 50_000L,
            nowElapsedMs = 50_000L,
        )

        // Same URI -> skipped in preflight.
        assertEquals(
            Decision.Skip(SkipReason.SCREENSHOT_ALREADY_SENT),
            tracker.preflight(
                source = Source.CLIPBOARD,
                uri = mediaUri,
                targetIds = listOf("pc-1"),
                sizeBytes = 40_000L,
                timestampMs = 52_000L,
                sensitive = false,
                own = false,
                recentUriEcho = false,
                nowElapsedMs = 52_000L,
            ),
        )

        // Different URI (SystemUI FileProvider), identical bytes -> skipped for pc-1, still sent to tablet-1.
        assertEquals(
            Decision.Proceed(listOf("tablet-1")),
            tracker.decideAfterRead(
                source = Source.CLIPBOARD,
                uri = systemUiUri,
                contentHash = screenshotHash,
                sizeBytes = 40_000L,
                targetIds = listOf("pc-1", "tablet-1"),
                timestampMs = 52_000L,
                recentImageHashEcho = false,
                nowElapsedMs = 52_000L,
            ),
        )

        // Order 2: Clipboard sends a new screenshot first (t = 100 s); MediaStore observer fires 1.5 s later.
        val mediaUri2 = "content://media/external/images/media/100"
        val hash2 = "cafebabe"
        tracker.recordSent(
            uri = "content://com.android.systemui.fileprovider/screenshots/Screenshot_2.png",
            contentHash = hash2,
            targetIds = setOf("pc-1", "tablet-1"),
            source = Source.CLIPBOARD,
            timestampMs = 100_000L,
            nowElapsedMs = 100_000L,
        )
        assertEquals(
            Decision.Skip(SkipReason.SCREENSHOT_ALREADY_SENT),
            tracker.decideAfterRead(
                source = Source.SCREENSHOT,
                uri = mediaUri2,
                contentHash = hash2,
                sizeBytes = 55_000L,
                targetIds = listOf("pc-1"),
                timestampMs = 100_100L,
                recentImageHashEcho = false,
                nowElapsedMs = 101_500L,
                maxBytes = Long.MAX_VALUE,
            ),
        )

        // After the 15 s screenshot dedupe window expires, copying the screenshot later sends normally.
        assertEquals(
            Decision.Proceed(listOf("pc-1")),
            tracker.decideAfterRead(
                source = Source.CLIPBOARD,
                uri = mediaUri,
                contentHash = screenshotHash,
                sizeBytes = 40_000L,
                targetIds = listOf("pc-1"),
                timestampMs = 70_000L,
                recentImageHashEcho = false,
                nowElapsedMs = 70_000L,
            ),
        )
    }
}
