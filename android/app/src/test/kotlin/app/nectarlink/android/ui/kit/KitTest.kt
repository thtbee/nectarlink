// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.kit

import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import app.nectarlink.android.ui.theme.Tokens
import app.nectarlink.android.ui.theme.withCardsOnPage
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class KitTest {
    @Test
    fun capitalsAreForLabelsOfUpToThreeWords() {
        assertTrue(inCapitals("Sound"))
        assertTrue(inCapitals("  Clipboard  history "))
        assertFalse(inCapitals("Use this phone as"))
        assertTrue(inCapitals("Edit your Home"))
    }

    @Test
    fun bloomsCardsStandOutFromThePageInLight() {
        for ((name, seed) in Tokens.bloomSeeds) {
            val palette = seed.light
            val swapped = lightColorScheme(
                surface = palette.surface,
                surfaceContainer = palette.surfaceContainer,
            ).withCardsOnPage()
            assertEquals(name, palette.surfaceContainer, swapped.background)
            assertEquals(name, palette.surface, swapped.surfaceContainer)
            // The tile is told apart from the card, and the card from the page.
            assertTrue(name, contrast(palette.secondaryContainer, swapped.surfaceContainer) >= 1.15f)
            assertTrue(name, contrast(swapped.background, swapped.surfaceContainer) >= 1.08f)
        }
    }

    private fun contrast(a: Color, b: Color): Float {
        val (light, dark) = listOf(a.luminance(), b.luminance()).sortedDescending()
        return (light + 0.05f) / (dark + 0.05f)
    }
}
