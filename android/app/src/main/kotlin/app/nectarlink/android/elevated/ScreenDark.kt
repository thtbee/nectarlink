// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

/**
 * How the helper turns the phone's own screen dark while the PC shows it
 * (InputServer's setDisplayPower), and in what order it tries.
 *
 * A mirror of the phone's screen needs that screen's display to keep drawing:
 * turning the whole display off froze the mirror on its last picture (#683),
 * so whatever darkens the screen for a mirror leaves the display on.
 *
 * 1. [Way.PANEL]: the panel's own power mode. The display keeps running.
 * 2. [Way.DISPLAY]: `requestDisplayPower`, Android 15 and newer, which turns
 *    the whole display off. Only while nothing shows the phone's screen: app
 *    windows on displays of their own keep running.
 * 3. [Way.BACKLIGHT]: the backlight node at 0, for a helper running as root.
 *    The display stays on, so a mirror keeps moving behind a black panel
 *    (#1314: ColorOS, where the panel path can't be used).
 * 4. [Way.DIM]: the screen brightness setting at 0, which some phones ignore
 *    (ColorOS 16) and Android 16 can leave dim but lit (#217).
 */
internal object ScreenDark {
    enum class Way {
        /** SurfaceControl's power mode for the built-in panels. */
        PANEL,

        /** `IDisplayManager.requestDisplayPower`: the built-in display off. */
        DISPLAY,

        /** The panel's backlight node at 0, as root. */
        BACKLIGHT,

        /** The screen brightness setting at 0. */
        DIM,
    }

    /** Android 15, where `requestDisplayPower` came in. */
    private const val ANDROID_15 = 35

    /**
     * Whether something shows the phone's own screen, so its display must keep
     * drawing. With nothing open on the helper, the screen is being mirrored or
     * is about to be: the app turns the screen off just before it opens the
     * helper's mirror, and a screen capture runs in the app, out of the
     * helper's sight. Only app windows alone, none of them a mirror of the
     * screen ([screenMirrors]), leave the screen unseen.
     */
    fun screenShown(windows: Int, screenMirrors: Int): Boolean = windows == 0 || screenMirrors > 0

    /**
     * The ways to try, in order, to turn the phone's screen dark on Android
     * [sdk], for a helper that runs as [root], while the screen is [shown] or not.
     */
    fun offWays(sdk: Int, root: Boolean, shown: Boolean): List<Way> = buildList {
        add(Way.PANEL)
        if (!shown && sdk >= ANDROID_15) add(Way.DISPLAY)
        if (root) add(Way.BACKLIGHT)
        add(Way.DIM)
    }

    /**
     * Whether the screen asked dark again stays dark the way it already is
     * ([way]): not a whole display off once the screen is [shown], which would
     * freeze its mirror, and not a dimmed screen, which is only the last resort
     * and is tried again from the top.
     */
    fun keeps(way: Way, shown: Boolean): Boolean = when (way) {
        Way.DISPLAY -> !shown
        Way.DIM -> false
        Way.PANEL, Way.BACKLIGHT -> true
    }

    /**
     * Whether a screen gone dark through [way] on Android [sdk] is watched and
     * darkened again: a panel on Android 16, which turns it back on by itself
     * ([PanelPower]), and the backlight on every release, which the phone's own
     * brightness (adaptive brightness, say) writes over.
     */
    fun watched(way: Way?, sdk: Int): Boolean = when (way) {
        Way.BACKLIGHT -> true
        Way.PANEL -> PanelPower.keepsOff(sdk)
        Way.DISPLAY, Way.DIM, null -> false
    }

    /**
     * What a check on a screen kept dark through [way] does ([PanelPower.check]
     * has the rest). A backlight is darkened again at every check, as reading
     * its node costs next to nothing and the phone may light it at any time,
     * and stays dark on a phone that can't say whether it's awake.
     */
    fun watch(way: Way, interactive: Boolean?, wasAwake: Boolean, now: Long, lastOff: Long): PanelPower.Step {
        val backlight = way == Way.BACKLIGHT
        val step = PanelPower.check(if (backlight) interactive ?: true else interactive, wasAwake, now, lastOff)
        return if (backlight && step == PanelPower.Step.WAIT) PanelPower.Step.TURN_OFF else step
    }

    /** What the helper's log says a way is. */
    fun label(way: Way): String = when (way) {
        Way.PANEL -> "setDisplayPowerMode"
        Way.DISPLAY -> "requestDisplayPower"
        Way.BACKLIGHT -> "the backlight"
        Way.DIM -> "brightness 0"
    }
}
