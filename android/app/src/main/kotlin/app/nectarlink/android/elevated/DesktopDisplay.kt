// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.annotation.SuppressLint

/**
 * Makes one of the helper's displays a desktop: apps on it open as windows. Asked of Android for
 * that display alone, so the phone's own screen and its settings stay as they are, and taken back
 * when the window closes.
 */
internal class DesktopDisplay(private val windows: Windows = AndroidWindows) {
    /** What this asks of Android's window manager. */
    interface Windows {
        /** How apps open on [display]; null when Android can't tell. */
        fun mode(display: Int): Int?
        fun setMode(display: Int, mode: Int)
    }

    /**
     * Has apps on [display] open as windows. Why not ([DesktopMode.NO_WINDOWS]) when Android
     * leaves them full screen: it answers that itself where it has no windows.
     */
    fun useWindows(display: Int): String? {
        val before = windows.mode(display)
        if (before != FREEFORM) {
            runCatching { windows.setMode(display, FREEFORM) }
                .onFailure { InputServer.diag("desktop: no windows on display $display: ${cause(it)}") }
        }
        val now = windows.mode(display)
        InputServer.diag("desktop: display $display opened apps in mode $before, now $now")
        return if (now == FREEFORM) null else DesktopMode.NO_WINDOWS
    }

    /**
     * Waits until something shows on the display ([shown], null when Android can't tell). Android
     * starts the desktop there itself. Why not ([DesktopMode.NO_HOME]) when nothing did in time;
     * null too once the window closed ([goesOn]), or when nobody can tell.
     */
    fun awaitHome(waitMs: Long = HOME_WAIT_MS, stepMs: Long = 250L, goesOn: () -> Boolean, shown: () -> Int?): String? {
        var left = waitMs
        while (goesOn()) {
            val count = shown() ?: return null
            if (count > 0) return null
            if (left <= 0) {
                InputServer.diag("desktop: nothing came up on its display")
                return DesktopMode.NO_HOME
            }
            Thread.sleep(stepMs)
            left -= stepMs
        }
        return null
    }

    /** Takes [useWindows] back: Android remembers it by the display's name. */
    fun forget(display: Int) {
        runCatching { windows.setMode(display, UNDEFINED) }
    }

    private fun cause(error: Throwable): Throwable = generateSequence(error) { it.cause }.last()

    companion object {
        /** WindowConfiguration.WINDOWING_MODE_UNDEFINED: as Android would have it. */
        internal const val UNDEFINED = 0
        /** WindowConfiguration.WINDOWING_MODE_FREEFORM. */
        internal const val FREEFORM = 5
        /** Under the 15 seconds a PC waits for the first picture, and the 10 a locked phone gets. */
        internal const val HOME_WAIT_MS = 8_000L
    }
}

/** Android's window manager, which lets the shell set this for a display. */
@SuppressLint("PrivateApi")
private object AndroidWindows : DesktopDisplay.Windows {
    private val service: Any? by lazy {
        runCatching {
            Class.forName("android.view.WindowManagerGlobal").getMethod("getWindowManagerService").invoke(null)
        }.getOrNull()
    }

    override fun mode(display: Int): Int? = runCatching {
        val manager = service ?: return@runCatching null
        manager.javaClass.getMethod("getWindowingMode", Int::class.javaPrimitiveType).invoke(manager, display) as Int
    }.getOrNull()

    override fun setMode(display: Int, mode: Int) {
        val manager = checkNotNull(service) { "no window manager" }
        manager.javaClass.getMethod("setWindowingMode", Int::class.javaPrimitiveType, Int::class.javaPrimitiveType)
            .invoke(manager, display, mode)
    }
}
