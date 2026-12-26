// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.annotation.SuppressLint
import android.graphics.Rect

/**
 * Puts an app window's app back to full screen when something on the phone (an
 * LSPosed module, a phone maker's small windows) shrank it into a small window
 * on the display NectarLink made for it (#1624). At most once per start, whether
 * it worked or not, so it never fights over the window with whatever shrank it.
 */
internal class BackToFullScreen(private val restore: (Any) -> Boolean = { fillDisplay(it) }) {
    /** A task on the window's display: [task] is Android's own `TaskInfo`. */
    class Shown(val task: Any, val windowingMode: Int)

    private var tried = false

    /** Whether one of the [visible] tasks was shrunk and is asked to fill the display; asked every second or so. */
    fun check(visible: List<Shown>): Boolean {
        if (tried) return false
        val shrunk = visible.firstOrNull { isSmallWindow(it.windowingMode) } ?: return false
        tried = true
        return restore(shrunk.task)
    }

    companion object {
        // WindowConfiguration.WINDOWING_MODE_*.
        private const val UNDEFINED = 0
        private const val FULLSCREEN = 1
        private const val PINNED = 2

        /**
         * Whether [mode] is a small window: freeform, multi-window or a phone maker's own
         * mode. Picture-in-picture is the app's own choice and stays.
         */
        fun isSmallWindow(mode: Int): Boolean = mode != UNDEFINED && mode != FULLSCREEN && mode != PINNED

        /** The windowing mode Android says [task] (a `TaskInfo`) has; full screen when it can't be read. */
        @SuppressLint("PrivateApi", "DiscouragedPrivateApi")
        fun windowingMode(task: Any): Int = runCatching {
            val configuration = task.javaClass.getField("configuration").get(task)!!
            val window = configuration.javaClass.getField("windowConfiguration").get(configuration)!!
            window.javaClass.getMethod("getWindowingMode").invoke(window) as Int
        }.getOrDefault(FULLSCREEN)

        /**
         * Asks the window manager to show [task] full screen with no bounds of its own, as
         * Android's own "full screen" button on a small window does. The shell may
         * (MANAGE_ACTIVITY_TASKS).
         */
        @SuppressLint("PrivateApi", "DiscouragedPrivateApi", "BlockedPrivateApi")
        private fun fillDisplay(task: Any): Boolean = runCatching {
            val token = task.javaClass.getField("token").get(task)!!
            val tokenType = Class.forName("android.window.WindowContainerToken")
            val changesType = Class.forName("android.window.WindowContainerTransaction")
            val changes = changesType.getConstructor().newInstance()
            changesType.getMethod("setWindowingMode", tokenType, Int::class.javaPrimitiveType).invoke(changes, token, FULLSCREEN)
            changesType.getMethod("setBounds", tokenType, Rect::class.java).invoke(changes, token, Rect())
            val organizerType = Class.forName("android.window.WindowOrganizer")
            organizerType.getMethod("applyTransaction", changesType).invoke(organizerType.getConstructor().newInstance(), changes)
        }.onFailure { InputServer.diag("app window: can't put the app back to full screen: ${it.cause ?: it}") }.isSuccess
    }
}
