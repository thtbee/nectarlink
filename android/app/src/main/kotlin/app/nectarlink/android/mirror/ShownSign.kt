// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.content.Context
import android.content.res.Configuration
import android.graphics.PixelFormat
import android.graphics.drawable.GradientDrawable
import android.provider.Settings
import android.util.Log
import android.util.TypedValue
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import android.widget.TextView
import androidx.core.content.ContextCompat
import app.nectarlink.android.R

/**
 * Tells [ViewerTouches] of touches, for a window with [FLAGS]: Android tells it that there was
 * one somewhere else on the screen, and when. Not where, nor what it did.
 */
internal object TouchFeeler : View.OnTouchListener {
    const val FLAGS = WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
        WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL or
        WindowManager.LayoutParams.FLAG_WATCH_OUTSIDE_TOUCH

    @android.annotation.SuppressLint("ClickableViewAccessibility") // It only listens: the view gets its click as usual.
    override fun onTouch(view: View, event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_OUTSIDE || event.actionMasked == MotionEvent.ACTION_DOWN) ViewerTouches.felt(event.eventTime)
        return false
    }
}

/**
 * The sign on the shown phone itself, beside Android's own and the notification: a pill at the
 * top that says who sees the screen and stops it with a tap, and a thin line around the edge.
 * Only where the user lets NectarLink show over other apps; the question offers that.
 *
 * The line is four strips, not one window over everything: that would keep taps from apps that
 * refuse them under another window.
 */
internal class ShownSign(private val context: Context, private val name: String, private val onStop: () -> Unit) {
    private val windows = context.getSystemService(WindowManager::class.java)
    private val views = mutableListOf<View>()

    fun show() {
        if (!Settings.canDrawOverlays(context) || views.isNotEmpty()) return
        val night = context.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
        val back = ContextCompat.getColor(context, if (night) R.color.shown_sign_night else R.color.shown_sign)
        val text = ContextCompat.getColor(context, if (night) R.color.shown_sign_text_night else R.color.shown_sign_text)
        val line = dp(3f).toInt()
        val fill = WindowManager.LayoutParams.MATCH_PARENT
        for ((side, size) in listOf(
            Gravity.TOP to (fill to line),
            Gravity.BOTTOM to (fill to line),
            Gravity.LEFT to (line to fill),
            Gravity.RIGHT to (line to fill),
        )) {
            val strip = View(context).apply { setBackgroundColor(back) }
            val params = params(size.first, size.second, touchable = false).apply {
                gravity = side
                // As much as Android lets a touch through under another app's window.
                alpha = 0.8f
            }
            add(strip, params)
        }
        val pill = TextView(context).apply {
            this.text = context.getString(R.string.phone_screen_sign, name)
            contentDescription = context.getString(R.string.phone_screen_sign_stop, name)
            setTextColor(text)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
            maxLines = 1
            ellipsize = android.text.TextUtils.TruncateAt.MIDDLE
            maxWidth = dp(320f).toInt()
            minHeight = dp(40f).toInt()
            gravity = Gravity.CENTER
            setPadding(dp(16f).toInt(), 0, dp(16f).toInt(), 0)
            background = GradientDrawable().apply {
                cornerRadius = dp(20f)
                setColor(back)
            }
            setOnClickListener { onStop() }
            setOnTouchListener(TouchFeeler)
        }
        add(
            pill,
            params(WindowManager.LayoutParams.WRAP_CONTENT, WindowManager.LayoutParams.WRAP_CONTENT, touchable = true).apply {
                gravity = Gravity.TOP or Gravity.CENTER_HORIZONTAL
                y = dp(6f).toInt()
            },
        )
    }

    fun hide() {
        views.forEach { view -> runCatching { windows.removeViewImmediate(view) } }
        views.clear()
    }

    private fun add(view: View, params: WindowManager.LayoutParams) {
        runCatching { windows.addView(view, params) }
            .onSuccess { views += view }
            .onFailure { Log.w("PhoneScreen", "can't show the sign", it) }
    }

    private fun params(width: Int, height: Int, touchable: Boolean) = WindowManager.LayoutParams(
        width,
        height,
        WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
        if (touchable) TouchFeeler.FLAGS else WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE,
        PixelFormat.TRANSLUCENT,
    )

    private fun dp(value: Float): Float =
        TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, value, context.resources.displayMetrics)
}
