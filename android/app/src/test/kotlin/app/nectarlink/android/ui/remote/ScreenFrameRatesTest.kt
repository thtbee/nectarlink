// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import app.nectarlink.android.ui.ScreenFrameRates
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ScreenFrameRatesTest {
    @Test
    fun standardOrUnknownDisplaysKeepTheOriginalChoices() {
        for (modes in listOf(emptyList(), listOf(60f), listOf(60f, 72f, 82.5f), listOf(Float.NaN, Float.POSITIVE_INFINITY))) {
            val rates = ScreenFrameRates(modes)
            assertNull(rates.highRefreshRate)
            assertEquals(listOf(15, 30, 60), rates.choices)
            assertEquals(60, rates.effective(90))
            for (fps in rates.choices) assertEquals(fps, rates.effective(fps))
        }
    }

    @Test
    fun highRefreshUsesTheLowestCompatibleMode() {
        for (hz in listOf(89.91f, 90f, 120f, 144f)) {
            val rates = ScreenFrameRates(listOf(165f, 60f, hz))
            assertEquals(hz, rates.highRefreshRate)
            assertEquals(listOf(15, 30, 60, 90), rates.choices)
            assertEquals(90, rates.effective(90))
            assertEquals(30, rates.effective(120))
            assertEquals(30, rates.effective(-1))
        }
    }
}
