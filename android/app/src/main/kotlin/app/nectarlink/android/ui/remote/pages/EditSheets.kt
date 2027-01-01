// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.theme.glassModalContainerColor
import app.nectarlink.android.ui.theme.glassModalScrimColor

/** Whichever sheet is open while [page] is edited. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun EditSheets(state: PagesState, page: ControlPage, board: Board, stage: PageStage, onPage: (String) -> Unit) {
    val sheet = state.sheet ?: return
    ModalBottomSheet(
        onDismissRequest = { state.sheet = null },
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        containerColor = glassModalContainerColor(),
        contentColor = MaterialTheme.colorScheme.onSurface,
        scrimColor = glassModalScrimColor(),
    ) {
        EditSheetContent(sheet, state, page, board, stage, onPage)
    }
}

/** [EditSheets] apart from the sheet itself, for tests and pictures. */
@Composable
internal fun EditSheetContent(sheet: EditSheet, state: PagesState, page: ControlPage, board: Board, stage: PageStage, onPage: (String) -> Unit) {
    val names = rememberActNames(stage)
    val button = state.selected?.let { BoardEdits.button(page, board, it) }
    val back = sheet.back
    BackHandler(enabled = back != null) { state.sheet = back }
    Column(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp).padding(bottom = 16.dp).imePadding(),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        SheetHead(titleOf(sheet, page, button, names), onBack = back?.let { { state.sheet = it } }, onClose = { state.sheet = null })
        fun picked(into: PickInto, steps: List<Act>?, act: Act) = state.picked(page.id, board, into, steps, act)
        when (sheet) {
            is EditSheet.Pick -> PickerSheet(sheet, state, page, stage, names) { picked(sheet.into, sheet.steps, it) }
            is EditSheet.Combination -> CombinationSheet(stage.pc, names) { picked(sheet.into, sheet.steps, it) }
            is EditSheet.Text -> TextSheet { picked(sheet.into, sheet.steps, it) }
            is EditSheet.Steps -> StepsSheet(sheet, state, names) { picked(sheet.into, null, it) }
            EditSheet.Change -> if (button != null) ButtonSheet(state, page, board, button, stage.pc, names)
            EditSheet.Name -> if (button != null) {
                NameSheet(button.name.orEmpty(), hint = names.onButton(button.copy(name = null)), label = R.string.pages_name) { name ->
                    state.changeButton(page.id, board, button.id) { it.copy(name = name) }
                    state.sheet = EditSheet.Change
                }
            }
            EditSheet.PageName -> NameSheet(names.page(page), hint = stringResource(page.kind.title), label = R.string.pages_page_name) { name ->
                // Its own name again is no name: it goes on following the app's language.
                state.changePage(page.id) { it.copy(name = name.takeIf { given -> given != names.page(it.copy(name = null)) }) }
                state.sheet = null
            }
            EditSheet.Pad -> PadSheet(state, page, names, stage.pc)
            EditSheet.More -> MoreSheet(state, page, names, onPage)
            EditSheet.Pages -> PageListSheet(state, names)
            EditSheet.AddPage -> AddPageSheet(state, onPage)
        }
        EditNoticeBar(state)
    }
}

@Composable
private fun titleOf(sheet: EditSheet, page: ControlPage, button: PageButton?, names: ActNames): String = when (sheet) {
    is EditSheet.Pick -> stringResource(
        when {
            sheet.steps != null -> R.string.pages_step_add
            sheet.into == PickInto.NewButton -> R.string.pages_add_button
            else -> R.string.pages_what_it_does
        },
    )
    is EditSheet.Combination -> stringResource(R.string.pages_combination)
    is EditSheet.Text -> stringResource(R.string.pages_text)
    is EditSheet.Steps -> stringResource(R.string.pages_several)
    EditSheet.Change -> button?.let(names::onButton).orEmpty()
    EditSheet.Name -> stringResource(R.string.pages_name)
    EditSheet.PageName -> stringResource(R.string.pages_page_name)
    EditSheet.Pad -> stringResource(padTitle(page.surface))
    EditSheet.More -> stringResource(R.string.pages_edit)
    EditSheet.Pages -> stringResource(R.string.pages_title)
    EditSheet.AddPage -> stringResource(R.string.pages_add)
}
