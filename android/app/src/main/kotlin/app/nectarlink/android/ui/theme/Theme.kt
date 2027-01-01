// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.theme

import android.animation.ValueAnimator
import android.app.Activity
import android.graphics.Color as AndroidColor
import android.os.Build
import android.os.SystemClock
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.core.graphics.ColorUtils
import androidx.core.view.WindowCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import app.nectarlink.android.ui.AppLanguage

val LocalReducedMotion = compositionLocalOf { false }
val LocalGlassTheme = compositionLocalOf { false }

/**
 * Hive dark with Pure black on: Hive's own warm blacks ([Tokens.hiveCombBlack]), a quieter
 * comb, and honey hairlines on cards where other looks rely on fill or glow.
 */
val LocalHiveAmoled = compositionLocalOf { false }

/** Hive AMOLED's big honey card (the PC card on Home): deep honey rather than a lit slab. */
internal val HIVE_AMOLED_HERO = Color(0xFF261806)

/** Hive's palette: Wax in light, the comb's charcoal in dark, or its warm blacks with Pure black on. */
internal fun hivePalette(dark: Boolean, amoled: Boolean): Palette = when {
    !dark -> Tokens.hiveWax
    amoled -> Tokens.hiveCombBlack
    else -> Tokens.hiveComb
}

/**
 * Which black Pure black gives, as `generic` (the cool override for Graphite and the Black
 * colour) and `hive` (Hive's warm ramp). Only in dark; never both.
 */
internal fun pureBlack(theme: String, dark: Boolean, amoled: Boolean, isBlackSwatch: Boolean): Pair<Boolean, Boolean> {
    val on = dark && amoled
    val generic = on && (theme == "graphite" || isBlackSwatch) && theme != "hive"
    val hive = on && theme == "hive"
    return generic to hive
}

/** The honey hairline a card draws on Hive AMOLED's black ([alpha] of the primary), or none. */
@Composable
internal fun hiveAmoledEdge(alpha: Float = 0.16f): Color =
    if (LocalHiveAmoled.current) MaterialTheme.colorScheme.primary.copy(alpha = alpha) else Color.Transparent

/** Graphite: cards share the page's colour, so they draw a 1 px outlineVariant border instead. */
val LocalGraphiteTheme = compositionLocalOf { false }

/** The theme's dark colours, in light mode too: for what lies over the PC's picture, which is dark in every mode. */
internal val LocalDarkColors = compositionLocalOf { darkColorScheme() }
internal val LocalHomeCardColors = compositionLocalOf<HomeCardColors?> { null }

/** True when Android's "Remove animations" (animator duration scale 0) is enabled. */
@Composable
fun rememberReducedMotion(): Boolean {
    var reduced by remember { mutableStateOf(!ValueAnimator.areAnimatorsEnabled()) }
    val lifecycleOwner = LocalLifecycleOwner.current
    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                reduced = !ValueAnimator.areAnimatorsEnabled()
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }
    return reduced
}

/** The user's look choices (see Preferences, which also decides a new install's look). */
@androidx.compose.runtime.Immutable
data class Appearance(
    val theme: String = "bloom",
    val mode: String = "system",
    val seed: String = Tokens.DEFAULT_SEED,
    /** Bloom/Glass takes its colors from the wallpaper (Android 12+). */
    val dynamicColor: Boolean = true,
    /** True #000000 OLED black surfaces when in dark mode. */
    val amoled: Boolean = false,
    /** Hive's comb breathes and pulses (still with reduced motion or battery saver). */
    val combMotion: Boolean = true,
    /** A preset or exact hex color for the Home device cards, or null to follow the theme. */
    val homeCardSeed: String? = null,
    /** In Arabic and Persian: "" is laid out as the language reads, [LEFT_TO_RIGHT] from the left (#1696). */
    val direction: String = "",
) {
    companion object {
        const val LEFT_TO_RIGHT = "ltr"
    }
}

internal fun normalizeHomeCardHex(input: String?): String? {
    val hex = input?.trim()?.removePrefix("#") ?: return null
    if (hex.length != 6 || hex.any { it !in "0123456789abcdefABCDEF" }) return null
    return "#" + hex.uppercase()
}

@androidx.compose.runtime.Immutable
internal data class HomeCardColors(
    val background: Color,
    val ink: Color,
    val active: Color,
    val inactive: Color,
    val fillInk: Color = ink,
    val exact: Boolean = false,
)

internal fun customHomeCardColors(input: String?): HomeCardColors? {
    val hex = normalizeHomeCardHex(input) ?: return null
    val background = rgbColor(hex.drop(1).toUInt(16))
    val luminance = background.luminance()
    val ink = if (luminance >= 0.17913f) Color.Black else Color.White
    // Layered controls can tint up to 20% of the background.
    val tinted = ink.copy(alpha = 0.20f).compositeOver(background).luminance()
    val contrast = if (ink == Color.Black) (tinted + 0.05f) / 0.05f else 1.05f / (tinted + 0.05f)
    val fillInk = if (contrast >= 4.5f) ink else if (ink == Color.Black) Color.White else Color.Black
    // Offline is clearly dimmer than online: the dot is the same colour either way.
    return HomeCardColors(background, ink, ink, ink.copy(alpha = 0.38f), fillInk, exact = true)
}

internal fun homeCardColors(seed: String?, dark: Boolean): HomeCardColors? {
    val preset = Tokens.bloomSeeds[seed] ?: return customHomeCardColors(seed)
    val palette = if (dark) preset.dark else preset.light
    return HomeCardColors(palette.primaryContainer, palette.onPrimaryContainer, palette.primary, palette.outline)
}

private fun hslTone(hue: Float, sat: Float, lightness: Float): Color {
    val argb = ColorUtils.HSLToColor(
        floatArrayOf(
            hue.coerceIn(0f, 360f),
            sat.coerceIn(0f, 1f),
            lightness.coerceIn(0f, 1f),
        ),
    )
    return Color(argb)
}

private fun rgbColor(rgb: UInt): Color = Color(0xFF00_0000L or (rgb.toLong() and 0xFF_FFFFL))

/**
 * Builds a palette from a `0xRRGGBB` seed color
 * using the shared Rust perceptual tonal palette engine (`app.nectarlink.core.themeSchemeFromSeed`),
 * ensuring identical light and dark schemes on Android and Desktop.
 */
private fun paletteFromSeed(rgb: UInt, dark: Boolean): Palette {
    val ffiScheme = runCatching { app.nectarlink.core.themeSchemeFromSeed(rgb) }.getOrNull()
    if (ffiScheme != null) {
        val role = if (dark) ffiScheme.dark else ffiScheme.light
        return Palette(
            primary = rgbColor(role.primary),
            onPrimary = rgbColor(role.onPrimary),
            primaryContainer = rgbColor(role.primaryContainer),
            onPrimaryContainer = rgbColor(role.onPrimaryContainer),
            secondaryContainer = rgbColor(role.secondaryContainer),
            onSecondaryContainer = rgbColor(role.onSecondaryContainer),
            surface = rgbColor(role.surface),
            surfaceContainerLow = rgbColor(role.surfaceContainerLow),
            surfaceContainer = rgbColor(role.surfaceContainer),
            surfaceContainerHigh = rgbColor(role.surfaceContainerHigh),
            surfaceContainerHighest = rgbColor(role.surfaceContainerHighest),
            onSurface = rgbColor(role.onSurface),
            onSurfaceVariant = rgbColor(role.onSurfaceVariant),
            outline = rgbColor(role.outline),
            outlineVariant = rgbColor(role.outlineVariant),
        )
    }

    val r = ((rgb shr 16) and 0xFFu).toInt()
    val g = ((rgb shr 8) and 0xFFu).toInt()
    val b = (rgb and 0xFFu).toInt()
    val hsl = FloatArray(3)
    ColorUtils.RGBToHSL(r, g, b, hsl)
    val h = hsl[0]
    val s = hsl[1].coerceIn(0.36f, 0.88f)
    val seedLuma = (0.2126f * r + 0.7152f * g + 0.0722f * b) / 255f
    val secondaryHue = (h + 24f) % 360f
    val neutralS = (s * 0.24f).coerceIn(0.08f, 0.20f)
    val variantS = (s * 0.36f).coerceIn(0.14f, 0.30f)
    val contrastBoost = (seedLuma - 0.5f) * 0.04f

    return if (dark) {
        Palette(
            primary = hslTone(h, (s * 0.92f).coerceAtLeast(0.55f), (0.78f + contrastBoost).coerceIn(0.74f, 0.84f)),
            onPrimary = hslTone(h, (s * 0.85f).coerceAtLeast(0.45f), 0.15f),
            primaryContainer = hslTone(h, (s * 0.80f).coerceAtLeast(0.45f), (0.27f + contrastBoost).coerceIn(0.22f, 0.32f)),
            onPrimaryContainer = hslTone(h, (s * 0.92f).coerceAtLeast(0.55f), 0.91f),
            secondaryContainer = hslTone(secondaryHue, (s * 0.54f).coerceAtLeast(0.30f), 0.26f),
            onSecondaryContainer = hslTone(secondaryHue, (s * 0.72f).coerceAtLeast(0.42f), 0.89f),
            surface = hslTone(h, neutralS, 0.07f),
            surfaceContainerLow = hslTone(h, neutralS, 0.05f),
            surfaceContainer = hslTone(h, neutralS, 0.11f),
            surfaceContainerHigh = hslTone(h, neutralS, 0.16f),
            surfaceContainerHighest = hslTone(h, neutralS, 0.21f),
            onSurface = hslTone(h, neutralS, 0.92f),
            onSurfaceVariant = hslTone(h, variantS, 0.79f),
            outline = hslTone(h, variantS, 0.56f),
            outlineVariant = hslTone(h, variantS, 0.28f),
        )
    } else {
        Palette(
            primary = hslTone(h, (s * 0.88f).coerceAtLeast(0.52f), (0.34f - contrastBoost).coerceIn(0.28f, 0.40f)),
            onPrimary = Color.White,
            primaryContainer = hslTone(h, (s * 0.88f).coerceAtLeast(0.50f), 0.88f),
            onPrimaryContainer = hslTone(h, (s * 0.85f).coerceAtLeast(0.45f), 0.13f),
            secondaryContainer = hslTone(secondaryHue, (s * 0.56f).coerceAtLeast(0.30f), 0.89f),
            onSecondaryContainer = hslTone(secondaryHue, (s * 0.62f).coerceAtLeast(0.34f), 0.14f),
            surface = hslTone(h, neutralS, 0.98f),
            surfaceContainerLow = hslTone(h, neutralS, 0.95f),
            surfaceContainer = hslTone(h, neutralS, 0.93f),
            surfaceContainerHigh = hslTone(h, neutralS, 0.90f),
            surfaceContainerHighest = hslTone(h, neutralS, 0.87f),
            onSurface = hslTone(h, neutralS, 0.10f),
            onSurfaceVariant = hslTone(h, variantS, 0.27f),
            outline = hslTone(h, variantS, 0.46f),
            outlineVariant = hslTone(h, variantS, 0.78f),
        )
    }
}

/** [opposite]: the same look's palette in the other mode, for what sits on an inverse surface (the message bar). */
private fun Palette.toScheme(dark: Boolean, error: Color, opposite: Palette): ColorScheme {
    val base = if (dark) darkColorScheme() else lightColorScheme()
    return base.copy(
        primary = primary,
        onPrimary = onPrimary,
        primaryContainer = primaryContainer,
        onPrimaryContainer = onPrimaryContainer,
        secondary = primary,
        onSecondary = onPrimary,
        secondaryContainer = secondaryContainer,
        onSecondaryContainer = onSecondaryContainer,
        tertiary = primary,
        onTertiary = onPrimary,
        tertiaryContainer = secondaryContainer,
        onTertiaryContainer = onSecondaryContainer,
        background = surface,
        onBackground = onSurface,
        surface = surface,
        onSurface = onSurface,
        surfaceVariant = surfaceContainerHigh,
        onSurfaceVariant = onSurfaceVariant,
        surfaceContainerLowest = surface,
        surfaceContainerLow = surfaceContainerLow,
        surfaceContainer = surfaceContainer,
        surfaceContainerHigh = surfaceContainerHigh,
        surfaceContainerHighest = surfaceContainerHighest,
        outline = outline,
        outlineVariant = outlineVariant,
        error = error,
        errorContainer = error.copy(alpha = if (dark) 0.24f else 0.14f).compositeOver(surface),
        onErrorContainer = onSurface,
        inverseSurface = onSurface,
        inverseOnSurface = surface,
        inversePrimary = opposite.primary,
    )
}

/**
 * Bloom in light: the page takes the container's tone and the cards the surface's, so a card
 * stands out from the page and what's on it from the card. The colours are the palette's own,
 * only swapped. In dark the container is already the lighter of the two.
 */
internal fun ColorScheme.withCardsOnPage(): ColorScheme = copy(
    background = surfaceContainer,
    surfaceContainer = surface,
)

/**
 * Applies adaptive surface translucency in Glass mode with a subtle uniform
 * hairline border and high-legibility modal containers.
 */
private fun ColorScheme.toGlassScheme(dark: Boolean): ColorScheme {
    val tintArgb = primary.let {
        android.graphics.Color.argb(
            (it.alpha * 255).toInt(),
            (it.red * 255).toInt(),
            (it.green * 255).toInt(),
            (it.blue * 255).toInt(),
        )
    }
    fun blendWithTint(c: Color, ratio: Float, alpha: Float): Color {
        val cArgb = android.graphics.Color.argb(
            255,
            (c.red * 255).toInt(),
            (c.green * 255).toInt(),
            (c.blue * 255).toInt(),
        )
        return Color(ColorUtils.blendARGB(cArgb, tintArgb, ratio)).copy(alpha = alpha)
    }
    return if (dark) {
        copy(
            surfaceContainerLowest = surface.copy(alpha = 0.52f),
            surfaceContainerLow = blendWithTint(surfaceContainerLow, 0.08f, 0.62f),
            surfaceContainer = blendWithTint(surfaceContainer, 0.10f, 0.72f),
            surfaceContainerHigh = blendWithTint(surfaceContainerHigh, 0.12f, 0.88f),
            surfaceContainerHighest = blendWithTint(surfaceContainerHighest, 0.14f, 0.94f),
            surfaceVariant = blendWithTint(surfaceVariant, 0.10f, 0.78f),
            primaryContainer = primaryContainer.copy(alpha = 0.82f),
            secondaryContainer = secondaryContainer.copy(alpha = 0.78f),
            tertiaryContainer = tertiaryContainer.copy(alpha = 0.80f),
            outlineVariant = Color.White.copy(alpha = 0.12f),
        )
    } else {
        copy(
            surfaceContainerLowest = Color.White.copy(alpha = 0.64f),
            surfaceContainerLow = blendWithTint(Color.White, 0.04f, 0.74f),
            surfaceContainer = blendWithTint(Color.White, 0.06f, 0.82f),
            surfaceContainerHigh = blendWithTint(surfaceContainerHigh, 0.10f, 0.92f),
            surfaceContainerHighest = blendWithTint(surfaceContainerHighest, 0.12f, 0.96f),
            surfaceVariant = blendWithTint(surfaceVariant, 0.08f, 0.84f),
            primaryContainer = primaryContainer.copy(alpha = 0.86f),
            secondaryContainer = secondaryContainer.copy(alpha = 0.84f),
            tertiaryContainer = tertiaryContainer.copy(alpha = 0.86f),
            outlineVariant = primary.copy(alpha = 0.18f),
        )
    }
}

/**
 * Stock accents that some skins (Samsung One UI with its "Color palette" option off)
 * report from `system_accent1_*` regardless of the wallpaper.
 */
private val STOCK_SYSTEM_ACCENTS = setOf(0xFF697E9B.toInt(), 0xFF006782.toInt())

@androidx.annotation.RequiresApi(Build.VERSION_CODES.S)
private fun android.app.WallpaperColors.seed(): UInt = (primaryColor.toArgb().toLong() and 0xFF_FFFFL).toUInt()

/** The wallpaper's primary color as an `0xRRGGBB` seed, or null where Android doesn't tell. */
@androidx.annotation.RequiresApi(Build.VERSION_CODES.S)
private fun wallpaperSeed(context: android.content.Context): UInt? = runCatching {
    val wm = context.getSystemService(android.app.WallpaperManager::class.java)
    val colors = wm?.getWallpaperColors(android.app.WallpaperManager.FLAG_SYSTEM)
        ?: wm?.getWallpaperColors(android.app.WallpaperManager.FLAG_LOCK)
    colors?.seed()
}.getOrNull()

/**
 * The wallpaper's primary color as an `0xRRGGBB` seed, kept current through
 * [android.app.WallpaperManager.OnColorsChangedListener]. Null when disabled or unavailable.
 */
@Composable
private fun rememberWallpaperSeed(enabled: Boolean): UInt? {
    val context = LocalContext.current
    var seed by remember { mutableStateOf<UInt?>(null) }
    DisposableEffect(context, enabled) {
        if (!enabled || Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
            seed = null
            return@DisposableEffect onDispose { }
        }
        val wm = context.getSystemService(android.app.WallpaperManager::class.java)
        seed = wallpaperSeed(context)
        val listener = android.app.WallpaperManager.OnColorsChangedListener { colors, which ->
            if (which and android.app.WallpaperManager.FLAG_SYSTEM != 0) {
                colors?.seed()?.let { seed = it }
            }
        }
        val handler = android.os.Handler(android.os.Looper.getMainLooper())
        runCatching { wm?.addOnColorsChangedListener(listener, handler) }
        onDispose { runCatching { wm?.removeOnColorsChangedListener(listener) } }
    }
    return seed
}

/** Whether the system's accent says nothing about the wallpaper ([STOCK_SYSTEM_ACCENTS]). */
@androidx.annotation.RequiresApi(Build.VERSION_CODES.S)
private fun systemAccentIsStock(context: android.content.Context): Boolean {
    val accent = runCatching { context.getColor(android.R.color.system_accent1_500) }.getOrNull()
    return accent == null || accent in STOCK_SYSTEM_ACCENTS
}

/**
 * Wallpaper colors: the system's Material You scheme when the device provides a real one,
 * otherwise a scheme built from the wallpaper's own primary color.
 */
@androidx.annotation.RequiresApi(Build.VERSION_CODES.S)
private fun wallpaperScheme(
    context: android.content.Context,
    dark: Boolean,
    error: Color,
    wallpaperSeed: UInt?,
): ColorScheme {
    if (wallpaperSeed != null && systemAccentIsStock(context)) {
        return paletteFromSeed(wallpaperSeed, dark).toScheme(dark, error, paletteFromSeed(wallpaperSeed, !dark))
    }
    return if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
}

/** Applies true #000000 OLED black surfaces and deep contrast containers when in dark + AMOLED mode. */
private fun ColorScheme.toAmoledScheme(glass: Boolean): ColorScheme = copy(
    background = Color.Black,
    surface = Color.Black,
    surfaceContainerLowest = Color.Black,
    surfaceContainerLow = Color(0xFF050608).copy(alpha = if (glass) 0.74f else 1f),
    surfaceContainer = Color(0xFF0A0B0E).copy(alpha = if (glass) 0.80f else 1f),
    surfaceContainerHigh = Color(0xFF111318).copy(alpha = if (glass) 0.90f else 1f),
    surfaceContainerHighest = Color(0xFF191C24).copy(alpha = if (glass) 0.95f else 1f),
    surfaceVariant = Color(0xFF12141A).copy(alpha = if (glass) 0.86f else 1f),
    outlineVariant = if (glass) Color.White.copy(alpha = 0.12f) else Color(0xFF22252E),
)

/** The artwork's color, for a look that takes it: only Bloom and Glass can, with "Media artwork color" on. */
private fun Appearance.artworkSeed(playing: UInt?): UInt? =
    playing.takeIf { theme != "graphite" && theme != "hive" && seed == "artwork" }

/** Whether this look takes the wallpaper's colors: Graphite and Hive keep their own, and Android 12 brought them. */
private fun Appearance.fromWallpaper(): Boolean =
    theme != "graphite" && theme != "hive" && dynamicColor && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S

/** The colors [appearance] picks, before Glass, Bloom's light cards and pure black make their changes. */
private fun lookScheme(
    context: android.content.Context,
    appearance: Appearance,
    dark: Boolean,
    artworkSeed: UInt?,
    wallpaperSeed: UInt?,
): ColorScheme {
    val hive = appearance.theme == "hive"
    val error = when {
        hive -> if (dark) Tokens.hiveCombError else Tokens.hiveWaxError
        else -> if (dark) Tokens.errorDark else Tokens.errorLight
    }
    return when {
        hive -> hivePalette(dark, dark && appearance.amoled).toScheme(dark, error, hivePalette(!dark, false))
        appearance.theme == "graphite" ->
            if (dark) {
                Tokens.graphiteSlate.toScheme(true, error, Tokens.graphitePaper)
            } else {
                Tokens.graphitePaper.toScheme(false, error, Tokens.graphiteSlate)
            }
        artworkSeed != null -> paletteFromSeed(artworkSeed, dark).toScheme(dark, error, paletteFromSeed(artworkSeed, !dark))
        appearance.fromWallpaper() && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S ->
            wallpaperScheme(context, dark, error, wallpaperSeed)
        else -> {
            val seed = Tokens.bloomSeeds[appearance.seed] ?: Tokens.bloomSeeds.getValue(Tokens.DEFAULT_SEED)
            if (dark) seed.dark.toScheme(true, error, seed.light) else seed.light.toScheme(false, error, seed.dark)
        }
    }
}

/**
 * The colors of [appearance] for what's drawn outside the app's own screens: the home-screen
 * widgets. Glass stays solid there, since the wallpaper behind can be anything. [playing] is
 * the color of the artwork that plays now.
 */
internal fun widgetScheme(context: android.content.Context, appearance: Appearance, dark: Boolean, playing: UInt?): ColorScheme {
    val artwork = appearance.artworkSeed(playing)
    val wallpaper = if (
        artwork == null && appearance.fromWallpaper() &&
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && systemAccentIsStock(context)
    ) {
        wallpaperSeed(context)
    } else {
        null
    }
    val scheme = lookScheme(context, appearance, dark, artwork, wallpaper)
    val blackSwatch = !appearance.dynamicColor && appearance.seed == "black"
    val (black, _) = pureBlack(appearance.theme, dark, appearance.amoled, blackSwatch)
    return if (black) scheme.toAmoledScheme(glass = false) else scheme
}

/** Shapes from the tokens: Glass and Bloom are smoothly rounded, Hive a little firmer, Graphite crisp. */
private fun shapes(graphite: Boolean, glass: Boolean, hive: Boolean) = when {
    hive -> Shapes(
        extraSmall = RoundedCornerShape(6.dp),
        small = RoundedCornerShape(10.dp),
        medium = RoundedCornerShape(14.dp),
        large = RoundedCornerShape(18.dp),
        extraLarge = RoundedCornerShape(24.dp),
    )
    graphite -> Shapes(
        extraSmall = RoundedCornerShape(2.dp),
        small = RoundedCornerShape(3.dp),
        medium = RoundedCornerShape(4.dp),
        large = RoundedCornerShape(4.dp),
        extraLarge = RoundedCornerShape(6.dp),
    )
    glass -> Shapes(
        extraSmall = RoundedCornerShape(10.dp),
        small = RoundedCornerShape(14.dp),
        medium = RoundedCornerShape(20.dp),
        large = RoundedCornerShape(24.dp),
        extraLarge = RoundedCornerShape(30.dp),
    )
    else -> Shapes(
        extraSmall = RoundedCornerShape(8.dp),
        small = RoundedCornerShape(12.dp),
        medium = RoundedCornerShape(16.dp),
        large = RoundedCornerShape(20.dp),
        extraLarge = RoundedCornerShape(28.dp),
    )
}

/** Frosted Switch colors when Glass mode is active, or standard Material 3 Switch colors otherwise. */
@Composable
fun nectarSwitchColors(): androidx.compose.material3.SwitchColors {
    val isGlass = LocalGlassTheme.current
    val scheme = MaterialTheme.colorScheme
    return if (isGlass) {
        androidx.compose.material3.SwitchDefaults.colors(
            checkedThumbColor = Color.White,
            checkedTrackColor = scheme.primary.copy(alpha = 0.62f),
            checkedBorderColor = scheme.outlineVariant,
            uncheckedThumbColor = scheme.onSurface.copy(alpha = 0.82f),
            uncheckedTrackColor = scheme.surfaceContainerHighest.copy(alpha = 0.42f),
            uncheckedBorderColor = scheme.outlineVariant,
        )
    } else {
        androidx.compose.material3.SwitchDefaults.colors()
    }
}

/**
 * The app's theme. `backdrop`: this is the app's main window, which draws the
 * theme's background itself (and Hive's comb on it); other screens keep a
 * plain opaque background.
 */
@Composable
fun NectarlinkTheme(
    appearance: Appearance = Appearance(),
    mediaSeedColor: UInt? = null,
    backdrop: Boolean = false,
    content: @Composable () -> Unit,
) {
    val dark = when (appearance.mode) {
        "light" -> false
        "dark" -> true
        else -> isSystemInDarkTheme()
    }
    val graphite = appearance.theme == "graphite"
    val glass = appearance.theme == "glass"
    // Hive keeps its own honey: no wallpaper, artwork or phone colors.
    val hive = appearance.theme == "hive"
    val isBlackSwatch = !appearance.dynamicColor && appearance.seed == "black"
    // Hive takes its own warm blacks from the palette, not the cool override.
    val (amoledActive, hiveAmoled) = pureBlack(appearance.theme, dark, appearance.amoled, isBlackSwatch)
    val context = LocalContext.current
    // The settings alone pick the color source. Artwork applies only when the user turned
    // "Media artwork color" on; with nothing playing, it falls back to the wallpaper or preset.
    val artworkSeed = appearance.artworkSeed(mediaSeedColor)
    val wallpaperSeed = rememberWallpaperSeed(enabled = appearance.fromWallpaper() && artworkSeed == null)
    val baseScheme = remember(
        context, appearance.theme, appearance.seed, appearance.dynamicColor, appearance.amoled, dark, artworkSeed, wallpaperSeed,
    ) {
        lookScheme(context, appearance, dark, artworkSeed, wallpaperSeed)
    }
    val cardPalette = remember(appearance.homeCardSeed, dark) {
        homeCardColors(appearance.homeCardSeed, dark)
    }
    val combBehind = hive && backdrop
    val bloom = !graphite && !glass && !hive
    val targetScheme = remember(baseScheme, glass, bloom, dark, amoledActive, combBehind) {
        val withGlass = when {
            glass -> baseScheme.toGlassScheme(dark)
            bloom && !dark -> baseScheme.withCardsOnPage()
            else -> baseScheme
        }
        val withAmoled = if (amoledActive) withGlass.toAmoledScheme(glass) else withGlass
        // Screens let the comb show through; the window paints the surface under it.
        if (combBehind) withAmoled.copy(background = Color.Transparent) else withAmoled
    }
    val darkColors = if (dark) {
        targetScheme
    } else {
        remember(
            context, appearance.theme, appearance.seed, appearance.dynamicColor, appearance.amoled, artworkSeed, wallpaperSeed,
        ) {
            lookScheme(context, appearance, dark = true, artworkSeed, wallpaperSeed)
        }
    }
    val reducedMotion = rememberReducedMotion()
    val powerSaver = rememberPowerSaver()

    // System bar icons follow the app's theme, which can differ from the system's.
    val view = LocalView.current
    if (!view.isInEditMode) {
        androidx.compose.runtime.LaunchedEffect(view, dark) {
            val window = (view.context as? Activity)?.window ?: return@LaunchedEffect
            WindowCompat.getInsetsController(window, view).apply {
                isAppearanceLightStatusBars = !dark
                isAppearanceLightNavigationBars = !dark
            }
        }
    }
    val assets = context.assets
    val arabic = AppLanguage.readsRightToLeft(LocalConfiguration.current)
    val fonts = remember(assets, arabic) { AppFonts(assets, arabic) }
    val currentShapes = remember(graphite, glass, hive) { shapes(graphite, glass, hive) }
    // Arabic or Persian from left to right: the layout turns, the words read as they always do.
    val leftToRight = appearance.direction == Appearance.LEFT_TO_RIGHT && arabic
    val reading = if (leftToRight) RIGHT_TO_LEFT_FROM_THE_LEFT else TextStyle.Default
    val currentTypography = remember(fonts, graphite, reading) { typography(fonts, graphite).reading(reading) }
    CompositionLocalProvider(
        LocalLayoutDirection provides if (leftToRight) LayoutDirection.Ltr else LocalLayoutDirection.current,
        LocalTextReading provides reading,
        LocalAppFonts provides fonts,
        LocalReducedMotion provides reducedMotion,
        LocalGlassTheme provides glass,
        LocalHiveAmoled provides hiveAmoled,
        LocalGraphiteTheme provides graphite,
        LocalDarkColors provides darkColors,
        LocalHomeCardColors provides cardPalette,
        LocalHiveTheme provides hive,
    ) {
        MaterialTheme(
            colorScheme = targetScheme,
            shapes = currentShapes,
            typography = currentTypography,
        ) {
            // The content stays in one place for every theme: calling it from
            // separate branches would rebuild the whole app on a switch to or
            // from Hive, losing state such as the selected tab.
            val touchedAt = remember { mutableLongStateOf(0L) }
            androidx.compose.foundation.layout.Box(
                androidx.compose.ui.Modifier.fillMaxSize().then(
                    if (combBehind) {
                        androidx.compose.ui.Modifier.background(baseScheme.surface).pointerInput(Unit) {
                            // Only notes that there was a touch: whoever it's for still gets it.
                            awaitPointerEventScope {
                                while (true) {
                                    awaitPointerEvent(PointerEventPass.Initial)
                                    touchedAt.longValue = SystemClock.uptimeMillis()
                                }
                            }
                        }
                    } else {
                        androidx.compose.ui.Modifier
                    },
                ),
            ) {
                if (combBehind) {
                    HiveComb(
                        dark = dark,
                        amoled = hiveAmoled,
                        animate = appearance.combMotion && !reducedMotion && !powerSaver,
                        wokenAt = { touchedAt.longValue },
                    )
                }
                content()
            }
        }
    }
}

/**
 * Single-pass cached card background with a subtle uniform hairline border and no top-edge glare.
 */
fun Modifier.liquidGlassCard(
    cornerRadius: Dp = 24.dp,
    isGlass: Boolean,
    baseColor: Color,
    outlineColor: Color = Color.Transparent,
): Modifier = this.drawWithCache {
    val radiusPx = cornerRadius.toPx()
    val cr = CornerRadius(radiusPx, radiusPx)
    val strokePx = 1.dp.toPx()
    val halfStroke = strokePx * 0.5f
    val topLeftOffset = Offset(halfStroke, halfStroke)
    val insetSize = Size(
        (size.width - strokePx).coerceAtLeast(0f),
        (size.height - strokePx).coerceAtLeast(0f),
    )
    val isDarkSurface = (baseColor.red * 0.299f + baseColor.green * 0.587f + baseColor.blue * 0.114f) < 0.5f
    val uniformRimColor = if (isGlass) {
        if (outlineColor.alpha > 0f) {
            outlineColor.copy(alpha = outlineColor.alpha.coerceAtMost(if (isDarkSurface) 0.14f else 0.22f))
        } else {
            Color.White.copy(alpha = if (isDarkSurface) 0.10f else 0.22f)
        }
    } else {
        outlineColor
    }
    val strokeStyle = Stroke(width = strokePx)
    onDrawBehind {
        drawRoundRect(color = baseColor, cornerRadius = cr)
        if (uniformRimColor.alpha > 0f) {
            drawRoundRect(
                color = uniformRimColor,
                topLeft = topLeftOffset,
                size = insetSize,
                cornerRadius = cr,
                style = strokeStyle,
            )
        }
    }
}

/** High-legibility adaptive frosted container color for modal sheets and dialogs in Glass mode. */
@Composable
fun glassModalContainerColor(): Color {
    val isGlass = LocalGlassTheme.current
    val scheme = MaterialTheme.colorScheme
    if (!isGlass) return scheme.surfaceContainerHigh
    val luma = scheme.surface.red * 0.299f + scheme.surface.green * 0.587f + scheme.surface.blue * 0.114f
    val base = if (luma < 0.5f) Color(0xFF141720) else Color(0xFFF7F8FC)
    val tinted = Color(
        ColorUtils.blendARGB(
            android.graphics.Color.argb(255, (base.red * 255).toInt(), (base.green * 255).toInt(), (base.blue * 255).toInt()),
            android.graphics.Color.argb(255, (scheme.primary.red * 255).toInt(), (scheme.primary.green * 255).toInt(), (scheme.primary.blue * 255).toInt()),
            if (luma < 0.5f) 0.12f else 0.06f,
        ),
    )
    return tinted.copy(alpha = if (luma < 0.5f) 0.95f else 0.97f)
}

/**
 * Deepened backdrop scrim color when sheets or dialogs open in Glass mode so background text never
 * bleeds through, and on Hive AMOLED, where black over black needs more to dim what's behind.
 */
@Composable
fun glassModalScrimColor(): Color = when {
    LocalGlassTheme.current -> Color.Black.copy(alpha = 0.62f)
    LocalHiveAmoled.current -> Color.Black.copy(alpha = 0.72f)
    else -> Color.Black.copy(alpha = 0.38f)
}

/**
 * Lightweight zero-RenderNode interior well for bento strips and inner rows.
 */
fun Modifier.bentoWell(
    cornerRadius: Dp = 16.dp,
    fillColor: Color,
    borderColor: Color = Color.Transparent,
): Modifier = this.drawWithCache {
    val r = cornerRadius.toPx()
    val cr = CornerRadius(r, r)
    val strokePx = 1.dp.toPx()
    val halfStroke = strokePx * 0.5f
    val topLeftOffset = Offset(halfStroke, halfStroke)
    val insetSize = Size(
        (size.width - strokePx).coerceAtLeast(0f),
        (size.height - strokePx).coerceAtLeast(0f),
    )
    val strokeStyle = Stroke(width = strokePx)
    onDrawBehind {
        drawRoundRect(color = fillColor, cornerRadius = cr)
        if (borderColor.alpha > 0f) {
            drawRoundRect(
                color = borderColor,
                topLeft = topLeftOffset,
                size = insetSize,
                cornerRadius = cr,
                style = strokeStyle,
            )
        }
    }
}

