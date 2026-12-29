// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIcons

/** The parts of the picker's list. */
internal enum class ActionGroup(@StringRes val title: Int) {
    WINDOWS(R.string.pages_group_windows),
    EDITING(R.string.pages_group_editing),
    MEDIA(R.string.settings_section_sound),
    MOUSE(R.string.pc_mirror_mode_mouse),
    KEYS(R.string.pages_group_keys),
    SLIDES(R.string.remote_mode_slides),
    PHONE(R.string.pages_group_phone),
}

/** What an action comes down to. */
internal sealed interface Does {
    /** Keys with the Mac's own for the same thing, in the wire's words: its Command is `ctrl`. */
    data class Keys(val chord: Chord, val onMac: Chord = chord, val onLinux: Chord = chord) : Does

    /** A shortcut the PC knows by [name] and presses itself; [shown] says which keys those are. */
    data class Shortcut(val name: String, val shown: Chord, val shownOnMac: Chord = shown) : Does

    /** `left`, `right` or `middle`. */
    data class MouseButton(val button: String) : Does

    /** Turns the wheel; down is positive. */
    data class Wheel(val notches: Float) : Does
    data class Slide(val action: String) : Does

    /** A step of the PC's volume up or down, or mute with 0. */
    data class Volume(val step: Int) : Does

    /** `media_play_pause`, `media_next` or `media_previous`. */
    data class Media(val key: String) : Does

    /** Ctrl and the like: waits for the next key. */
    data class Waits(val mod: Mod) : Does

    /** Something on this phone. */
    data class OnPhone(val what: PhoneAction) : Does
}

internal enum class PhoneAction { KEYBOARD, DICTATE, KEEP_AIMING, TOUCH_OR_MOUSE, MONITOR, QUALITY, SEND_CLIPBOARD, NEXT_PAGE, PREVIOUS_PAGE, NOTHING }

/** How an action's button looks: the mouse's and the slides' stand out, a key is a key. */
internal enum class ButtonLook { KEY, TONAL, OUTLINED, PRIMARY }

/** One thing a button can do. [id] is what a saved page calls it: never rename one. */
internal class Action(
    val id: String,
    val group: ActionGroup,
    @StringRes val title: Int,
    val does: Does,
    /** What fits on a button, where [title] is long. */
    @StringRes val short: Int = title,
    /** What a Mac calls it. */
    @StringRes val titleOnMac: Int = title,
    @StringRes val shortOnMac: Int = if (titleOnMac == title) short else titleOnMac,
    /** Other words people look for it by. */
    @StringRes val words: Int = 0,
    @DrawableRes val icon: Int = 0,
    /** The icon says it all: arrows, Backspace. */
    val iconOnly: Boolean = false,
    /** The touchpad gesture that does it on a PC that knows gestures. */
    val gesture: String? = null,
    /** Done by [gesture] from a button too, not only from the pad. */
    val gestureFromButton: Boolean = false,
    /** The same on Linux only, where each desktop has its own keys for it and the PC knows them; not one with only `wtype`. */
    val gestureOnLinux: Boolean = false,
    /** Goes on while it's held down. */
    val repeats: Boolean = false,
    val look: ButtonLook = ButtonLook.KEY,
    /** The room its word takes beside others in a row; 1 is a narrow button's. */
    val fit: Float = 1f,
    val onMac: Boolean = true,
    /** Only a PC that offers `input.hold` knows it. */
    val newer: Boolean = false,
    /** Where it makes sense; everywhere when null. */
    val only: Surface? = null,
)

/** Everything a button, a gesture or a volume button can do by name. */
internal object Actions {
    val all: List<Action> = windows() + editing() + media() + mouse() + keys() + slides() + phone()

    private val byId = all.associateBy { it.id }

    fun of(id: String): Action? = byId[id]

    fun of(act: Act): Action? = (act as? Act.Named)?.let { byId[it.id] }

    /** What the picker offers first. */
    val common: List<Action> = listOf("refresh", "full_screen", "screenshot", "switch_window", "close_window", "save", "play", "lock")
        .map { byId.getValue(it) }

    private fun keys(chord: String, mac: String = chord, linux: String = chord) =
        Does.Keys(Chord.of(chord), Chord.of(mac), Chord.of(linux))

    private fun shortcut(name: String, shown: String, mac: String = shown) = Does.Shortcut(name, Chord.of(shown), Chord.of(mac))

    private fun windows(): List<Action> {
        val group = ActionGroup.WINDOWS
        return listOf(
            Action("refresh", group, R.string.action_refresh, keys("f5", "ctrl+r"), words = R.string.pages_words_refresh, icon = NectarIcons.Refresh),
            Action("full_screen", group, R.string.pc_mirror_fullscreen, keys("f11", "ctrl+win+f"), icon = NectarIcons.Fullscreen),
            Action("close_window", group, R.string.pages_do_close_window, keys("alt+f4", "ctrl+w"), short = R.string.watch_close, words = R.string.pages_words_close, icon = NectarIcons.Close),
            Action("switch_window", group, R.string.deck_default_switch_window, keys("alt+tab", "ctrl+tab"), icon = NectarIcons.Window),
            Action("close_tab", group, R.string.pages_do_close_tab, keys("ctrl+w")),
            Action("new_tab", group, R.string.pages_do_new_tab, keys("ctrl+t")),
            Action("reopen_tab", group, R.string.pages_do_reopen_tab, keys("ctrl+shift+t"), short = R.string.pages_short_reopen),
            Action("back", group, R.string.action_back, keys("alt+left", "ctrl+left"), words = R.string.pages_words_back),
            Action("forward", group, R.string.pages_do_forward, keys("alt+right", "ctrl+right"), words = R.string.pages_words_back),
            Action(
                "task_view", group, R.string.pc_mirror_task_view, shortcut("task_view", "win+tab", "win+up"),
                titleOnMac = R.string.pages_mac_mission_control, icon = NectarIcons.TaskView, gesture = "task_view",
            ),
            Action("show_desktop", group, R.string.deck_default_show_desktop, keys("win+d", "f11"), icon = NectarIcons.Desktop, gesture = "show_desktop"),
            Action("search", group, R.string.pages_do_search, keys("win+s", "ctrl+space"), short = R.string.pages_search, icon = NectarIcons.Search, gesture = "search", gestureOnLinux = true),
            Action("notifications", group, R.string.settings_notifications, keys("win+n"), onMac = false, gesture = "notifications", gestureOnLinux = true),
            Action("desktop_next", group, R.string.pages_do_desktop_next, keys("ctrl+win+right", "win+right"), gesture = "desktop_next", gestureOnLinux = true),
            Action("desktop_previous", group, R.string.pages_do_desktop_previous, keys("ctrl+win+left", "win+left"), gesture = "desktop_previous", gestureOnLinux = true),
            Action("app_next", group, R.string.pages_do_app_next, keys("alt+tab", "ctrl+tab"), short = R.string.pages_short_app_next, gesture = "switcher_next"),
            Action("app_previous", group, R.string.pages_do_app_previous, keys("alt+shift+tab", "ctrl+shift+tab"), short = R.string.pages_short_app_previous, gesture = "switcher_previous"),
            Action("lock", group, R.string.deck_default_lock_pc, shortcut("lock", "win+l", "ctrl+win+q"), short = R.string.widget_power_lock, words = R.string.pages_words_lock, icon = NectarIcons.Lock),
        )
    }

    private fun editing(): List<Action> {
        val group = ActionGroup.EDITING
        return listOf(
            Action("screenshot", group, R.string.deck_default_screenshot, keys("win+shift+s", "ctrl+shift+4", linux = "print_screen"), words = R.string.pages_words_screenshot, icon = NectarIcons.Camera),
            Action("copy", group, R.string.remote_key_copy, shortcut("copy", "ctrl+c"), icon = NectarIcons.Copy),
            Action("paste", group, R.string.remote_key_paste, shortcut("paste", "ctrl+v"), icon = NectarIcons.Clipboard),
            Action("cut", group, R.string.pages_do_cut, shortcut("cut", "ctrl+x")),
            Action("undo", group, R.string.remote_key_undo, shortcut("undo", "ctrl+z"), icon = NectarIcons.Undo),
            Action("redo", group, R.string.home_redo, keys("ctrl+y", "ctrl+shift+z"), icon = NectarIcons.Redo),
            Action("save", group, R.string.chat_save, keys("ctrl+s"), icon = NectarIcons.Save),
            Action("find", group, R.string.pages_do_find, keys("ctrl+f")),
            Action("select_all", group, R.string.pages_do_select_all, shortcut("select_all", "ctrl+a")),
        )
    }

    private fun media(): List<Action> {
        val group = ActionGroup.MEDIA
        return listOf(
            Action("play", group, R.string.deck_default_play_pause, Does.Media("media_play_pause"), short = R.string.media_play, icon = NectarIcons.Play),
            Action("previous_track", group, R.string.pages_do_previous_track, Does.Media("media_previous"), icon = NectarIcons.SkipPrevious),
            Action("next_track", group, R.string.pages_do_next_track, Does.Media("media_next"), icon = NectarIcons.SkipNext),
            Action("volume_down", group, R.string.deck_default_volume_down, Does.Volume(-1), icon = NectarIcons.VolumeDown, repeats = true),
            Action("volume_up", group, R.string.deck_default_volume_up, Does.Volume(+1), icon = NectarIcons.Speaker, repeats = true),
            Action("mute", group, R.string.deck_default_volume_mute, Does.Volume(0), short = R.string.pc_audio_mute, icon = NectarIcons.SoundOff),
        )
    }

    private fun mouse(): List<Action> {
        val group = ActionGroup.MOUSE
        return listOf(
            Action(
                LEFT_CLICK, group, R.string.pc_mirror_left_click, Does.MouseButton("left"),
                short = R.string.remote_left_click, icon = NectarIcons.LeftClick, look = ButtonLook.TONAL, fit = 0.88f,
            ),
            Action(
                "middle_click", group, R.string.pages_do_middle_click, Does.MouseButton("middle"),
                short = R.string.remote_middle_click, look = ButtonLook.OUTLINED, fit = 1.04f,
            ),
            Action(
                "right_click", group, R.string.pc_mirror_right_click, Does.MouseButton("right"),
                short = R.string.remote_right_click, icon = NectarIcons.RightClick, look = ButtonLook.TONAL, fit = 0.94f,
            ),
            Action("scroll_up", group, R.string.remote_scroll_up, Does.Wheel(-WHEEL_STEP), repeats = true),
            Action("scroll_down", group, R.string.remote_scroll_down, Does.Wheel(WHEEL_STEP), repeats = true),
            // Ctrl with the wheel on a PC that knows gestures, and Ctrl+= otherwise.
            Action("zoom_in", group, R.string.remote_zoom_in, keys("ctrl+="), icon = NectarIcons.ZoomIn, gesture = "zoom_in", gestureFromButton = true, repeats = true),
            Action("zoom_out", group, R.string.remote_zoom_out, keys("ctrl+-"), icon = NectarIcons.ZoomOut, gesture = "zoom_out", gestureFromButton = true, repeats = true),
        )
    }

    private fun keys(): List<Action> {
        val group = ActionGroup.KEYS
        return listOf(
            Action("ctrl", group, R.string.remote_key_ctrl, Does.Waits(Mod.CTRL), titleOnMac = R.string.pages_mac_command, shortOnMac = R.string.pages_mac_command_short),
            Action("alt", group, R.string.remote_key_alt, Does.Waits(Mod.ALT), titleOnMac = R.string.pages_mac_option),
            Action("shift", group, R.string.remote_key_shift, Does.Waits(Mod.SHIFT)),
            Action("win", group, R.string.remote_key_win, Does.Waits(Mod.WIN), titleOnMac = R.string.pages_mac_control),
            Action("escape", group, R.string.remote_key_esc_desc, keys("escape"), short = R.string.remote_key_esc),
            Action("tab", group, R.string.remote_key_tab, keys("tab")),
            Action("enter", group, R.string.pc_mirror_enter, keys("enter")),
            Action("space", group, R.string.pages_key_space, keys("space")),
            Action("backspace", group, R.string.pc_mirror_backspace, keys("backspace"), icon = NectarIcons.Backspace, iconOnly = true, repeats = true),
            Action("delete", group, R.string.remote_key_del_desc, keys("delete"), short = R.string.remote_key_del, repeats = true),
            Action("left", group, R.string.remote_key_left_desc, keys("left"), icon = NectarIcons.ArrowLeft, iconOnly = true, repeats = true),
            Action("up", group, R.string.remote_key_up_desc, keys("up"), icon = NectarIcons.ArrowUp, iconOnly = true, repeats = true),
            Action("down", group, R.string.remote_key_down_desc, keys("down"), icon = NectarIcons.ArrowDown, iconOnly = true, repeats = true),
            Action("right", group, R.string.remote_key_right_desc, keys("right"), icon = NectarIcons.ArrowRight, iconOnly = true, repeats = true),
            Action("home", group, R.string.remote_key_home, keys("home")),
            Action("end", group, R.string.remote_key_end, keys("end")),
            Action("page_up", group, R.string.pages_key_page_up, keys("page_up"), short = R.string.pages_key_page_up_short, repeats = true),
            Action("page_down", group, R.string.pages_key_page_down, keys("page_down"), short = R.string.pages_key_page_down_short, repeats = true),
            Action("print_screen", group, R.string.pages_key_print_screen, keys("print_screen"), short = R.string.pages_key_print_screen_short, words = R.string.pages_words_screenshot, newer = true),
            Action("insert", group, R.string.pages_key_insert, keys("insert"), short = R.string.pages_key_insert_short, newer = true),
        )
    }

    private fun slides(): List<Action> {
        val group = ActionGroup.SLIDES
        return listOf(
            Action("slide_next", group, R.string.remote_slide_next, Does.Slide("next"), look = ButtonLook.PRIMARY),
            Action("slide_previous", group, R.string.pages_do_slide_previous, Does.Slide("previous"), short = R.string.remote_slide_prev, look = ButtonLook.TONAL),
            Action("slide_start", group, R.string.remote_slide_start, Does.Slide("start"), look = ButtonLook.OUTLINED, fit = 0.98f),
            Action("slide_stop", group, R.string.remote_slide_stop, Does.Slide("stop"), look = ButtonLook.OUTLINED, fit = 0.88f),
            Action("slide_black", group, R.string.remote_slide_black, Does.Slide("black"), look = ButtonLook.OUTLINED, fit = 1.22f),
        )
    }

    private fun phone(): List<Action> {
        val group = ActionGroup.PHONE
        fun on(what: PhoneAction) = Does.OnPhone(what)
        return listOf(
            Action("keyboard", group, R.string.remote_keyboard, on(PhoneAction.KEYBOARD), icon = NectarIcons.Keyboard, look = ButtonLook.PRIMARY, fit = 1.26f),
            Action("dictate", group, R.string.remote_dictate, on(PhoneAction.DICTATE), icon = NectarIcons.Mic, look = ButtonLook.OUTLINED),
            Action("keep_aiming", group, R.string.remote_air_keep_aiming, on(PhoneAction.KEEP_AIMING), look = ButtonLook.OUTLINED, only = Surface.AIR_MOUSE),
            Action("touch_or_mouse", group, R.string.screen_controls_input_mode, on(PhoneAction.TOUCH_OR_MOUSE), icon = NectarIcons.TouchApp, only = Surface.SCREEN),
            Action("monitor", group, R.string.screen_controls_monitor, on(PhoneAction.MONITOR), icon = NectarIcons.Desktop, only = Surface.SCREEN),
            Action("quality", group, R.string.screen_controls_quality, on(PhoneAction.QUALITY), icon = NectarIcons.Tune, only = Surface.SCREEN),
            Action("send_clipboard", group, R.string.action_send_clipboard, on(PhoneAction.SEND_CLIPBOARD), icon = NectarIcons.Send, only = Surface.SCREEN),
            Action("next_page", group, R.string.pages_do_next_page, on(PhoneAction.NEXT_PAGE)),
            Action("previous_page", group, R.string.pages_do_previous_page, on(PhoneAction.PREVIOUS_PAGE)),
            Action(NOTHING, group, R.string.pages_do_nothing, on(PhoneAction.NOTHING)),
        )
    }

    const val LEFT_CLICK = "left_click"
    const val NOTHING = "nothing"

    /** Notches a scroll button turns the wheel by. */
    private const val WHEEL_STEP = 3f
}
