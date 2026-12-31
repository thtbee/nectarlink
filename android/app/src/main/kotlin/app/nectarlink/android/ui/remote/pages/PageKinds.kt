// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import app.nectarlink.android.R

/** What each kind of page starts as, and goes back to. */
internal object PageKinds {
    /** The four pages everyone starts with: Control PC as it was before pages. */
    fun standard(): ControlPages = ControlPages(PageKind.entries.filter { it.standard }.map { fresh(it) })

    /** A page of [kind] as it comes. [named] gives a ready page's keys their names, in the app's language. */
    fun fresh(kind: PageKind, id: String = kind.saved, named: (Int) -> String? = { null }): ControlPage = when (kind) {
        PageKind.TOUCHPAD -> ControlPage(
            id, kind,
            rows = listOf(
                row("left_click", "middle_click", "right_click", "keyboard", size = RowSize.SLIM),
                row("dictate"),
                row("ctrl", "alt", "shift", "win"),
                row("escape", "tab", "left", "up", "down", "right"),
                row("home", "end", "delete", "copy", "paste", withKeyboard = true),
            ),
        )
        PageKind.AIR_MOUSE -> ControlPage(
            id, kind, surface = Surface.AIR_MOUSE,
            rows = listOf(row("keep_aiming"), row("left_click", "right_click"), row("dictate")),
        )
        PageKind.SLIDES -> ControlPage(
            id, kind, surface = Surface.LASER,
            rows = listOf(
                row("slide_next", size = RowSize.TALL),
                row("slide_previous", size = RowSize.BIG),
                row("slide_start", "slide_stop", "slide_black"),
            ),
            pad = PadOptions(below = true),
            volume = VolumeActs(up = Act.Named("slide_previous"), down = Act.Named("slide_next")),
        )
        PageKind.SCREEN -> ControlPage(id, kind, surface = Surface.SCREEN, screen = screen())
        PageKind.VIDEO -> ControlPage(
            id, kind,
            rows = listOf(
                ids(
                    button(key("j"), name = named(R.string.pages_video_back)),
                    button(key("k"), name = named(R.string.pages_video_stop)),
                    button(key("l"), name = named(R.string.pages_video_play)),
                ),
                ids(
                    button("left"), button("right"),
                    button(key("i"), name = named(R.string.pages_video_in)),
                    button(key("o"), name = named(R.string.pages_video_out)),
                ),
                ids(button("shift", press = Press.STAYS), button("undo"), button("redo"), button("delete")),
            ),
        )
        PageKind.TV -> ControlPage(
            id, kind,
            rows = listOf(
                ids(button("escape", name = named(R.string.action_back)), button(key("f"), name = named(R.string.pc_mirror_fullscreen))),
                row("volume_down", "mute", "volume_up"),
                row("previous_track", "play", "next_track"),
            ),
            pad = PadOptions(moves = Moves.ARROWS, strip = Strip.HIDDEN, zoomButtons = false),
            gestures = mapOf(PadGesture.TAP to Act.Named("enter"), PadGesture.TAP_2 to Act.Named("escape")),
        )
        PageKind.DRAWING -> ControlPage(
            id, kind,
            rows = listOf(
                ids(*listOf("ctrl", "shift", "alt", "space").map { button(it, press = Press.HELD) }.toTypedArray(), size = RowSize.TALL),
                ids(
                    button(key("["), name = named(R.string.pages_drawing_smaller)),
                    button(key("]"), name = named(R.string.pages_drawing_bigger)),
                    button("undo"), button("redo"),
                ),
            ),
        )
        PageKind.GAME -> ControlPage(
            id, kind, surface = Surface.NONE,
            rows = listOf(
                ids(button("escape"), button("up", press = Press.HELD), button("enter"), size = RowSize.TALL),
                ids(*listOf("left", "down", "right").map { button(it, press = Press.HELD) }.toTypedArray(), size = RowSize.TALL),
                ids(
                    button(key("z"), press = Press.HELD), button(key("x"), press = Press.HELD),
                    button("shift", press = Press.HELD), button("space", press = Press.HELD),
                    size = RowSize.TALL,
                ),
            ),
        )
        PageKind.EMPTY -> ControlPage(id, kind, rows = listOf(row("left_click", "right_click")))
    }

    /** The PC's screen as it comes: what the full-screen sides have, in a bar under the picture. */
    fun screen(): ScreenButtons = ScreenButtons(
        bar = row(*STANDARD_BAR.toTypedArray()),
        left = row("touch_or_mouse", "left_click", "right_click", "keyboard", "escape", "copy", "paste"),
        right = row("task_view", "switch_window", "undo", "quality", "monitor"),
    )

    /** What the bar under the picture has, by name: one that's taken out waits in its ⋮. */
    val STANDARD_BAR: List<String> = listOf(
        "right_click", "keyboard", "escape", "copy", "paste", "task_view", "switch_window", "undo", "quality",
        "monitor", "send_clipboard",
    )

    /** What both sides have in full screen, by name, as the ⋮ there lists what's gone. */
    val STANDARD_SIDES: List<String> = listOf(
        "touch_or_mouse", "left_click", "right_click", "task_view", "keyboard", "escape", "copy", "paste", "switch_window",
        "undo", "monitor", "quality",
    )

    /** Whether [page] is one of the four from before pages and still as it came, hidden or not. */
    fun untouched(page: ControlPage): Boolean = page.kind.standard && page.copy(hidden = false) == fresh(page.kind, page.id)

    /** A row of the app's own actions, each called by its name: they're on a page once. */
    internal fun row(vararg actions: String, size: RowSize = RowSize.NORMAL, withKeyboard: Boolean = false) =
        ButtonRow(actions.map { button(it) }, size, withKeyboard)

    private fun ids(vararg buttons: PageButton, size: RowSize = RowSize.NORMAL) = ButtonRow(buttons.toList(), size)

    private fun button(action: String, press: Press = Press.ONCE, name: String? = null) =
        PageButton(action, Act.Named(action), press = press, name = name)

    private fun button(act: Act.Combo, press: Press = Press.ONCE, name: String? = null) =
        PageButton("key_${act.chord}", act, press = press, name = name)

    private fun key(key: String) = Act.Combo(Chord.of(key))
}
