// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import app.nectarlink.android.core.movedIds
import org.junit.Assert.assertEquals
import org.junit.Test

class MirrorAskTest {
    @Test
    fun aPcPairedAgainGoesOnAskingUnderItsNewId() {
        assertEquals(setOf("new", "other"), movedIds(setOf("old", "other"), mapOf("old" to "new")))
        // Paired again twice, with the app missing the first.
        assertEquals(setOf("c"), movedIds(setOf("a"), mapOf("a" to "b", "b" to "c")))
    }

    @Test
    fun aPcThatDidntAskStillDoesnt() {
        assertEquals(emptySet<String>(), movedIds(emptySet(), mapOf("old" to "new")))
        assertEquals(setOf("other"), movedIds(setOf("other"), mapOf("old" to "new")))
        assertEquals(setOf("other"), movedIds(setOf("other"), emptyMap()))
    }
}
