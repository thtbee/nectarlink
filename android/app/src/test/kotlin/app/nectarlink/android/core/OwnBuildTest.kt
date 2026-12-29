// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class OwnBuildTest {
    @Test
    fun `PCs hear of published versions only, on their own channel`() {
        assertEquals("stable", OwnBuild.channel("0.1.8"))
        assertEquals("nightly", OwnBuild.channel("0.1.8-nightly.11"))
        for (other in listOf("0.1.8-nightly.11+canary.abc1234", "0.1.8+test", "0.1.8-beta.1", "0.1", "")) {
            assertNull(other, OwnBuild.channel(other))
        }
    }
}
