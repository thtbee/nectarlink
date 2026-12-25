// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.service

import org.junit.Assert.assertEquals
import org.junit.Test

/** A failed foreground start is counted by why (#1184). */
class ForegroundFailureTest {
    @Test
    fun `android refusing it counts as denied`() {
        assertEquals("denied", foregroundFailureCode(SecurityException("no permission")))
    }

    @Test
    fun `anything else counts as other`() {
        assertEquals("other", foregroundFailureCode(IllegalStateException("bad notification")))
        assertEquals("other", foregroundFailureCode(RuntimeException()))
    }
}
