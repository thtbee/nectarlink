// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.annotation.SuppressLint
import android.graphics.Point

/**
 * The phone's own screen (display 0): its density and size as made, and what
 * they're forced to (null: not forced), as `wm density` and `wm size` say.
 */
internal data class PhoneScreen(
    val physicalDensity: Int,
    val overrideDensity: Int?,
    val physicalSize: Pair<Int, Int>,
    val overrideSize: Pair<Int, Int>?,
) {
    /** A way back to [before] from this screen: one of [Restore] per part that changed. */
    fun restoreTo(before: PhoneScreen): List<Restore> = buildList {
        if (overrideDensity != before.overrideDensity || physicalDensity != before.physicalDensity) {
            add(Restore.Density(before.overrideDensity))
        }
        if (overrideSize != before.overrideSize || physicalSize != before.physicalSize) {
            add(Restore.Size(before.overrideSize))
        }
    }

    /** What to put back on display 0. A null value takes the forced one off (`wm ... reset`). */
    sealed interface Restore {
        data class Density(val dpi: Int?) : Restore
        data class Size(val size: Pair<Int, Int>?) : Restore
    }

    companion object {
        /**
         * The window manager's numbers ([physicalDensity], its base density
         * [baseDensity], and the same for the size), or null when there's no
         * such display. A base equal to the physical one isn't forced, as
         * `wm` prints it.
         */
        fun of(
            physicalDensity: Int,
            baseDensity: Int,
            physicalSize: Pair<Int, Int>,
            baseSize: Pair<Int, Int>,
        ): PhoneScreen? {
            if (physicalDensity <= 0 || baseDensity <= 0) return null
            if (physicalSize.first <= 0 || physicalSize.second <= 0 || baseSize.first <= 0 || baseSize.second <= 0) return null
            return PhoneScreen(
                physicalDensity,
                baseDensity.takeIf { it != physicalDensity },
                physicalSize,
                baseSize.takeIf { it != physicalSize },
            )
        }

        /**
         * The screen from what `wm density` and `wm size` print
         * (`Physical density: 420`, `Override density: 480`, `Physical size:
         * 1080x2340`, `Override size: 900x1950`), or null if either has no
         * physical line.
         */
        fun parse(densityOutput: String, sizeOutput: String): PhoneScreen? {
            val physicalDensity = value(densityOutput, "Physical density:")?.toIntOrNull() ?: return null
            val physicalSize = value(sizeOutput, "Physical size:")?.let(::size) ?: return null
            return PhoneScreen(
                physicalDensity,
                value(densityOutput, "Override density:")?.toIntOrNull(),
                physicalSize,
                value(sizeOutput, "Override size:")?.let(::size),
            )
        }

        private fun value(output: String, label: String): String? =
            output.lineSequence().map { it.trim() }.firstOrNull { it.startsWith(label) }?.removePrefix(label)?.trim()

        private fun size(text: String): Pair<Int, Int>? {
            val parts = text.split('x')
            if (parts.size != 2) return null
            val w = parts[0].trim().toIntOrNull() ?: return null
            val h = parts[1].trim().toIntOrNull() ?: return null
            return (w to h).takeIf { w > 0 && h > 0 }
        }
    }
}

/**
 * Forcing an app window's density, with the phone's own screen watched (#1421).
 *
 * An app window's display takes the PC's zoom as a forced density, and loses
 * it when the window closes. On stock Android that only reaches the display
 * named (WindowManagerShellCommand and IWindowManager take a display ID from
 * Android 10 on). On an LG G8X on Android 12 the phone's own screen changed
 * size every time a window closed instead, which the owner never asked for
 * and which outlives the window and a restart.
 *
 * So every change is checked: the phone's screen is read just before it and
 * again just after (and once more a moment later, in case the ROM applies it
 * late). If the phone's screen changed, it's put back exactly as it was, and
 * this helper forces no density again for as long as it runs: a window then
 * takes the PC's zoom by resizing its display only, which reaches the app a
 * little later. A phone whose screen can't be read gets no density forced.
 */
internal class WindowDensity(private val backend: Backend) {
    /** The window manager, as far as this needs it. */
    interface Backend {
        /** Display 0 now, or null if it can't be read. */
        fun phoneScreen(): PhoneScreen?

        /** The density [display] is drawn at now (forced or not), or null if it can't be read. */
        fun densityOf(display: Int): Int?

        /** Forces [display]'s density to [dpi], or takes the forced one off (null). Whether it went through. */
        fun setDensity(display: Int, dpi: Int?): Boolean

        /** Forces [display]'s size, or takes the forced one off (null). Whether it went through. */
        fun setSize(display: Int, size: Pair<Int, Int>?): Boolean

        /** Waits for a ROM that applies a change late. */
        fun settle()

        fun log(message: String)
    }

    /** Set once a change reached the phone's own screen, or it couldn't be read: no more forcing. */
    @Volatile var stopped = false
        private set

    /** The density [display] is drawn at now, or null if it can't be read. */
    fun densityOf(display: Int): Int? = if (display > 0) backend.densityOf(display) else null

    /**
     * Forces [display]'s density to [dpi] (null: takes it off), unless that's
     * stopped. Whether it was applied with the phone's own screen left as it
     * was. One change at a time, for every window, so one window's check
     * can't take another's change for the phone's.
     */
    @Synchronized
    fun force(display: Int, dpi: Int?): Boolean {
        if (stopped || display <= 0) return false
        val before = backend.phoneScreen()
        if (before == null) {
            stop("the phone's own screen can't be read; app windows take the zoom by resizing only")
            return false
        }
        val applied = backend.setDensity(display, dpi)
        var after = backend.phoneScreen()
        if (after == before) {
            backend.settle()
            after = backend.phoneScreen()
        }
        if (after == before) return applied
        // Unreadable now counts as changed: putting back what it was is harmless either way.
        val restored = putBack(before, after)
        stop(
            "forcing display $display's density to ${dpi ?: "reset"} changed the phone's own screen " +
                "(${describe(before)} to ${describe(after)}); " +
                (if (restored) "put back" else "couldn't put it all back") +
                ", and app windows take the zoom by resizing only from now on",
        )
        return false
    }

    private fun putBack(before: PhoneScreen, after: PhoneScreen?): Boolean {
        val steps = after?.restoreTo(before)
            ?: listOf(PhoneScreen.Restore.Density(before.overrideDensity), PhoneScreen.Restore.Size(before.overrideSize))
        steps.forEach { step ->
            when (step) {
                is PhoneScreen.Restore.Density -> backend.setDensity(DEFAULT_DISPLAY, step.dpi)
                is PhoneScreen.Restore.Size -> backend.setSize(DEFAULT_DISPLAY, step.size)
            }
        }
        return backend.phoneScreen() == before
    }

    private fun stop(reason: String) {
        if (stopped) return
        stopped = true
        backend.log(reason)
    }

    private fun describe(screen: PhoneScreen?): String = screen?.let {
        val size = it.overrideSize ?: it.physicalSize
        "${it.overrideDensity ?: it.physicalDensity} dpi ${size.first}x${size.second}"
    } ?: "unreadable"

    companion object {
        private const val DEFAULT_DISPLAY = 0

        /** The one for this helper's life. */
        val shared: WindowDensity by lazy { WindowDensity(WindowManagerDensity) }
    }
}

/**
 * [WindowDensity.Backend] on the window manager: IWindowManager's calls with
 * the display ID (what `wm` itself calls), or `wm` where those can't be
 * reached.
 */
@SuppressLint("PrivateApi", "DiscouragedPrivateApi")
internal object WindowManagerDensity : WindowDensity.Backend {
    /** UserHandle.USER_CURRENT, as `wm density` passes it. */
    private const val USER_CURRENT = -2
    private const val SETTLE_MS = 300L
    private val INT: Class<Int> = Integer.TYPE

    private val service: Any? by lazy {
        runCatching {
            Class.forName("android.view.WindowManagerGlobal").getMethod("getWindowManagerService").invoke(null)
        }.onFailure { System.err.println("no window manager: $it") }.getOrNull()
    }

    private fun call(name: String, types: List<Class<*>>, vararg args: Any): Result<Any?> = runCatching {
        val wm = service ?: error("no window manager")
        wm.javaClass.getMethod(name, *types.toTypedArray()).invoke(wm, *args)
    }

    override fun phoneScreen(): PhoneScreen? = runCatching {
        val physical = Point()
        val base = Point()
        val physicalDensity = call("getInitialDisplayDensity", listOf(INT), 0).getOrThrow() as Int
        val baseDensity = call("getBaseDisplayDensity", listOf(INT), 0).getOrThrow() as Int
        call("getInitialDisplaySize", listOf(INT, Point::class.java), 0, physical).getOrThrow()
        call("getBaseDisplaySize", listOf(INT, Point::class.java), 0, base).getOrThrow()
        PhoneScreen.of(physicalDensity, baseDensity, physical.x to physical.y, base.x to base.y)
    }.getOrNull() ?: runCatching {
        PhoneScreen.parse(shell("wm", "density").second, shell("wm", "size").second)
    }.getOrNull()

    override fun densityOf(display: Int): Int? =
        (call("getBaseDisplayDensity", listOf(INT), display).getOrNull() as? Int)?.takeIf { it > 0 }

    override fun setDensity(display: Int, dpi: Int?): Boolean {
        val direct = if (dpi != null) {
            call("setForcedDisplayDensityForUser", listOf(INT, INT, INT), display, dpi, USER_CURRENT)
        } else {
            call("clearForcedDisplayDensityForUser", listOf(INT, INT), display, USER_CURRENT)
        }
        if (direct.isSuccess) return true
        System.err.println("can't set the density of display $display directly: ${direct.exceptionOrNull()}")
        return wm("density", dpi?.toString() ?: "reset", display)
    }

    override fun setSize(display: Int, size: Pair<Int, Int>?): Boolean {
        val direct = if (size != null) {
            call("setForcedDisplaySize", listOf(INT, INT, INT), display, size.first, size.second)
        } else {
            call("clearForcedDisplaySize", listOf(INT), display)
        }
        if (direct.isSuccess) return true
        System.err.println("can't set the size of display $display directly: ${direct.exceptionOrNull()}")
        return wm("size", size?.let { "${it.first}x${it.second}" } ?: "reset", display)
    }

    override fun settle() {
        try {
            Thread.sleep(SETTLE_MS)
        } catch (_: InterruptedException) {
            Thread.currentThread().interrupt()
        }
    }

    override fun log(message: String) = System.err.println(message)

    /** `wm <what> <value>`, with `-d` only for a display other than the phone's own. */
    private fun wm(what: String, value: String, display: Int): Boolean {
        val command = arrayOf("wm", what, value) + if (display != 0) arrayOf("-d", display.toString()) else emptyArray()
        return runCatching { shell(*command).first == 0 }
            .onFailure { System.err.println("can't run wm $what for display $display: $it") }
            .getOrDefault(false)
    }

    private fun shell(vararg command: String): Pair<Int, String> {
        val process = Runtime.getRuntime().exec(command)
        val said = process.inputStream.bufferedReader().readText()
        process.errorStream.bufferedReader().readText()
        return process.waitFor() to said
    }
}
