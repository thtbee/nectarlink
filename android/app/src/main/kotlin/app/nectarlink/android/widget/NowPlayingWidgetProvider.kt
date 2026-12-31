// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.widget

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Shader
import android.os.Bundle
import android.view.View
import android.widget.RemoteViews
import androidx.core.graphics.createBitmap
import app.nectarlink.android.R
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.Device

/** Now playing: what plays on the PC, with Previous, Play or Pause, and Next, or the buttons the user picks. */
class NowPlayingWidgetProvider : BloomWidget() {

    override fun render(context: Context, id: Int, options: Bundle, state: CoreState?, config: WidgetConfig): RemoteViews {
        val views = RemoteViews(context.packageName, R.layout.widget_now_playing)
        views.setOnClickPendingIntent(R.id.np_root, Widgets.openApp(context))
        val pc = Widgets.pcFor(context, id, state)
        val pcName = pc?.name?.ifBlank { null } ?: context.getString(R.string.your_pc)
        val paint = WidgetPaint.of(context, config.look, state?.activeMediaColor)
        color(views, paint)
        val several = Widgets.pcs(state).size > 1
        views.setViewVisibility(R.id.np_chevron, if (several) View.VISIBLE else View.GONE)
        // The cover, the gap beside it, the edges and the arrow.
        views.setInt(R.id.np_source, "setMaxWidth", Widgets.nameWidth(context, options, taken = if (several) 128 else 110))
        val height = Widgets.heightDp(options)
        // A finger's height around the small line that picks the PC, where there's room for it.
        val pad = when {
            !several -> 0
            height >= ROOMY_DP -> 16
            else -> 6
        }
        val padPx = Widgets.px(context, pad)
        views.setViewPadding(R.id.np_source_row, 0, padPx, 0, padPx)
        val media = if (pc?.online == true) Widgets.media(context, pc.id) else null
        // With large text a short widget keeps the title whole and lets go of the line under it.
        val room = height - CONTROLS_DP - 2 * pad - (ABOVE_SUBTITLE_SP * Widgets.fontScale(context)).toInt()
        val lines = if (Widgets.fontScale(context) <= 1f || height <= 0) {
            2
        } else {
            (room / (SUBTITLE_LINE_SP * Widgets.fontScale(context))).toInt().coerceIn(0, 2)
        }
        views.setInt(R.id.np_subtitle, "setMaxLines", lines.coerceAtLeast(1))
        if (several) {
            views.setOnClickPendingIntent(R.id.np_source_row, Widgets.pcPicker(context, id))
            views.setContentDescription(R.id.np_source_row, context.getString(R.string.widget_choose_pc))
        }
        controls(context, views, id, options, pc, paint, config)

        if (pc == null || media == null) {
            val gone = Widgets.pcIsGone(context, id, state)
            if (gone) views.setOnClickPendingIntent(R.id.np_root, Widgets.pcPicker(context, id))
            views.setTextViewText(R.id.np_source, if (pc == null) "" else context.getString(R.string.widget_media_on_pc, pcName))
            views.setTextViewText(
                R.id.np_title,
                context.getString(
                    when {
                        gone -> R.string.widget_pc_gone
                        pc == null -> R.string.widget_pc_no_pc
                        else -> R.string.widget_media_nothing
                    },
                ),
            )
            views.setTextViewText(
                R.id.np_subtitle,
                when {
                    gone -> context.getString(R.string.widget_choose_pc)
                    pc == null -> context.getString(R.string.widget_pc_tap_to_pair)
                    else -> context.getString(R.string.widget_media_nothing_hint, pcName)
                },
            )
            views.setViewVisibility(R.id.np_subtitle, if (lines == 0) View.GONE else View.VISIBLE)
            views.setViewVisibility(R.id.np_art_image, View.GONE)
            return views
        }

        views.setTextViewText(R.id.np_source, context.getString(R.string.widget_media_on_pc, pcName))
        views.setTextViewText(R.id.np_title, media.title)
        views.setTextViewText(R.id.np_subtitle, media.subtitle)
        views.setViewVisibility(R.id.np_subtitle, if (media.subtitle.isBlank() || lines == 0) View.GONE else View.VISIBLE)
        val art = media.artwork?.let { rounded(it) }
        if (art != null) {
            views.setImageViewBitmap(R.id.np_art_image, art)
            views.setViewVisibility(R.id.np_art_image, View.VISIBLE)
        } else {
            views.setViewVisibility(R.id.np_art_image, View.GONE)
        }
        return views
    }

    /** The buttons, as many as fit. They stay, dimmed, while nothing plays, so the widget keeps its shape. */
    private fun controls(
        context: Context,
        views: RemoteViews,
        id: Int,
        options: Bundle,
        pc: Device?,
        paint: WidgetPaint,
        config: WidgetConfig,
    ) {
        val actions = config.actionsOf(WidgetKind.NOW_PLAYING)
        val fit = WidgetFit.controls(actions.size, Widgets.widthDp(options), standard = config.actions == null)
        views.setViewVisibility(R.id.np_controls, View.VISIBLE)
        views.removeAllViews(R.id.np_controls)
        for (action in actions.take(fit)) {
            views.addView(R.id.np_controls, WidgetTiles.control(context, id, action, pc, paint))
        }
    }

    private fun color(views: RemoteViews, paint: WidgetPaint) {
        paint.card(views)
        paint.picture(views, R.id.np_art_fill, WidgetPalette::containerHigh)
        paint.picture(views, R.id.np_art_icon, WidgetPalette::primary)
        paint.text(views, R.id.np_source, WidgetPalette::primary)
        paint.picture(views, R.id.np_chevron, WidgetPalette::primary)
        paint.text(views, R.id.np_title, WidgetPalette::onSurface)
        paint.text(views, R.id.np_subtitle, WidgetPalette::onSurfaceVariant)
    }

    /**
     * The cover scaled down and cut to the art well's corners. Widgets travel
     * to the launcher as parcels, so a small bitmap keeps them under its limit.
     */
    private fun rounded(source: Bitmap): Bitmap? = runCatching {
        val size = ART_PX
        val scale = maxOf(size.toFloat() / source.width, size.toFloat() / source.height)
        val out = createBitmap(size, size)
        val shader = BitmapShader(source, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP).apply {
            setLocalMatrix(
                android.graphics.Matrix().apply {
                    setScale(scale, scale)
                    postTranslate((size - source.width * scale) / 2f, (size - source.height * scale) / 2f)
                },
            )
        }
        val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG).apply { this.shader = shader }
        // The well's 16dp corner, in the bitmap's own pixels.
        val radius = 16f * size / ART_DP
        Canvas(out).drawRoundRect(RectF(0f, 0f, size.toFloat(), size.toFloat()), radius, radius, paint)
        out
    }.getOrNull()

    private companion object {
        /** The art well's size in the layout. */
        const val ART_DP = 72f
        const val ART_PX = 216

        /** From this height the text column has room for a 48dp line. */
        const val ROOMY_DP = 160

        /** The buttons, the gap above them and the edges. */
        const val CONTROLS_DP = 78

        /** The lines over the subtitle, and one of its own, at the usual text size. */
        const val ABOVE_SUBTITLE_SP = 38
        const val SUBTITLE_LINE_SP = 16
    }
}
