// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import app.nectarlink.android.ui.theme.AppFonts
import app.nectarlink.android.ui.theme.LocalAppFonts
import app.nectarlink.android.ui.theme.LocalGlassTheme
import app.nectarlink.android.ui.theme.LocalGraphiteTheme
import app.nectarlink.android.ui.theme.LocalHiveTheme
import app.nectarlink.android.ui.theme.LocalTextReading
import app.nectarlink.android.ui.theme.reading

/**
 * Home's own look, in every theme: Material's text sizes, and in Bloom's light mode cards a shade
 * darker than the page, where the other screens have them lighter.
 */
@Composable
internal fun HomeLook(content: @Composable () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val swapped = cardsLighterThanPage()
    val colors = remember(scheme, swapped) { if (swapped) scheme.withPageLighterThanCards() else scheme }
    val fonts = LocalAppFonts.current
    val graphite = LocalGraphiteTheme.current
    val reading = LocalTextReading.current
    val type = remember(fonts, graphite, reading) { homeTypography(fonts, graphite).reading(reading) }
    MaterialTheme(colorScheme = colors, typography = type, content = content)
}

/** The page under Home's cards: the other screens' own, except in Bloom's light mode. */
@Composable
internal fun homePageColor(): Color {
    val scheme = MaterialTheme.colorScheme
    return if (cardsLighterThanPage()) scheme.withPageLighterThanCards().background else scheme.background
}

/** Whether the theme has its cards lighter than the page: Bloom in light. */
@Composable
private fun cardsLighterThanPage(): Boolean =
    !LocalGraphiteTheme.current && !LocalGlassTheme.current && !LocalHiveTheme.current &&
        MaterialTheme.colorScheme.surface.luminance() >= 0.5f

/** The page's tone and the cards', the other way round. */
internal fun ColorScheme.withPageLighterThanCards(): ColorScheme =
    copy(background = surfaceContainer, surfaceContainer = background)

/**
 * Material's type scale in the bundled fonts: bold headings in Bloom, serif headings in Graphite.
 */
private fun homeTypography(fonts: AppFonts, graphite: Boolean): Typography {
    val base = Typography()
    fun TextStyle.text(weight: Int) = copy(fontFamily = fonts.sans, fontWeight = FontWeight(weight))
    fun TextStyle.heading() =
        if (graphite) copy(fontFamily = fonts.serif, fontWeight = FontWeight.Normal) else text(650)
    return base.copy(
        displayLarge = base.displayLarge.heading(),
        displayMedium = base.displayMedium.heading(),
        displaySmall = base.displaySmall.heading(),
        headlineLarge = base.headlineLarge.heading(),
        headlineMedium = base.headlineMedium.heading(),
        headlineSmall = base.headlineSmall.heading(),
        titleLarge = base.titleLarge.text(600),
        titleMedium = base.titleMedium.text(600),
        titleSmall = base.titleSmall.text(600),
        bodyLarge = base.bodyLarge.text(400),
        bodyMedium = base.bodyMedium.text(400),
        bodySmall = base.bodySmall.text(400),
        labelLarge = base.labelLarge.text(600),
        labelMedium = base.labelMedium.text(600),
        labelSmall = base.labelSmall.text(500),
    )
}
