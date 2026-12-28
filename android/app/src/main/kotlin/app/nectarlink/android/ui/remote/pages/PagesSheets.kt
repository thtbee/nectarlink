// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIcons

/** What else there is while editing: the pages, the pad, a name, and putting things back. */
@Composable
internal fun ColumnScope.MoreSheet(state: PagesState, page: ControlPage, names: ActNames, onPage: (String) -> Unit) {
    val resources = LocalResources.current
    val name = names.page(page)
    Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
        SheetRow(stringResource(R.string.pages_title), stringResource(R.string.pages_title_hint), NectarIcons.Dashboard, onClick = { state.sheet = EditSheet.Pages })
        SheetRow(stringResource(padTitle(page.surface)), icon = NectarIcons.Tune, onClick = { state.sheet = EditSheet.Pad })
        SheetRow(stringResource(R.string.pages_rename, name), icon = NectarIcons.TextFields, onClick = { state.sheet = EditSheet.PageName })
        SheetRow(stringResource(R.string.pages_put_back, name), stringResource(R.string.pages_put_back_hint), NectarIcons.Restart, onClick = {
            state.sheet = null
            state.selected = null
            state.change(EditNotice(R.string.pages_was_put_back, name, undo = true)) { PageListEdits.putBack(it, page.id, resources::getString) }
        })
        SheetRow(stringResource(R.string.pages_put_all_back), stringResource(R.string.pages_put_all_back_hint), NectarIcons.Restart, onClick = {
            state.sheet = null
            state.selected = null
            state.putAllBack()
        })
        if (!page.kind.standard) {
            SheetRow(stringResource(R.string.pages_delete, name), icon = NectarIcons.Delete, onClick = {
                state.sheet = null
                state.selected = null
                val deleted = state.change(EditNotice(R.string.pages_deleted, name, undo = true)) { PageListEdits.delete(it, page.id) }
                if (deleted) onPage(state.pages.shown.first().id)
            })
        }
    }
}

/** The pages in their order, which ones show, and which opens first. */
@Composable
internal fun ColumnScope.PageListSheet(state: PagesState, names: ActNames) {
    val pages = state.pages
    Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
        pages.pages.forEachIndexed { index, page ->
            val name = names.page(page)
            SheetRow(name, if (page.hidden) stringResource(R.string.pages_hidden) else "", page.kind.icon, faint = page.hidden) {
                SheetAction(NectarIcons.ArrowUp, stringResource(R.string.home_move_card_up, name), enabled = index > 0) {
                    state.change { PageListEdits.move(it, page.id, later = false) }
                }
                SheetAction(NectarIcons.ArrowDown, stringResource(R.string.home_move_card_down, name), enabled = index < pages.pages.lastIndex) {
                    state.change { PageListEdits.move(it, page.id, later = true) }
                }
                SheetAction(
                    if (page.hidden) NectarIcons.VisibilityOff else NectarIcons.Visibility,
                    stringResource(if (page.hidden) R.string.pages_show else R.string.pages_hide, name),
                    enabled = page.hidden || pages.shown.size > 1,
                ) { state.change { PageListEdits.setHidden(it, page.id, !page.hidden) } }
            }
        }
        if (pages.pages.size < ControlPages.MOST) {
            SheetRow(stringResource(R.string.pages_add), stringResource(R.string.pages_add_hint), NectarIcons.Add, onClick = { state.sheet = EditSheet.AddPage })
        } else {
            SheetNote(stringResource(R.string.pages_most))
        }
        SheetLabel(R.string.pages_opens_first)
        SheetChoices {
            SheetChoice(stringResource(R.string.pages_opens_last_used), pages.first == OpensFirst.LastUsed) {
                state.change { it.copy(first = OpensFirst.LastUsed) }
            }
            for (page in pages.shown) {
                SheetChoice(names.page(page), pages.first == OpensFirst.Page(page.id)) { state.change { it.copy(first = OpensFirst.Page(page.id)) } }
            }
        }
    }
}

/** The ready pages. */
@Composable
internal fun ColumnScope.AddPageSheet(state: PagesState, onPage: (String) -> Unit) {
    val resources = LocalResources.current
    Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
        for (kind in PageKind.entries.filter { !it.standard }) {
            val name = stringResource(kind.title)
            SheetRow(name, stringResource(kind.about), kind.icon, onClick = {
                state.sheet = null
                state.selected = null
                var added: String? = null
                val done = state.change(EditNotice(R.string.pages_added, name, undo = true)) { pages ->
                    val (next, id) = PageListEdits.add(pages, kind, resources::getString) ?: return@change pages
                    added = id
                    next
                }
                if (done) added?.let(onPage)
            })
        }
    }
}
