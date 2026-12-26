// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import org.junit.Assert.assertEquals
import org.junit.Test

class ClampToInsetTest {
    @Test
    fun keepsTheDotInsideTheInset() {
        assertEquals(24f, clampToInset(-50f, 24f, 300f), 0f)
        assertEquals(276f, clampToInset(900f, 24f, 300f), 0f)
        assertEquals(150f, clampToInset(150f, 24f, 300f), 0f)
    }

    @Test
    fun aPadTooNarrowForTheInsetCentresTheDotInsteadOfThrowing() {
        // #1244: coerceIn(24, 40 - 24) is an empty range and threw while drawing.
        assertEquals(20f, clampToInset(100f, 24f, 40f), 0f)
        assertEquals(0f, clampToInset(5f, 24f, 0f), 0f)
    }
}
