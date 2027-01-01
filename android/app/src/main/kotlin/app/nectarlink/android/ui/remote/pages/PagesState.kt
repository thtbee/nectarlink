// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import androidx.annotation.StringRes
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.nectarlink.android.R

/** A line at the bottom while editing: what was done, with Undo, or why something wasn't. */
internal data class EditNotice(@StringRes val text: Int, val name: String? = null, val undo: Boolean = false)

/** What a picked action is for. */
internal sealed interface PickInto {
    data object NewButton : PickInto
    data class Button(val id: String) : PickInto
    data class Gesture(val gesture: PadGesture) : PickInto
    data class Volume(val up: Boolean) : PickInto
}

/** The sheet that's open while editing. */
internal sealed interface EditSheet {
    /** Choosing an action, one of several [steps] when there are any. */
    data class Pick(val into: PickInto, val steps: List<Act>? = null) : EditSheet
    data class Combination(val into: PickInto, val steps: List<Act>? = null) : EditSheet
    data class Text(val into: PickInto, val steps: List<Act>? = null) : EditSheet
    data class Steps(val into: PickInto, val steps: List<Act>) : EditSheet

    /** The settings of the selected button. */
    data object Change : EditSheet
    data object Name : EditSheet

    data object More : EditSheet
    data object Pages : EditSheet
    data object AddPage : EditSheet
    data object PageName : EditSheet

    /** The pad, its gestures, the volume buttons. */
    data object Pad : EditSheet

    /** Where Back goes; null closes it. */
    val back: EditSheet?
        get() = when (this) {
            is Pick -> steps?.let { Steps(into, it) } ?: when (into) {
                PickInto.NewButton -> null
                is PickInto.Button -> Change
                is PickInto.Gesture, is PickInto.Volume -> Pad
            }
            is Combination -> Pick(into, steps)
            is Text -> Pick(into, steps)
            is Steps -> Pick(into)
            Change, More -> null
            Name -> Change
            Pages, Pad, PageName -> More
            AddPage -> Pages
        }
}

/** The pages on one PC, as they show and while somebody edits them. */
@Stable
internal class PagesState(private val store: PagesStore, private val pc: String, pcs: Set<String>) {
    private val editor = PagesEditor(store.load(pcs), pc, store::save)

    var pages by mutableStateOf(editor.pages)
        private set
    var canUndo by mutableStateOf(false)
        private set
    var editing by mutableStateOf(false)
        private set

    /** The button that's selected while editing. */
    var selected by mutableStateOf<String?>(null)
    var sheet by mutableStateOf<EditSheet?>(null)
    var notice by mutableStateOf<EditNotice?>(null)

    /** The page that opens now: [asked] for, or whichever Control PC opens with. */
    fun opening(asked: PageKind?): String =
        asked?.let { kind -> pages.pages.firstOrNull { it.kind == kind }?.id } ?: PagesStore.opening(pages, store.changed, store.lastPage(pc))

    fun showed(page: String) = store.setLastPage(pc, page)

    fun edit() {
        editor.start()
        canUndo = false
        selected = null
        notice = null
        editing = true
    }

    fun done() {
        editing = false
        selected = null
        sheet = null
        notice = null
    }

    /** Android's Back while editing: out of the selected button, then out of editing. */
    fun back() {
        if (selected != null) selected = null else done()
    }

    fun undo() {
        editor.undo()
        notice = null
        took()
    }

    /** Makes a change and says so with [said], or why it can't be made. */
    fun change(said: EditNotice? = null, change: (ControlPages) -> ControlPages): Boolean = took(editor.change(change), said)

    fun changePage(page: String, said: EditNotice? = null, change: (ControlPage) -> ControlPage): Boolean =
        took(editor.changePage(page, change), said)

    fun putAllBack() {
        editor.putAllBack()
        notice = EditNotice(R.string.pages_all_was_put_back, undo = true)
        took()
    }

    // ---- The buttons of one board ----

    /** Adds a button that does [act] and gives its ID; null, with a word why, when the page is full. */
    fun add(page: String, board: Board, act: Act): String? {
        val on = pages.page(page) ?: return null
        val button = PageButton(on.freshButtonId(), act)
        val next = BoardEdits.add(on, board, button)
        if (next == null) {
            notice = EditNotice(R.string.pages_full)
            return null
        }
        return button.id.takeIf { changePage(page) { next } }
    }

    fun remove(page: String, board: Board, id: String, name: String) {
        if (changePage(page, EditNotice(R.string.pages_removed, name, undo = true)) { BoardEdits.remove(it, board, id) }) selected = null
    }

    fun canStep(page: String, board: Board, id: String, later: Boolean): Boolean =
        pages.page(page)?.let { BoardEdits.step(it, board, id, later) } != null

    fun step(page: String, board: Board, id: String, later: Boolean) {
        changePage(page) { BoardEdits.step(it, board, id, later) ?: it }
    }

    fun drop(page: String, board: Board, id: String, target: String, after: Boolean) {
        val next = pages.page(page)?.let { BoardEdits.drop(it, board, id, target, after) }
        if (next == null) notice = EditNotice(R.string.pages_row_full) else changePage(page) { next }
        selected = id
    }

    fun changeButton(page: String, board: Board, id: String, change: (PageButton) -> PageButton) {
        val next = pages.page(page)?.let { BoardEdits.change(it, board, id, change) }
        if (next == null) notice = EditNotice(R.string.pages_row_full) else changePage(page) { next }
    }

    fun changeRow(page: String, board: Board, id: String, change: (ButtonRow) -> ButtonRow) {
        changePage(page) { BoardEdits.changeRow(it, board, id, change) }
    }

    /** Something was picked: another step, or what [into] does from now on. */
    fun picked(page: String, board: Board, into: PickInto, steps: List<Act>?, act: Act) {
        if (steps != null) {
            sheet = EditSheet.Steps(into, (steps + act).take(ActLimits.STEPS))
            return
        }
        sheet = when (into) {
            is PickInto.Gesture, is PickInto.Volume -> EditSheet.Pad
            else -> null
        }
        when (into) {
            PickInto.NewButton -> {
                selected = null
                add(page, board, act)
            }
            is PickInto.Button -> changeButton(page, board, into.id) { button ->
                // How it's pressed stays where the new action can be held too; its old name doesn't fit it.
                button.copy(act = act, press = if (canBeHeld(act)) button.press else Press.ONCE, name = null)
            }
            is PickInto.Gesture -> changePage(page) { it.with(into.gesture, act) }
            is PickInto.Volume -> changePage(page) { on ->
                val does = act.takeIf { it != Act.Named(Actions.NOTHING) }
                on.copy(volume = if (into.up) on.volume.copy(up = does) else on.volume.copy(down = does))
            }
        }
    }

    private fun took(changed: Changed, said: EditNotice?): Boolean {
        notice = when (changed) {
            Changed.Yes -> said
            Changed.No -> notice
            is Changed.Not -> EditNotice(if (changed.why == Kept.LEFT_CLICK) R.string.pages_keep_left_click else R.string.pages_keep_one)
        }
        took()
        return changed == Changed.Yes
    }

    private fun took() {
        pages = editor.pages
        canUndo = editor.canUndo
    }

    companion object {
        /** Whether a button with [act] can stay down, on a PC that takes held keys. */
        fun canBeHeld(act: Act): Boolean = heldFor(act, ANY_PC) != null

        private val ANY_PC = PcAbilities(id = "", name = "", holds = true)
    }
}
