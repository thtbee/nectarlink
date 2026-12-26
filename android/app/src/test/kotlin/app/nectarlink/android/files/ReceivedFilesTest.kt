// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.files

import org.junit.Assert.assertEquals
import org.junit.Test

class ReceivedFilesTest {
    @Test
    fun `extensionOf handles normal names, uppercase, dotfiles, and paths`() {
        assertEquals("mkv", ReceivedFiles.extensionOf("Movie (1).MKV"))
        assertEquals("webm", ReceivedFiles.extensionOf("clip.mkv.webm"))
        assertEquals("gz", ReceivedFiles.extensionOf("/tmp/archive.tar.gz"))
        assertEquals("", ReceivedFiles.extensionOf("Makefile"))
        assertEquals("", ReceivedFiles.extensionOf(".env"))
        assertEquals("", ReceivedFiles.extensionOf("trailing."))
    }

    @Test
    fun `mimeOf uses canonical Matroska and WebM types regardless of platform table`() {
        assertEquals("video/x-matroska", ReceivedFiles.mimeOf("Movie.mkv") { "video/webm" })
        assertEquals("video/x-matroska", ReceivedFiles.mimeOf("Movie (1).MKV") { null })
        assertEquals("audio/x-matroska", ReceivedFiles.mimeOf("Track.mka") { null })
        assertEquals("video/webm", ReceivedFiles.mimeOf("Clip.webm") { null })
        assertEquals("audio/opus", ReceivedFiles.mimeOf("Voice.opus") { null })
        assertEquals("application/pdf", ReceivedFiles.mimeOf("Doc.pdf") { "application/pdf" })
        assertEquals("application/octet-stream", ReceivedFiles.mimeOf("README") { "text/plain" })
    }
}
