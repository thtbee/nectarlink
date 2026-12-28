// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import app.nectarlink.android.ui.remote.ScreenAction
import app.nectarlink.android.ui.remote.ScreenAction.Builtin
import app.nectarlink.android.ui.remote.ScreenControls

/**
 * The buttons of the PC's screen from before pages, which each PC had its own of
 * (`pc_screen_controls_<pc>`). They're read as long as no pages are saved, and never deleted: an
 * older version that's installed again finds them as they were.
 */
internal object OldScreenControls {
    /**
     * The standard pages with [saved], the controls of the PCs that had any changed. [pcs] are all the
     * PCs there are. The same on every PC, they're everyone's; otherwise each keeps its own.
     */
    fun moved(standard: ControlPages, saved: Map<String, ScreenControls>, pcs: Set<String>): ControlPages {
        val changed = saved.filterValues { it != ScreenControls.Default }
        if (changed.isEmpty()) return standard
        val same = changed.values.distinct().size == 1 && changed.keys.containsAll(pcs) && changed.values.none(::hasDeck)
        if (!same) return standard.copy(screens = changed.mapValues { (pc, controls) -> buttons(pc, controls) })
        val (pc, controls) = changed.entries.first()
        return standard.copy(pages = standard.pages.map { if (it.screen != null) it.copy(screen = buttons(pc, controls)) else it })
    }

    /** [controls] of [pc] as the bar and the sides, showing just what they showed. */
    fun buttons(pc: String, controls: ScreenControls): ScreenButtons {
        val left = controls.fullscreen.leftActions
        val right = controls.fullscreen.rightActions
        val normal = controls.normal.actions
        // Until the bar was changed it showed what the sides have, and the monitor.
        val bar = if (normal != ScreenControls.Default.normal.actions) {
            normal
        } else {
            (left + right + Builtin.Monitor).distinct() - setOf(Builtin.Mode, Builtin.LeftClick)
        }
        // The ⋮ had the five the bar came with, less those that were still in its list.
        val waiting = ScreenControls.Default.normal.actions - normal.toSet()
        return ScreenButtons(
            bar = ButtonRow(bar.map { button(pc, it) } + PageKinds.row("send_clipboard").buttons),
            left = ButtonRow(left.map { button(pc, it) }),
            right = ButtonRow(right.map { button(pc, it) }),
            inMenu = PageKinds.STANDARD_BAR.filter { name -> waiting.any { it is Builtin && nameOf(it) == name } },
            touchpad = controls.normal.touchpadVisible,
        )
    }

    private fun hasDeck(controls: ScreenControls): Boolean =
        (controls.normal.actions + controls.fullscreen.leftActions + controls.fullscreen.rightActions).any { it is ScreenAction.Deck }

    private fun button(pc: String, action: ScreenAction): PageButton = when (action) {
        is Builtin -> PageButton(nameOf(action), Act.Named(nameOf(action)))
        is ScreenAction.Deck -> PageButton("deck_${action.id}", Act.Deck(pc, action.id))
    }

    /** Its name in the pages: the same, but for one. */
    private fun nameOf(action: Builtin): String = if (action == Builtin.Mode) "touch_or_mouse" else action.id
}
