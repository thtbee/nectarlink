// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.content.Context
import android.hardware.display.DisplayManager
import android.os.Build
import android.util.DisplayMetrics
import android.view.Display
import android.view.WindowManager
import android.view.WindowMetrics
import androidx.annotation.RequiresApi
import kotlin.math.abs

/**
 * The size of the phone's own screen.
 *
 * Android tells an app the largest window it may have, which is the whole screen in most
 * cases. While one of the app's own windows is held to another shape, a service in the same
 * app can be told that window's shape instead: a 9:19.5 phone said 9:16 with no camera, and
 * the PC drew it so. When the shape isn't the panel's, the screen itself is asked
 * through a context that belongs to the display and to none of the app's windows.
 */
internal object PhoneDisplay {
    /** How far apart two shapes may be and still be one, for sizes rounded to whole pixels. */
    private const val SHAPE_TOLERANCE = 0.02f

    @Volatile private var displayWindows: Lazy<WindowManager?>? = null

    /** The screen's full size in pixels, as it's turned now. */
    fun size(context: Context): Pair<Int, Int> {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            return metrics(context).bounds.let { it.width() to it.height() }
        }
        val metrics = DisplayMetrics()
        @Suppress("DEPRECATION")
        context.getSystemService(WindowManager::class.java).defaultDisplay.getRealMetrics(metrics)
        return metrics.widthPixels to metrics.heightPixels
    }

    /** The whole screen as a window would have it: its size, and its insets with the camera's cutout. */
    @RequiresApi(Build.VERSION_CODES.R)
    fun metrics(context: Context): WindowMetrics {
        val told = context.getSystemService(WindowManager::class.java).maximumWindowMetrics
        val panel = context.getSystemService(DisplayManager::class.java)
            ?.getDisplay(Display.DEFAULT_DISPLAY)?.mode ?: return told
        val bounds = told.bounds
        if (sameShape(bounds.width(), bounds.height(), panel.physicalWidth, panel.physicalHeight)) return told
        // A size forced with `wm size` isn't the panel's shape either: then both say the same.
        return runCatching { windowsOfDisplay(context)?.maximumWindowMetrics }.getOrNull()
            ?.takeIf { it.bounds.width() > 0 && it.bounds.height() > 0 }
            ?: told
    }

    /** Whether two sizes have the same shape, whichever way each is turned. An unknown size is no reason to doubt the other. */
    internal fun sameShape(w1: Int, h1: Int, w2: Int, h2: Int): Boolean {
        if (minOf(w1, h1, w2, h2) <= 0) return true
        val first = minOf(w1, h1).toFloat() / maxOf(w1, h1)
        val second = minOf(w2, h2).toFloat() / maxOf(w2, h2)
        return abs(first - second) <= SHAPE_TOLERANCE * second
    }

    /** The display's own window manager, made once: it follows the display from then on. Null when Android gives none. */
    @RequiresApi(Build.VERSION_CODES.R)
    private fun windowsOfDisplay(context: Context): WindowManager? {
        val made = displayWindows ?: synchronized(this) {
            displayWindows ?: lazy { makeWindowsOfDisplay(context.applicationContext) }.also { displayWindows = it }
        }
        return made.value
    }

    @RequiresApi(Build.VERSION_CODES.R)
    private fun makeWindowsOfDisplay(app: Context): WindowManager? = runCatching {
        val display = app.getSystemService(DisplayManager::class.java).getDisplay(Display.DEFAULT_DISPLAY)
        app.createDisplayContext(display)
            .createWindowContext(WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY, null)
            .getSystemService(WindowManager::class.java)
    }.getOrNull()
}
