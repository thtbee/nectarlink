// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.history

import android.widget.Toast
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.clipboard.looksSecret
import app.nectarlink.android.core.Core
import app.nectarlink.android.ui.home.clipDirection
import app.nectarlink.android.ui.home.shortWhen
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.ConfirmDialog
import app.nectarlink.android.ui.kit.PAGE_MAX_WIDTH
import app.nectarlink.android.ui.kit.SearchBox
import app.nectarlink.android.ui.matchesSearch
import app.nectarlink.android.ui.settings.SettingsTopBar
import app.nectarlink.core.ClipboardHistoryEntry
import app.nectarlink.core.ClipboardItemKind
import kotlinx.coroutines.launch

/** What the page's rows do. */
@Immutable
internal class ClipboardHistoryActions(
    val copy: (String) -> Unit = {},
    val saveImage: suspend (id: String, mime: String?, timestampSecs: Long?) -> Boolean = { _, _, _ -> false },
    val pin: (String, Boolean) -> Unit = { _, _ -> },
    val delete: (String) -> Unit = {},
    val clear: () -> Unit = {},
    val loadImage: suspend (String) -> ByteArray? = { null },
)

internal fun clipboardHistoryActions(core: Core) = ClipboardHistoryActions(
    copy = core::copyClipboardHistory,
    saveImage = { id, mime, at -> core.saveClipboardHistoryImage(id, mime, at) != null },
    pin = core::pinClipboardHistory,
    delete = core::deleteClipboardHistory,
    clear = core::clearClipboardHistory,
    loadImage = core::clipboardHistoryImage,
)

/** The [entries] that fit [query]: by their text, their device, or, for a picture, the word for one. */
internal fun searchClips(entries: List<ClipboardHistoryEntry>, query: String, pictureWord: String): List<ClipboardHistoryEntry> =
    entries.filter { entry ->
        matchesSearch(query, entry.text, entry.deviceName, if (entry.kind == ClipboardItemKind.IMAGE) pictureWord else "")
    }

/** What was copied on the devices, newest first. A tap copies it again. */
@Composable
internal fun ClipboardHistoryScreen(
    entries: List<ClipboardHistoryEntry>,
    actions: ClipboardHistoryActions,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var query by rememberSaveable { mutableStateOf("") }
    val pictureWord = stringResource(R.string.clipboard_history_image)
    val shown = remember(entries, query, pictureWord) { searchClips(entries, query, pictureWord) }
    val list = rememberLazyListState()
    val lifted by remember { derivedStateOf { list.canScrollBackward } }
    var askClear by remember { mutableStateOf(false) }
    Column(modifier.fillMaxSize(), horizontalAlignment = Alignment.CenterHorizontally) {
        SettingsTopBar(
            title = stringResource(R.string.clipboard_history_title),
            onBack = onBack,
            lifted = lifted,
            actions = {
                if (entries.isNotEmpty()) ClearMenu(stringResource(R.string.clipboard_history_clear)) { askClear = true }
            },
        )
        LazyColumn(
            state = list,
            modifier = Modifier.weight(1f).widthIn(max = PAGE_MAX_WIDTH).fillMaxWidth(),
            contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 24.dp),
        ) {
            item(key = "search", contentType = "search") {
                Column {
                    if (entries.isNotEmpty()) {
                        SearchBox(
                            query = query,
                            onQuery = { query = it },
                            label = stringResource(R.string.clipboard_history_search),
                            modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
                        )
                    }
                    Text(
                        stringResource(R.string.clipboard_history_subtitle),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(horizontal = 4.dp, vertical = 8.dp),
                    )
                }
            }
            if (shown.isEmpty()) {
                item(key = "nothing") {
                    NothingHere(
                        if (entries.isEmpty()) {
                            stringResource(R.string.clipboard_history_empty)
                        } else {
                            stringResource(R.string.clipboard_history_no_match, query.trim())
                        },
                    )
                }
            }
            itemsIndexed(shown, key = { _, entry -> entry.id }, contentType = { _, _ -> "clip" }) { index, entry ->
                ClipRow(entry, first = index == 0, last = index == shown.lastIndex, actions = actions)
            }
        }
    }
    if (askClear) {
        ConfirmDialog(
            title = stringResource(R.string.clipboard_clear_title),
            text = stringResource(R.string.clipboard_clear_text),
            confirm = stringResource(R.string.data_action_clear),
            onConfirm = {
                askClear = false
                actions.clear()
            },
            onDismiss = { askClear = false },
        )
    }
}

@Composable
private fun ClipRow(entry: ClipboardHistoryEntry, first: Boolean, last: Boolean, actions: ClipboardHistoryActions) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val isPicture = entry.kind == ClipboardItemKind.IMAGE
    val hidden = remember(entry.id, entry.text) { !isPicture && looksSecret(entry.text) }
    var revealed by remember(entry.id) { mutableStateOf(false) }
    var saved by remember(entry.id) { mutableStateOf(false) }
    val concealed = hidden && !revealed
    val copyLabel = stringResource(R.string.clipboard_history_copy)
    val showLabel = stringResource(R.string.clipboard_preview_reveal)
    val menu = buildList {
        if (hidden) {
            val label = if (revealed) stringResource(R.string.clipboard_preview_hide) else showLabel
            add(RowMenuItem(label) { revealed = !revealed })
        }
        add(RowMenuItem(copyLabel) { actions.copy(entry.id) })
        if (isPicture) {
            add(
                RowMenuItem(stringResource(if (saved) R.string.clipboard_history_saved else R.string.clipboard_history_save), enabled = !saved) {
                    scope.launch {
                        saved = runCatching { actions.saveImage(entry.id, entry.mime, entry.timestamp) }.getOrDefault(false)
                        Toast.makeText(context, if (saved) R.string.clipboard_saved_to_photos else R.string.clipboard_save_failed, Toast.LENGTH_SHORT).show()
                    }
                },
            )
        }
        add(
            RowMenuItem(stringResource(if (entry.pinned) R.string.clipboard_history_unpin else R.string.clipboard_history_pin)) {
                actions.pin(entry.id, !entry.pinned)
            },
        )
        add(RowMenuItem(stringResource(R.string.clipboard_history_delete)) { actions.delete(entry.id) })
    }
    HistoryItemRow(
        icon = NectarIcons.Clipboard,
        title = when {
            concealed -> stringResource(R.string.clip_hidden)
            isPicture -> stringResource(R.string.clipboard_history_image)
            else -> entry.text
        },
        meta = listOfNotNull(
            if (entry.pinned) stringResource(R.string.clipboard_history_pinned) else null,
            clipDirection(entry.incoming, entry.deviceName),
            shortWhen(context, entry.timestamp),
            if (concealed) stringResource(R.string.clip_hidden_hint) else null,
        ).joinToString(" · "),
        titleLines = 4,
        first = first,
        last = last,
        menu = menu,
        onClick = { if (concealed) revealed = true else actions.copy(entry.id) },
        onClickLabel = if (concealed) showLabel else copyLabel,
        picture = clipPicture(entry.id.takeIf { isPicture }, actions.loadImage),
    )
}
