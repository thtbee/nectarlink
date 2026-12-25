// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import kotlinx.coroutines.awaitCancellation
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** A closing app window tells the PC why without waiting long on a stalled link. */
class AppWindowEndTest {
    @Test
    fun aStalledLinkDoesntHoldTheWindowOpen() {
        val started = System.nanoTime()
        sayBriefly(timeoutMs = 100) { awaitCancellation() }
        val tookMs = (System.nanoTime() - started) / 1_000_000
        assertTrue("took $tookMs ms", tookMs < 2_000)
    }

    @Test
    fun aHealthyLinkHearsWhy() {
        var said = 0
        sayBriefly { said++ }
        assertEquals(1, said)
    }

    @Test
    fun aFailedRequestDoesntStopTheCleanup() {
        sayBriefly { error("link closed") }
    }
}
