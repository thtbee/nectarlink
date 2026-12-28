// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.SearchBox
import app.nectarlink.android.ui.kit.cardBorder
import app.nectarlink.android.ui.kit.tileColor
import app.nectarlink.android.ui.kit.tileRadius

/** Choosing what something does: the usual ones, a search, everything by group, and making one's own. */
@Composable
internal fun PickerSheet(sheet: EditSheet.Pick, state: PagesState, page: ControlPage, stage: PageStage, names: ActNames, onPick: (Act) -> Unit) {
    var query by rememberSaveable { mutableStateOf("") }
    val resources = LocalResources.current
    val entries = remember(sheet, page, stage.pc, stage.pages, names) {
        PickerEntries(resources, names, stage.pc, stage.pages, page, sheet.into, asStep = sheet.steps != null)
    }
    SearchBox(query, { query = it }, stringResource(R.string.pages_search), Modifier.fillMaxWidth())
    LazyColumn(Modifier.fillMaxWidth()) {
        if (query.isNotBlank()) {
            val found = entries.search(query)
            if (found.isEmpty()) item { SheetNote(stringResource(R.string.pages_nothing_found)) }
            entryRows(found, onPick)
            if (found.isEmpty()) item { CombinationRow(state, sheet) }
            return@LazyColumn
        }
        if (sheet.into is PickInto.Volume) {
            item {
                SheetRow(stringResource(R.string.pages_volume_own), icon = NectarIcons.Speaker, onClick = { onPick(Act.Named(Actions.NOTHING)) })
            }
        }
        items(entries.common.chunked(2)) { pair ->
            Row(Modifier.fillMaxWidth().padding(bottom = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for (entry in pair) CommonTile(entry, Modifier.weight(1f)) { onPick(entry.act) }
            }
        }
        item { CombinationRow(state, sheet) }
        item {
            SheetRow(
                stringResource(R.string.pages_text), stringResource(R.string.pages_text_hint), NectarIcons.TextFields,
                onClick = { state.sheet = EditSheet.Text(sheet.into, sheet.steps) },
            )
        }
        for (group in ActionGroup.entries) {
            // The Deck comes before what's on this phone.
            if (group == ActionGroup.PHONE && (entries.deck.isNotEmpty() || entries.deckNeedsUpdate)) {
                item { SheetLabel(R.string.action_deck_pc) }
                entryRows(entries.deck, onPick)
                if (entries.deckNeedsUpdate) item { SheetNote(stringResource(R.string.screen_controls_update_deck)) }
            }
            val inGroup = entries.of(group)
            if (inGroup.isNotEmpty()) {
                item { SheetLabel(group.title) }
                entryRows(inGroup, onPick)
            }
        }
        if (sheet.steps == null) {
            item { SheetLabel(R.string.remote_more_controls) }
            item {
                SheetRow(
                    stringResource(R.string.pages_several), stringResource(R.string.pages_several_hint), NectarIcons.Checklist,
                    onClick = { state.sheet = EditSheet.Steps(sheet.into, emptyList()) },
                )
            }
        }
    }
}

@Composable
private fun CombinationRow(state: PagesState, sheet: EditSheet.Pick) {
    SheetRow(
        stringResource(R.string.pages_combination), stringResource(R.string.pages_combination_hint), NectarIcons.Keyboard,
        onClick = { state.sheet = EditSheet.Combination(sheet.into, sheet.steps) },
    )
}

private fun LazyListScope.entryRows(entries: List<PickEntry>, onPick: (Act) -> Unit) {
    // One the PC can't do can be put on a page all the same: it works on the next PC.
    items(entries) { entry -> SheetRow(entry.title, entry.line, entry.icon, entry.faint, onClick = { onPick(entry.act) }) }
}

/** One of the usual ones, two side by side. */
@Composable
private fun CommonTile(entry: PickEntry, modifier: Modifier, onClick: () -> Unit) {
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(tileRadius()),
        color = tileColor(),
        contentColor = MaterialTheme.colorScheme.onSurface,
        border = cardBorder(),
        modifier = modifier,
    ) {
        Row(
            Modifier.heightIn(min = 58.dp).padding(horizontal = 12.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(painterResource(entry.icon), contentDescription = null, modifier = Modifier.size(NectarIconSize.Md))
            Column(Modifier.weight(1f)) {
                Text(entry.title, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.alpha(if (entry.faint) 0.6f else 1f))
                if (entry.line.isNotEmpty()) {
                    Text(entry.line, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
    }
}
