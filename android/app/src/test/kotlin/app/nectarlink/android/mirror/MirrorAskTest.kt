// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.mirror

import org.junit.Assert.assertEquals
import org.junit.Test

class MirrorAskTest {
    @Test
    fun aPcPairedAgainGoesOnAskingUnderItsNewId() {
        assertEquals(setOf("new", "other"), MirrorAsk.moved(setOf("old", "other"), mapOf("old" to "new")))
        // Paired again twice, with the app missing the first.
        assertEquals(setOf("c"), MirrorAsk.moved(setOf("a"), mapOf("a" to "b", "b" to "c")))
    }

    @Test
    fun aPcThatDidntAskStillDoesnt() {
        assertEquals(emptySet<String>(), MirrorAsk.moved(emptySet(), mapOf("old" to "new")))
        assertEquals(setOf("other"), MirrorAsk.moved(setOf("other"), mapOf("old" to "new")))
        assertEquals(setOf("other"), MirrorAsk.moved(setOf("other"), emptyMap()))
    }
}
