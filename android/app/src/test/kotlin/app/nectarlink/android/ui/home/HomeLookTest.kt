// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import androidx.compose.material3.lightColorScheme
import app.nectarlink.android.ui.theme.withCardsOnPage
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test

class HomeLookTest {
    @Test
    fun homesPageAndCardsHaveThePalettesOwnTones() {
        val palette = lightColorScheme()
        val shared = palette.withCardsOnPage()
        assertNotEquals(palette.background, shared.background)
        val home = shared.withPageLighterThanCards()
        assertEquals(palette.background, home.background)
        assertEquals(palette.surfaceContainer, home.surfaceContainer)
        assertEquals(palette.surfaceContainerHigh, home.surfaceContainerHigh)
    }
}
