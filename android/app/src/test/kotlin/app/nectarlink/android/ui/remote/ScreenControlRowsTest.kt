// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import org.junit.Assert.assertEquals
import org.junit.Test

class ScreenControlRowsTest {
    @Test
    fun keepsOneRowUntilCapacityIsExceeded() {
        assertEquals(emptyList<Int>(), screenControlRowSizes(0, 5))
        assertEquals(listOf(4), screenControlRowSizes(4, 5))
        assertEquals(listOf(5), screenControlRowSizes(5, 5))
    }

    @Test
    fun balancesActionCountsAcrossTheFewestRows() {
        assertEquals(listOf(3, 3), screenControlRowSizes(6, 5))
        assertEquals(listOf(4, 3), screenControlRowSizes(7, 5))
        assertEquals(listOf(4, 4), screenControlRowSizes(8, 5))
        assertEquals(listOf(5, 4), screenControlRowSizes(9, 5))
        assertEquals(listOf(5, 5), screenControlRowSizes(10, 5))
        assertEquals(listOf(4, 4, 3), screenControlRowSizes(11, 5))
        assertEquals(listOf(1, 1, 1), screenControlRowSizes(3, 1))
    }
}
