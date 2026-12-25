// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.calls

import app.nectarlink.android.elevated.ElevatedCallAudioStream
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.InputStream
import java.io.OutputStream
import org.junit.After
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class CallAudioServiceStartTest {
    private class FakeCallAudioStream : ElevatedCallAudioStream {
        var closed = false
        override val inputStream: InputStream = ByteArrayInputStream(ByteArray(0))
        override val outputStream: OutputStream = ByteArrayOutputStream()

        override fun close() {
            closed = true
        }
    }

    @After
    fun tearDown() {
        CallAudioService.stop("pc-1")
        CallAudioService.stop("pc-2")
    }

    @Test
    fun launchFailureClosesSocketAndClearsActiveState() {
        val stream = FakeCallAudioStream()
        val ok = CallAudioService.startWith(
            pcId = "pc-1",
            open = { stream },
            launch = { throw IllegalStateException("background start blocked") },
            onFailure = {},
        )

        assertFalse(ok)
        assertTrue("opened helper stream must be closed on FGS start failure", stream.closed)
        assertFalse("active state must be cleared on FGS start failure", CallAudioService.hasActive("pc-1"))
    }

    @Test
    fun launchSuccessKeepsSocketActiveUntilStopped() {
        val stream = FakeCallAudioStream()
        val ok = CallAudioService.startWith(
            pcId = "pc-1",
            open = { stream },
            launch = {},
            onFailure = {},
        )

        assertTrue(ok)
        assertFalse(stream.closed)
        assertTrue(CallAudioService.hasActive("pc-1"))

        CallAudioService.stop("pc-1")
        assertTrue(stream.closed)
        assertFalse(CallAudioService.hasActive("pc-1"))
    }
}
