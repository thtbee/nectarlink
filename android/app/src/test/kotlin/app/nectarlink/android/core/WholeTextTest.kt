// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Test

/** Half an emoji never reaches the core, and whole text goes there as it is. */
class WholeTextTest {
    @Test
    fun wholeTextStaysAsItIs() {
        for (text in listOf("", "plain", "مرحبا 你好", "\uD83D\uDE00", "a\uD83D\uDC69\u200D\uD83D\uDCBBb", "\uFFFD")) {
            assertSame(text, text.whole())
        }
    }

    @Test
    fun eachKindOfHalfIsReplaced() {
        assertEquals("cut at the end", "a\uFFFD", "a\uD83D".whole())
        assertEquals("cut at the start", "\uFFFDa", "\uDE00a".whole())
        assertEquals("in the middle", "a\uFFFDb", "a\uD83Db".whole())
        assertEquals("the wrong way round", "\uFFFD\uFFFD", "\uDE00\uD83D".whole())
        assertEquals("before a whole one", "\uFFFD\uD83D\uDE00", "\uD83D\uD83D\uDE00".whole())
        assertEquals("after a whole one", "\uD83D\uDE00\uFFFD", "\uD83D\uDE00\uDE00".whole())
    }
}
