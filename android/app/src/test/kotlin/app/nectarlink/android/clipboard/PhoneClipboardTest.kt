// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.clipboard

import app.nectarlink.android.clipboard.PhoneClipboard.ClipCandidate
import app.nectarlink.android.clipboard.PhoneClipboard.ItemChoice
import app.nectarlink.android.files.OutgoingFiles
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PhoneClipboardTest {

    @Test
    fun `selectClipItem prefers item text over URI even when clip description advertises an image`() {
        val choice = PhoneClipboard.selectClipItem(
            items = listOf(
                ClipCandidate(
                    text = "Caption text",
                    uri = "content://media/external/images/1",
                    uriMime = { "image/jpeg" },
                ),
            ),
            descHasImage = true,
        )
        assertEquals(ItemChoice.Text(index = 0, text = "Caption text", coerced = false), choice)
    }

    @Test
    fun `selectClipItem returns Image when item has an image URI and no direct text`() {
        val byResolverMime = PhoneClipboard.selectClipItem(
            items = listOf(
                ClipCandidate(
                    text = null,
                    uri = "content://media/external/images/2",
                    uriMime = { "image/png" },
                ),
            ),
            descHasImage = false,
        )
        assertEquals(ItemChoice.Image("content://media/external/images/2"), byResolverMime)

        val byClipDescription = PhoneClipboard.selectClipItem(
            items = listOf(
                ClipCandidate(
                    text = null,
                    uri = "content://provider/untyped-image",
                    uriMime = { null },
                ),
            ),
            descHasImage = true,
        )
        assertEquals(ItemChoice.Image("content://provider/untyped-image"), byClipDescription)
    }

    @Test
    fun `selectClipItem never coerces a non-image URI item to text`() {
        var coerceCalled = false
        val choice = PhoneClipboard.selectClipItem(
            items = listOf(
                ClipCandidate(
                    text = null,
                    uri = "content://downloads/document.pdf",
                    uriMime = { "application/pdf" },
                    coercedText = {
                        coerceCalled = true
                        "content://downloads/document.pdf"
                    },
                ),
            ),
            descHasImage = false,
        )
        assertEquals(ItemChoice.Empty, choice)
        assertFalse("coerceToText must not be called for URI-backed items", coerceCalled)

        val withImageDesc = PhoneClipboard.selectClipItem(
            items = listOf(
                ClipCandidate(
                    text = null,
                    uri = "content://downloads/document.pdf",
                    uriMime = { "application/pdf" },
                ),
            ),
            descHasImage = true,
        )
        assertEquals(ItemChoice.Empty, withImageDesc)
    }

    @Test
    fun `selectClipItem falls back to coercedText only for items without a URI`() {
        val choice = PhoneClipboard.selectClipItem(
            items = listOf(
                ClipCandidate<String>(
                    text = null,
                    uri = null,
                    coercedText = { "coerced intent text" },
                ),
            ),
            descHasImage = false,
        )
        assertEquals(ItemChoice.Text(index = 0, text = "coerced intent text", coerced = true), choice)

        val echoed = PhoneClipboard.selectClipItem(
            items = listOf(
                ClipCandidate<String>(
                    text = null,
                    uri = null,
                    coercedText = { "coerced intent text" },
                ),
            ),
            descHasImage = false,
            isTextEcho = { it == "coerced intent text" },
        )
        assertEquals(ItemChoice.Empty, echoed)
    }

    @Test
    fun `SendActivity and OutgoingFiles reject file URIs, blocked authorities, and ungranted streams`() {
        assertFalse(OutgoingFiles.isAllowedShareUri("file", "", "app.nectarlink"))
        assertFalse(OutgoingFiles.isAllowedShareUri("content", "sms", "app.nectarlink"))
        assertFalse(OutgoingFiles.isAllowedShareUri("content", "0@sms", "app.nectarlink"))
        assertFalse(OutgoingFiles.isAllowedShareUri("content", "0@mms", "app.nectarlink"))
        assertFalse(OutgoingFiles.isAllowedShareUri("content", "call_log", "app.nectarlink"))
        assertFalse(OutgoingFiles.isAllowedShareUri("content", "0@call_log", "app.nectarlink"))
        assertFalse(OutgoingFiles.isAllowedShareUri("content", "com.android.contacts", "app.nectarlink"))
        assertFalse(OutgoingFiles.isAllowedShareUri("content", "0@com.android.contacts", "app.nectarlink"))
        assertFalse(OutgoingFiles.isAllowedShareUri("content", "app.nectarlink.shizuku", "app.nectarlink"))
        assertFalse(OutgoingFiles.isAllowedShareUri("content", "0@app.nectarlink.shizuku", "app.nectarlink"))
        assertFalse(OutgoingFiles.isAllowedShareUri("content", "0@1@sms", "app.nectarlink"))
        assertFalse(OutgoingFiles.isAllowedShareUri("content", "sms@", "app.nectarlink"))
        assertTrue(OutgoingFiles.isAllowedShareUri("content", "media", "app.nectarlink"))

        data class FakeUri(val raw: String, val scheme: String?, val auth: String?)
        val good = FakeUri("content://media/external/images/1", "content", "media")
        val ungranted = FakeUri("content://media/external/images/2", "content", "media")
        val sms = FakeUri("content://sms/inbox", "content", "sms")
        val fileUri = FakeUri("file:///data/data/app.nectarlink/no_backup/adb/adb.key", "file", null)

        assertTrue(
            SendActivity.filterGrantedStreamUris(
                hasReadGrantFlag = false,
                streams = listOf(good),
                clipUris = setOf(good),
                schemeOf = { it.scheme },
                authorityOf = { it.auth },
                appPackage = "app.nectarlink",
            ).isEmpty(),
        )

        val filtered = SendActivity.filterGrantedStreamUris(
            hasReadGrantFlag = true,
            streams = listOf(good, ungranted, sms, fileUri),
            clipUris = setOf(good, sms, fileUri),
            schemeOf = { it.scheme },
            authorityOf = { it.auth },
            appPackage = "app.nectarlink",
        )
        assertEquals(listOf(good), filtered)

        assertTrue(SendActivity.isValidInternalToken("a1b2c3", "a1b2c3"))
        assertFalse(SendActivity.isValidInternalToken("a1b2c3", "a1b2c4"))
        assertFalse(SendActivity.isValidInternalToken("a1b2c3", null))
        assertFalse(SendActivity.isValidInternalToken("", ""))
    }

    @Test
    fun `the confirmation shows the shared text, cut short when long`() {
        assertEquals("https://example.com/a", SendActivity.sharePreview("  https://example.com/a \n"))
        assertEquals("a".repeat(1000), SendActivity.sharePreview("a".repeat(1000)))
        val most = SendActivity.PREVIEW_CHARS
        val shown = SendActivity.sharePreview("a".repeat(most + 1))
        assertEquals(most + 1, shown.length)
        assertTrue(shown.endsWith("…"))
        // A character outside the basic plane is never split in two.
        val cut = SendActivity.sharePreview("a".repeat(most - 1) + "😀" + "b".repeat(10))
        assertEquals("a".repeat(most - 1) + "…", cut)
    }

    @Test
    fun `isAppPrivatePath blocks app-private directories while allowing clipboard cache`() {
        val priv = listOf(File("/data/user/0/app.nectarlink"))
        val clipCache = listOf(File("/data/user/0/app.nectarlink/cache/clipboard"))

        assertTrue(OutgoingFiles.isAppPrivatePath("/data/user/0/app.nectarlink/no_backup/adb/adb.key", priv))
        assertTrue(OutgoingFiles.isAppPrivatePath("/data/user/0/app.nectarlink/cache/other.png", priv, clipCache))
        assertFalse(OutgoingFiles.isAppPrivatePath("/data/user/0/app.nectarlink/cache/clipboard/Image 1.png", priv, clipCache))
        assertFalse(OutgoingFiles.isAppPrivatePath("/storage/emulated/0/Download/report.pdf", priv, clipCache))
    }

    @Test
    fun `bitmapSampleSize keeps huge images within the decoded pixel budget`() {
        val max = 8L * 1024 * 1024
        assertEquals(1, PhoneClipboard.bitmapSampleSize(1024, 1024, max))
        assertEquals(4, PhoneClipboard.bitmapSampleSize(10000, 10000, max))
        val sample = PhoneClipboard.bitmapSampleSize(40000, 30000, max)
        assertTrue(sample and (sample - 1) == 0)
        assertTrue((40000L / sample) * (30000L / sample) <= max)
    }

    @Test
    fun `selectClipItem never invokes coercedText for items with a blocked URI`() {
        var coercedCalled = false
        val choice = PhoneClipboard.selectClipItem(
            items = listOf(
                ClipCandidate<String>(
                    text = null,
                    uri = null,
                    hasUri = true,
                    coercedText = {
                        coercedCalled = true
                        "leaked provider text"
                    },
                ),
            ),
            descHasImage = false,
        )
        assertEquals(ItemChoice.Empty, choice)
        assertFalse(coercedCalled)
    }

    @Test
    fun `internal SendActivity launch flags exclude the trampoline task from Recents`() {
        val flags = SendActivity.INTERNAL_LAUNCH_FLAGS
        assertTrue((flags and android.content.Intent.FLAG_ACTIVITY_NEW_TASK) != 0)
        assertTrue((flags and android.content.Intent.FLAG_ACTIVITY_NO_ANIMATION) != 0)
        assertTrue((flags and android.content.Intent.FLAG_ACTIVITY_EXCLUDE_FROM_RECENTS) != 0)
    }

    @Test
    fun `fromElevatedRead maps helper clips and respects syncPasswords`() {
        assertEquals(
            PhoneClipboard.Read.Text("hello", "<b>hello</b>"),
            PhoneClipboard.fromElevatedRead(
                app.nectarlink.android.elevated.Elevated.ClipboardRead.Clip(
                    text = "hello",
                    html = "<b>hello</b>",
                    sensitive = false,
                    own = false,
                    timestampMs = 1_000L,
                ),
                syncPasswords = false,
            ),
        )
        assertEquals(
            PhoneClipboard.Read.Text("plain", null),
            PhoneClipboard.fromElevatedRead(
                app.nectarlink.android.elevated.Elevated.ClipboardRead.Clip(
                    text = "plain",
                    html = "   ",
                    sensitive = false,
                    own = false,
                    timestampMs = 1_000L,
                ),
                syncPasswords = false,
            ),
        )
        assertEquals(
            "half an emoji",
            PhoneClipboard.Read.Text("cut \uFFFD", "<b>cut \uFFFD</b>"),
            PhoneClipboard.fromElevatedRead(
                app.nectarlink.android.elevated.Elevated.ClipboardRead.Clip(
                    text = "cut \uD83D",
                    html = "<b>cut \uD83D</b>",
                    sensitive = false,
                    own = false,
                    timestampMs = 1_000L,
                ),
                syncPasswords = false,
            ),
        )
        val secret = app.nectarlink.android.elevated.Elevated.ClipboardRead.Clip(
            text = "p@ss",
            html = null,
            sensitive = true,
            own = false,
            timestampMs = 1_000L,
        )
        assertEquals(PhoneClipboard.Read.Private, PhoneClipboard.fromElevatedRead(secret, syncPasswords = false))
        assertEquals(PhoneClipboard.Read.Sensitive("p@ss"), PhoneClipboard.fromElevatedRead(secret, syncPasswords = true))
        assertEquals(
            PhoneClipboard.Read.Empty,
            PhoneClipboard.fromElevatedRead(
                app.nectarlink.android.elevated.Elevated.ClipboardRead.Empty,
                syncPasswords = false,
            ),
        )
        assertEquals(
            PhoneClipboard.Read.Empty,
            PhoneClipboard.fromElevatedRead(
                app.nectarlink.android.elevated.Elevated.ClipboardRead.Unavailable,
                syncPasswords = false,
            ),
        )
    }

}
