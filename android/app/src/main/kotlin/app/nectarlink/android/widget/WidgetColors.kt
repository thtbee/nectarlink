// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.widget

import android.content.Context
import android.content.res.Configuration
import android.os.Build
import android.widget.RemoteViews
import androidx.compose.material3.ColorScheme
import androidx.compose.ui.graphics.toArgb
import app.nectarlink.android.R
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.widgetScheme

/** The colours of a widget in one mode, as Android's colour numbers. */
internal data class WidgetPalette(
    /** The widget itself. */
    val surface: Int,
    /** A button or row on it. */
    val container: Int,
    /** What sits on a row, and the well behind a cover. */
    val containerHigh: Int,
    val onSurface: Int,
    val onSurfaceVariant: Int,
    val primary: Int,
    val onPrimary: Int,
    val primaryContainer: Int,
    val onPrimaryContainer: Int,
    val outline: Int,
)

/** A widget's colours by day and by night. */
internal data class WidgetColors(val light: WidgetPalette, val dark: WidgetPalette) {
    companion object {
        /** The colours of [look], or null for a widget that keeps the ones its layout has. [playing]: the artwork's colour. */
        fun of(context: Context, look: WidgetLook, playing: UInt?): WidgetColors? = when (look) {
            WidgetLook.AS_PLACED -> null
            WidgetLook.HONEY -> WidgetColors(honey(context, night = false), honey(context, night = true))
            WidgetLook.GRAPHITE -> of(context, Appearance(theme = "graphite"), null)
            WidgetLook.HIVE -> of(context, Appearance(theme = "hive"), null)
            WidgetLook.WALLPAPER -> of(context, Appearance(), null)
            WidgetLook.APP -> of(context, Widgets.appearance(context).value, playing)
        }

        /** [appearance]'s colours: one mode for both where the app is always light or always dark. */
        fun of(context: Context, appearance: Appearance, playing: UInt?): WidgetColors {
            fun palette(dark: Boolean) = widgetScheme(context, appearance, dark, playing).toWidgetPalette()
            return when (appearance.mode) {
                "light" -> palette(dark = false).let { WidgetColors(it, it) }
                "dark" -> palette(dark = true).let { WidgetColors(it, it) }
                else -> WidgetColors(palette(dark = false), palette(dark = true))
            }
        }

        /** The colours widgets had before they could change, from the same resources their layouts use. */
        private fun honey(context: Context, night: Boolean): WidgetPalette {
            val config = Configuration(context.resources.configuration).apply {
                uiMode = (uiMode and Configuration.UI_MODE_NIGHT_MASK.inv()) or
                    if (night) Configuration.UI_MODE_NIGHT_YES else Configuration.UI_MODE_NIGHT_NO
            }
            val themed = context.createConfigurationContext(config)
            return WidgetPalette(
                surface = themed.getColor(R.color.widget_surface),
                container = themed.getColor(R.color.widget_container),
                containerHigh = themed.getColor(R.color.widget_container_high),
                onSurface = themed.getColor(R.color.widget_on_surface),
                onSurfaceVariant = themed.getColor(R.color.widget_on_surface_variant),
                primary = themed.getColor(R.color.widget_primary),
                onPrimary = themed.getColor(R.color.widget_on_primary),
                primaryContainer = themed.getColor(R.color.widget_primary_container),
                onPrimaryContainer = themed.getColor(R.color.widget_on_primary_container),
                outline = themed.getColor(R.color.widget_outline),
            )
        }
    }
}

private fun ColorScheme.toWidgetPalette() = WidgetPalette(
    surface = surface.toArgb(),
    // Graphite's surfaceContainer is its surface: a button there takes the next one up, everywhere.
    container = surfaceContainerHigh.toArgb(),
    containerHigh = surfaceContainerHighest.toArgb(),
    onSurface = onSurface.toArgb(),
    onSurfaceVariant = onSurfaceVariant.toArgb(),
    primary = primary.toArgb(),
    onPrimary = onPrimary.toArgb(),
    primaryContainer = primaryContainer.toArgb(),
    onPrimaryContainer = onPrimaryContainer.toArgb(),
    outline = outlineVariant.toArgb(),
)

/**
 * Puts a widget's colours on its views; without [colors] they keep the ones in their layout. From
 * Android 12 the launcher switches between day and night by itself. Before, a widget has one colour
 * for each view, [night]'s, and is drawn again when the phone's mode changes.
 */
internal class WidgetPaint(private val colors: WidgetColors?, private val night: Boolean) {
    /** Colours an `ImageView`'s picture: an icon, or the shape behind something. */
    fun picture(views: RemoteViews, id: Int, role: (WidgetPalette) -> Int) = set(views, id, "setColorFilter", role)

    fun text(views: RemoteViews, id: Int, role: (WidgetPalette) -> Int) = set(views, id, "setTextColor", role)

    /** The widget's own shape, behind everything. */
    fun card(views: RemoteViews) = picture(views, android.R.id.background, WidgetPalette::surface)

    private fun set(views: RemoteViews, id: Int, method: String, role: (WidgetPalette) -> Int) {
        val colors = colors ?: return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            views.setColorInt(id, method, role(colors.light), role(colors.dark))
        } else {
            views.setInt(id, method, role(if (night) colors.dark else colors.light))
        }
    }

    companion object {
        fun of(context: Context, look: WidgetLook, playing: UInt?): WidgetPaint {
            val mode = context.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK
            return WidgetPaint(WidgetColors.of(context, look, playing), night = mode == Configuration.UI_MODE_NIGHT_YES)
        }
    }
}
