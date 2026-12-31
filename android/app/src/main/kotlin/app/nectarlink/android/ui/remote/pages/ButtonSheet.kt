// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIcons

/** The settings of one [button]: what it does, its name, how it's pressed, and how wide it and high its row are. */
@Composable
internal fun ColumnScope.ButtonSheet(state: PagesState, page: ControlPage, board: Board, button: PageButton, pc: PcAbilities, names: ActNames) {
    val row = page.rowsOf(board).let { rows -> rows.spotOf(button.id)?.let { rows[it.row] } } ?: return
    fun change(change: (PageButton) -> PageButton) = state.changeButton(page.id, board, button.id, change)
    Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
        SheetRow(
            stringResource(R.string.pages_what_it_does),
            listOf(names.title(button.act), names.line(button.act)).filter { it.isNotEmpty() }.joinToString(" · "),
            NectarIcons.Edit,
            onClick = { state.sheet = EditSheet.Pick(PickInto.Button(button.id)) },
        )
        if (button.act.isOff) {
            SheetRow(stringResource(R.string.action_turn_on), icon = NectarIcons.ToggleOn, onClick = { change { it.copy(act = it.act.turned(off = false)) } })
        }
        SheetRow(
            stringResource(R.string.pages_name), button.name ?: stringResource(R.string.pages_name_own), NectarIcons.TextFields,
            onClick = { state.sheet = EditSheet.Name },
        )
        val canBeHeld = canBeHeldOn(board, button.act, pc)
        if (canBeHeld) {
            SheetLabel(R.string.pages_when_pressed)
            SheetChoices {
                SheetChoice(stringResource(R.string.pages_press_once), button.press == Press.ONCE) { change { it.copy(press = Press.ONCE) } }
                SheetChoice(stringResource(R.string.pages_press_held), button.press == Press.HELD) { change { it.copy(press = Press.HELD) } }
                SheetChoice(stringResource(R.string.pages_press_stays), button.press == Press.STAYS) { change { it.copy(press = Press.STAYS) } }
            }
        }
        // One that can't be held has only what's said of a single press.
        pressNote(if (canBeHeld) button else button.copy(press = Press.ONCE), pc)?.let { SheetNote(stringResource(it, pc.name)) }
        // In the bar and at the sides they're all one size.
        if (board == Board.ROWS) {
            SheetLabel(R.string.pages_width)
            SheetChoices {
                for ((width, name) in WIDTHS) SheetChoice(stringResource(name), button.width == width) { change { it.copy(width = width) } }
            }
            SheetLabel(R.string.pages_row)
            SheetChoices(one = false) {
                val tall = row.size == RowSize.TALL
                SheetChoice(stringResource(R.string.pages_row_tall), tall, one = false) {
                    state.changeRow(page.id, board, button.id) { it.copy(size = if (tall) RowSize.NORMAL else RowSize.TALL) }
                }
                SheetChoice(stringResource(R.string.pages_row_keyboard), row.withKeyboard, one = false) {
                    state.changeRow(page.id, board, button.id) { it.copy(withKeyboard = !it.withKeyboard) }
                }
            }
        }
    }
}

private val WIDTHS = listOf(1 to R.string.pages_width_1, 2 to R.string.pages_width_2, 3 to R.string.pages_width_3)

/** What to know about how [button] is pressed on [pc]. */
internal fun pressNote(button: PageButton, pc: PcAbilities): Int? = when {
    button.press == Press.ONCE -> R.string.pages_press_repeats.takeIf { Actions.of(button.act)?.repeats == true }
    else -> when (Presses.holdWay(button, pc)) {
        HoldWay.DOWN -> if (button.press == Press.HELD) R.string.pages_press_held_note else R.string.pages_press_stays_note
        HoldWay.REPEATS -> R.string.pages_press_old_repeats
        HoldWay.ONCE -> R.string.pages_press_old_once
        HoldWay.WAITS -> R.string.pages_press_old_waits
    }
}
