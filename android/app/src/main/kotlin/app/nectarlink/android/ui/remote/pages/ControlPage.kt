// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIcons

/** What the middle of a page is. */
internal enum class Surface(val saved: String) {
    TOUCHPAD("touchpad"),
    AIR_MOUSE("air_mouse"),
    LASER("laser"),
    SCREEN("screen"),
    NONE("none"),
}

/** The pages the app comes with, and the ready ones to add. What a page of each starts as is in [PageKinds]. */
internal enum class PageKind(
    val saved: String,
    @StringRes val title: Int,
    @DrawableRes val icon: Int,
    /** One of the four that are always there; the others are added, and can be deleted. */
    val standard: Boolean = false,
    /** What it's for, where it can be added. */
    @StringRes val about: Int = 0,
) {
    TOUCHPAD("touchpad", R.string.remote_mode_touchpad, NectarIcons.TouchApp, standard = true),
    AIR_MOUSE("air_mouse", R.string.remote_mode_air, NectarIcons.MouseCursorFilled, standard = true),
    SLIDES("slides", R.string.remote_mode_slides, NectarIcons.Window, standard = true),
    SCREEN("screen", R.string.remote_mode_screen, NectarIcons.Desktop, standard = true),
    VIDEO("video", R.string.pages_kind_video, NectarIcons.Movie, about = R.string.pages_kind_video_about),
    TV("tv", R.string.pages_kind_tv, NectarIcons.Tv, about = R.string.pages_kind_tv_about),
    DRAWING("drawing", R.string.pages_kind_drawing, NectarIcons.Brush, about = R.string.pages_kind_drawing_about),
    GAME("game", R.string.pages_kind_game, NectarIcons.Gamepad, about = R.string.pages_kind_game_about),
    EMPTY("empty", R.string.pages_kind_empty, NectarIcons.Touchpad, about = R.string.pages_kind_empty_about),
}

/** How a button is pressed. */
internal enum class Press(val saved: String) {
    ONCE("once"),

    /** Down for as long as the finger is. */
    HELD("held"),

    /** One tap puts it down, the next lets go. */
    STAYS("stays"),
}

/** How high a row is, in dp. [SLIM] is the mouse buttons' own height on the Touchpad page. */
internal enum class RowSize(val saved: String, val height: Int) {
    SLIM("slim", 46),
    NORMAL("normal", 48),
    BIG("big", 64),
    TALL("tall", 96),
}

/** A button on a page. [id] is its own on that page; [width] is 1 to 3; [name] is what someone called it. */
internal data class PageButton(
    val id: String,
    val act: Act,
    val width: Int = 1,
    val press: Press = Press.ONCE,
    val name: String? = null,
)

/** A row of buttons, left to right. */
internal data class ButtonRow(
    val buttons: List<PageButton>,
    val size: RowSize = RowSize.NORMAL,
    /** It shows only while the phone's keyboard is open. */
    val withKeyboard: Boolean = false,
) {
    /** How much of the row's room is taken, in narrow buttons. */
    val width: Int get() = buttons.sumOf { it.width }
}

/** What one finger on the pad moves. */
internal enum class Moves(val saved: String) {
    POINTER("pointer"),
    PAGE("page"),
    ARROWS("arrows"),
}

/** Where the scroll strip is. */
internal enum class Strip(val saved: String) {
    LEFT("left"),
    RIGHT("right"),
    HIDDEN("hidden"),
}

/** The phone's vibration as a button is pressed. */
internal enum class Buzz(val saved: String) {
    OFF("off"),
    LIGHT("light"),
    STRONG("strong"),
}

/** How the pad works, whichever surface it is. */
internal data class PadOptions(
    val moves: Moves = Moves.POINTER,
    /** Times the touchpad speed in Settings. */
    val speed: Float = 1f,
    val strip: Strip = Strip.RIGHT,
    /** The strip scrolls the other way round. */
    val stripFlipped: Boolean = false,
    /** The PC's screen zoom on the pad, where the PC has one. */
    val zoomButtons: Boolean = true,
    /** The pad sits below the buttons. */
    val below: Boolean = false,
) {
    companion object {
        val SPEEDS = 0.5f..2.5f
    }
}

/** What the phone's volume buttons do; null is the phone's own volume. */
internal data class VolumeActs(val up: Act? = null, val down: Act? = null)

/** The buttons of the PC's screen: the bar under the picture and both sides in full screen. */
internal data class ScreenButtons(
    val bar: ButtonRow,
    val left: ButtonRow,
    val right: ButtonRow,
    /** Standard buttons someone took out of the bar, by name: they wait in its ⋮. */
    val inMenu: List<String> = emptyList(),
    /** Whether there's a touchpad under the picture. */
    val touchpad: Boolean = true,
)

/** One page of Control PC. */
internal data class ControlPage(
    /** A standard page's is its kind's name; an added one gets its own. */
    val id: String,
    val kind: PageKind,
    /** What someone called it; its kind's name otherwise, in the app's language. */
    val name: String? = null,
    val surface: Surface = Surface.TOUCHPAD,
    val rows: List<ButtonRow> = emptyList(),
    val pad: PadOptions = PadOptions(),
    /** Only the gestures that differ from [PadGesture.standard]. */
    val gestures: Map<PadGesture, Act> = emptyMap(),
    val volume: VolumeActs = VolumeActs(),
    val buzz: Buzz = Buzz.OFF,
    val hidden: Boolean = false,
    /** Only on the Screen page. */
    val screen: ScreenButtons? = null,
) {
    fun does(gesture: PadGesture): Act = gestures[gesture] ?: gesture.standard

    /** With [act] for [gesture]; the gesture's own is not kept as a change. */
    fun with(gesture: PadGesture, act: Act): ControlPage =
        copy(gestures = if (act == gesture.standard) gestures - gesture else gestures + (gesture to act))
}

/** What opens when Control PC does. */
internal sealed interface OpensFirst {
    /** The page last used on that PC. */
    data object LastUsed : OpensFirst
    data class Page(val id: String) : OpensFirst
}

/** Every page of Control PC, in the order of its tabs: one list for every PC. */
internal data class ControlPages(
    val pages: List<ControlPage>,
    val first: OpensFirst = OpensFirst.LastUsed,
    /** PCs whose Screen buttons were set apart before pages came, and stay their own. */
    val screens: Map<String, ScreenButtons> = emptyMap(),
) {
    val shown: List<ControlPage> get() = pages.filter { !it.hidden }

    fun page(id: String?): ControlPage? = pages.firstOrNull { it.id == id }

    /** The pages as [pc] has them: with its own Screen buttons, if any. */
    fun on(pc: String): ControlPages {
        val own = screens[pc] ?: return this
        return copy(pages = pages.map { if (it.screen != null) it.copy(screen = own) else it })
    }

    /** These pages with [edited], which are [on] the PC [pc]: its own Screen buttons go back to it alone. */
    fun withPagesOf(pc: String, edited: List<ControlPage>): ControlPages {
        if (pc !in screens) return copy(pages = edited)
        val shared = pages.firstOrNull { it.screen != null }?.screen
        val own = edited.firstOrNull { it.screen != null }?.screen ?: return copy(pages = edited)
        return copy(
            pages = edited.map { if (it.screen != null) it.copy(screen = shared ?: own) else it },
            screens = screens + (pc to own),
        )
    }

    companion object {
        /** The most pages there can be. */
        const val MOST = 10
    }
}
