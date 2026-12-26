// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.files

import app.nectarlink.core.QueueFullKind
import org.junit.Assert.assertEquals
import org.junit.Test

class QueueFullMessagesTest {
    private val templates = QueueFullMessages.Templates(
        bytesOnly = { req, lim -> "PICKED=$req LIMIT=$lim" },
        bytesWithUsed = { req, lim, used -> "PICKED=$req LIMIT=$lim USED=$used" },
        tooManyItems = { used, lim -> "ITEMS=$used/$lim" },
        clipboardImageTooLarge = { req, lim -> "CLIP=$req/$lim" },
    )

    private fun fmtBytes(bytes: Long): String = "${bytes / (1024L * 1024L * 1024L)}GB"

    @Test
    fun `formats BytesLimit without existing queued bytes`() {
        val gb = 1024UL * 1024UL * 1024UL
        val msg = QueueFullMessages.format(
            kind = QueueFullKind.BYTES_LIMIT,
            requested = 32UL * gb,
            used = 0UL,
            limit = 10UL * gb,
            formatBytes = ::fmtBytes,
            templates = templates,
        )
        assertEquals("PICKED=32GB LIMIT=10GB", msg)
    }

    @Test
    fun `formats BytesLimit including already waiting bytes`() {
        val gb = 1024UL * 1024UL * 1024UL
        val msg = QueueFullMessages.format(
            kind = QueueFullKind.BYTES_LIMIT,
            requested = 7UL * gb,
            used = 4UL * gb,
            limit = 10UL * gb,
            formatBytes = ::fmtBytes,
            templates = templates,
        )
        assertEquals("PICKED=7GB LIMIT=10GB USED=4GB", msg)
    }

    @Test
    fun `formats TooManyItems and ClipboardImageTooLarge`() {
        assertEquals(
            "ITEMS=200/200",
            QueueFullMessages.format(
                kind = QueueFullKind.TOO_MANY_ITEMS,
                requested = 1UL,
                used = 200UL,
                limit = 200UL,
                formatBytes = ::fmtBytes,
                templates = templates,
            ),
        )
        val mb = 1024UL * 1024UL
        assertEquals(
            "CLIP=60MB/50MB",
            QueueFullMessages.format(
                kind = QueueFullKind.CLIPBOARD_IMAGE_TOO_LARGE,
                requested = 60UL * mb,
                used = 0UL,
                limit = 50UL * mb,
                formatBytes = { "${it / (1024L * 1024L)}MB" },
                templates = templates,
            ),
        )
    }
}
