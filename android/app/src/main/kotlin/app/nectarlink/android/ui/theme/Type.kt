// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.theme

import android.content.res.AssetManager
import androidx.compose.material3.Typography
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp

/**
 * The fonts bundled with the app (`assets/fonts` in the repository, packaged
 * as assets under `fonts/`): Figtree for text, Instrument Serif for
 * Graphite's headings, Space Mono for codes.
 */
@Immutable
class AppFonts(assets: AssetManager) {
    /** Figtree is a variable font: one file, every weight the app uses. */
    val sans = FontFamily(
        listOf(400, 500, 600, 650, 700).map { weight ->
            Font(
                "fonts/Figtree.ttf",
                assets,
                FontWeight(weight),
                variationSettings = FontVariation.Settings(FontVariation.weight(weight)),
            )
        },
    )
    val serif = FontFamily(Font("fonts/InstrumentSerif-Regular.ttf", assets))
    val mono = FontFamily(
        Font("fonts/SpaceMono-Regular.ttf", assets),
        Font("fonts/SpaceMono-Bold.ttf", assets, FontWeight.Bold),
    )
}

val LocalAppFonts = staticCompositionLocalOf<AppFonts> { error("NectarlinkTheme provides the fonts") }

/** Instrument Serif is narrow and small on its body: a heading in it takes a fifth more size. */
private const val SERIF_SCALE = 1.2f

/**
 * The type scale in docs/design/tokens.json, in the bundled fonts: bold headings in Bloom,
 * serif headings in Graphite. A step of Material's the tokens don't name keeps its size
 * between its neighbours and takes their spacing, never Material's wide one.
 */
internal fun typography(fonts: AppFonts, graphite: Boolean): Typography {
    val base = Typography()
    fun TextStyle.text(weight: Int, step: TypeStep) = copy(
        fontFamily = fonts.sans,
        fontWeight = FontWeight(weight),
        fontSize = step.size.sp,
        lineHeight = (step.size * step.lineHeight).sp,
        letterSpacing = step.tracking.em,
    )
    fun TextStyle.heading(step: TypeStep) = if (graphite) {
        text(400, step.copy(size = step.size * SERIF_SCALE, tracking = 0f))
            .copy(fontFamily = fonts.serif, fontWeight = FontWeight.Normal)
    } else {
        text(650, step)
    }
    val small = Tokens.typeDisplaySmall
    val headline = Tokens.typeHeadline
    return base.copy(
        displayLarge = base.displayLarge.heading(Tokens.typeDisplayLarge),
        displayMedium = base.displayMedium.heading(small.copy(size = 38f)),
        displaySmall = base.displaySmall.heading(small),
        headlineLarge = base.headlineLarge.heading(small),
        headlineMedium = base.headlineMedium.heading(small.copy(size = 26f)),
        headlineSmall = base.headlineSmall.heading(headline),
        titleLarge = base.titleLarge.text(600, headline.copy(size = 20f)),
        titleMedium = base.titleMedium.text(600, Tokens.typeTitle),
        titleSmall = base.titleSmall.text(600, Tokens.typeBody),
        bodyLarge = base.bodyLarge.text(400, Tokens.typeTitle.copy(lineHeight = Tokens.typeBody.lineHeight)),
        bodyMedium = base.bodyMedium.text(400, Tokens.typeBody),
        bodySmall = base.bodySmall.text(400, Tokens.typeBodySmall),
        labelLarge = base.labelLarge.text(600, Tokens.typeLabel.copy(size = Tokens.typeBody.size)),
        labelMedium = base.labelMedium.text(600, Tokens.typeLabel),
        labelSmall = base.labelSmall.text(500, Tokens.typeCaption),
    )
}
