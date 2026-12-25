// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class IconBudgetTest {
    private fun total(sizes: List<Int>, cap: Int) = sizes.sumOf { minOf(it, cap).toLong() }

    @Test
    fun iconsThatFitStayAsTheyAre() {
        assertEquals(IconBudget.ONE_BYTES, IconBudget.cap(List(80) { 4_000 }))
        assertEquals(IconBudget.ONE_BYTES, IconBudget.cap(emptyList()))
        assertEquals(IconBudget.ONE_BYTES, IconBudget.cap(listOf(0, 0, 8_192)))
    }

    @Test
    fun aPhoneWithHundredsOfAppsKeepsAnIconForEach() {
        // #1223: 281 apps of about 4 KB each went over the core's 768 KB, and
        // the apps at the end of the list got none.
        val sizes = List(281) { 4_000 }
        val cap = IconBudget.cap(sizes)
        assertEquals(IconBudget.ALL_BYTES / 281, cap)
        assertTrue(total(sizes, cap) <= IconBudget.ALL_BYTES)
        assertTrue("an icon this small can still be drawn at 24 pixels", cap > 2_000)
    }

    @Test
    fun onlyTheBiggestIconsAreDrawnSmaller() {
        val small = List(10) { 100 }
        val big = List(100) { 8_000 }
        val cap = IconBudget.cap(small + big, budget = 400_000)
        assertEquals((400_000 - 1_000) / 100, cap)
        assertTrue("the small ones keep their size", small.all { it <= cap })
        assertTrue(total(small + big, cap) <= 400_000)
    }

    @Test
    fun theIconsAlwaysFitTheBudget() {
        val random = java.util.Random(1223)
        repeat(200) {
            val sizes = List(random.nextInt(500) + 1) { if (random.nextInt(10) == 0) 0 else random.nextInt(8_192) + 1 }
            val budget = random.nextInt(700_000) + 50_000
            val cap = IconBudget.cap(sizes, budget)
            assertTrue("$budget: ${total(sizes, cap)}", total(sizes, cap) <= budget)
            assertTrue(cap in 0..IconBudget.ONE_BYTES)
        }
    }
}
