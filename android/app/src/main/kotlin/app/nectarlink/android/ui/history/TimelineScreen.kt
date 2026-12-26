// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.history

import android.app.DownloadManager
import android.content.Intent
import android.text.format.DateUtils
import android.widget.Toast
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.clipboard.PhoneClipboard
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.Device
import app.nectarlink.android.files.FileSizes
import app.nectarlink.android.files.ReceivedFolder
import app.nectarlink.android.ui.chat.NoteState
import app.nectarlink.android.ui.chat.noteState
import app.nectarlink.android.ui.home.appendTimelinePage
import app.nectarlink.android.ui.home.clipDirection
import app.nectarlink.android.ui.home.isPictureClip
import app.nectarlink.android.ui.home.isSecretEntry
import app.nectarlink.android.ui.home.openTimelineTarget
import app.nectarlink.android.ui.home.timelineDayLabels
import app.nectarlink.android.ui.home.timelineFileNote
import app.nectarlink.android.ui.home.timelineIcon
import app.nectarlink.android.ui.home.timelineTitle
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.ConfirmDialog
import app.nectarlink.android.ui.kit.OutlinedButton
import app.nectarlink.android.ui.kit.PAGE_MAX_WIDTH
import app.nectarlink.android.ui.kit.SearchBox
import app.nectarlink.android.ui.kit.cardBorder
import app.nectarlink.android.ui.kit.labelStyle
import app.nectarlink.android.ui.kit.labelText
import app.nectarlink.android.ui.settings.SettingsTopBar
import app.nectarlink.android.ui.shownNames
import app.nectarlink.core.TimelineEntry
import app.nectarlink.core.TimelineKind
import app.nectarlink.core.TimelinePage
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

/** What the page reads, and what its rows do. */
@Immutable
internal class TimelineSource(
    /** Changes each time something on the timeline did. */
    val revision: StateFlow<Int>,
    val page: suspend (TimelineKind?, deviceId: String?, search: String?, offset: UInt) -> TimelinePage?,
    val copyClip: (String) -> Unit = {},
    val saveClipImage: suspend (id: String, mime: String?, timestampSecs: Long?) -> Boolean = { _, _, _ -> false },
    val loadClipImage: suspend (String) -> ByteArray? = { null },
    val resend: (TimelineEntry) -> Unit = {},
    val delete: (Long) -> Unit = {},
    val clear: () -> Unit = {},
)

internal fun timelineSource(core: Core) = TimelineSource(
    revision = core.timelineRevision,
    page = { kind, device, search, offset -> core.queryTimelinePage(kind, device, search, offset) },
    copyClip = core::copyClipboardHistory,
    saveClipImage = { id, mime, at -> core.saveClipboardHistoryImage(id, mime, at) != null },
    loadClipImage = core::clipboardHistoryImage,
    resend = core::resendTimelineEntry,
    delete = core::deleteTimelineEntry,
    clear = core::clearTimeline,
)

/**
 * The first [count] entries (or all there are), read page by page: after a change the list is
 * read again as far as it was shown, so it neither jumps back to its first page nor keeps a row
 * that's gone. Null when the first page couldn't be read.
 */
internal suspend fun readTimeline(
    count: Int,
    page: suspend (offset: UInt) -> TimelinePage?,
): Pair<List<TimelineEntry>, Boolean>? {
    var entries = emptyList<TimelineEntry>()
    var offset = 0
    while (true) {
        val next = page(offset.toUInt()) ?: return if (offset == 0) null else entries to true
        entries = appendTimelinePage(entries, next.items)
        offset += next.items.size
        if (!next.hasMore || next.items.isEmpty()) return entries to false
        if (entries.size >= count) return entries to true
    }
}

/** What's being looked for. A new one starts the list over. */
private data class TimelineFilter(val kind: TimelineKind?, val deviceId: String?, val search: String)

/** How long to wait for the next letter before searching. */
private const val TYPING_MS = 200L

/** Everything that moved between the devices, newest first. */
@Composable
internal fun TimelineScreen(
    devices: List<Device>,
    source: TimelineSource,
    onOpenChat: (String) -> Unit,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var search by rememberSaveable { mutableStateOf("") }
    var kind by rememberSaveable { mutableStateOf<TimelineKind?>(null) }
    var deviceId by rememberSaveable { mutableStateOf<String?>(null) }
    val filter = TimelineFilter(kind, deviceId, search.trim())
    val revision by source.revision.collectAsStateWithLifecycle()

    var entries by remember { mutableStateOf<List<TimelineEntry>>(emptyList()) }
    var hasMore by remember { mutableStateOf(false) }
    var loaded by remember { mutableStateOf<TimelineFilter?>(null) }
    var loadingMore by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val list = rememberLazyListState()

    suspend fun read(count: Int) = readTimeline(count) { offset ->
        source.page(filter.kind, filter.deviceId, filter.search.ifEmpty { null }, offset)
    }

    LaunchedEffect(filter, revision) {
        val again = loaded == filter
        if (!again && loaded?.search != filter.search && loaded != null) delay(TYPING_MS)
        val (items, more) = read(if (again) entries.size else 1) ?: (emptyList<TimelineEntry>() to false)
        entries = items
        hasMore = more
        loaded = filter
        if (!again) list.scrollToItem(0)
    }

    var askClear by remember { mutableStateOf(false) }
    val lifted by remember { derivedStateOf { list.canScrollBackward } }
    val names = shownNames(devices)
    // The rows and their labels come from one read, so they always fit together (#699).
    val shown = entries
    val days = dayLabels(shown)
    Column(modifier.fillMaxSize(), horizontalAlignment = Alignment.CenterHorizontally) {
        SettingsTopBar(
            title = stringResource(R.string.timeline_title),
            onBack = onBack,
            lifted = lifted,
            // Messages stay when it's cleared: with only those left there's nothing to clear.
            actions = {
                if (entries.any { it.kind != TimelineKind.MESSAGE }) ClearMenu(stringResource(R.string.timeline_action_clear_all)) { askClear = true }
            },
        )
        LazyColumn(
            state = list,
            modifier = Modifier.weight(1f).widthIn(max = PAGE_MAX_WIDTH).fillMaxWidth(),
            contentPadding = PaddingValues(bottom = 24.dp),
        ) {
            item(key = "filters", contentType = "filters") {
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    SearchBox(
                        query = search,
                        onQuery = { search = it },
                        label = stringResource(R.string.timeline_search),
                        modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp),
                    )
                    KindChips(kind) { kind = it }
                    if (devices.size > 1) {
                        ChipRow {
                            FilterChip(selected = deviceId == null, onClick = { deviceId = null }, label = { Text(stringResource(R.string.timeline_all_devices)) })
                            devices.forEach { device ->
                                FilterChip(
                                    selected = deviceId == device.id,
                                    onClick = { deviceId = device.id },
                                    label = { Text(names[device.id] ?: device.name) },
                                )
                            }
                        }
                    }
                }
            }
            if (shown.isEmpty()) {
                if (loaded != null) {
                    item(key = "nothing") {
                        val all = loaded == TimelineFilter(null, null, "")
                        NothingHere(
                            when {
                                all -> stringResource(R.string.timeline_empty)
                                filter.search.isEmpty() -> stringResource(R.string.timeline_none_of_kind)
                                else -> stringResource(R.string.timeline_no_match, filter.search)
                            },
                        )
                    }
                }
                return@LazyColumn
            }
            shown.forEachIndexed { index, entry ->
                val first = index == 0 || days[index - 1] != days[index]
                val last = index == shown.lastIndex || days[index + 1] != days[index]
                if (first) {
                    item(key = "day_${entry.id}", contentType = "day") { DayLabel(days[index]) }
                }
                item(key = entry.id, contentType = "entry") {
                    TimelineRow(
                        entry = entry,
                        first = first,
                        last = last,
                        devicePaired = devices.any { it.id == entry.deviceId },
                        source = source,
                        onOpenChat = onOpenChat,
                        // Gone from the list at once; the read that follows settles the rest.
                        onDelete = {
                            entries = entries.filterNot { it.id == entry.id }
                            source.delete(entry.id)
                        },
                    )
                }
            }
            if (hasMore) {
                item(key = "more") {
                    Box(Modifier.fillMaxWidth().padding(top = 16.dp), contentAlignment = Alignment.Center) {
                        OutlinedButton(
                            // A second tap while a page loads would add that page twice:
                            // a repeated key in this list crashes the app (#907, #918).
                            enabled = !loadingMore,
                            onClick = {
                                loadingMore = true
                                val asked = filter
                                scope.launch {
                                    try {
                                        val next = source.page(asked.kind, asked.deviceId, asked.search.ifEmpty { null }, entries.size.toUInt())
                                        if (next != null && loaded == asked) {
                                            entries = appendTimelinePage(entries, next.items)
                                            hasMore = next.hasMore
                                        }
                                    } finally {
                                        loadingMore = false
                                    }
                                }
                            },
                        ) { Text(stringResource(R.string.timeline_action_load_more)) }
                    }
                }
            }
        }
    }
    if (askClear) {
        ConfirmDialog(
            title = stringResource(R.string.timeline_clear_title),
            text = stringResource(R.string.timeline_clear_text),
            confirm = stringResource(R.string.data_action_clear),
            onConfirm = {
                askClear = false
                source.clear()
            },
            onDismiss = { askClear = false },
        )
    }
}

/** The page's menu, whose one row asks before it clears. */
@Composable
internal fun ClearMenu(label: String, onClear: () -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        IconButton(onClick = { open = true }) {
            Icon(painterResource(NectarIcons.MoreVertical), contentDescription = stringResource(R.string.home_more_options))
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }, shape = MaterialTheme.shapes.small, border = cardBorder()) {
            DropdownMenuItem(
                text = { Text(label) },
                onClick = {
                    open = false
                    onClear()
                },
            )
        }
    }
}

@Composable
private fun ChipRow(content: @Composable () -> Unit) {
    Row(
        modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp).selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) { content() }
}

@Composable
private fun KindChips(selected: TimelineKind?, onSelect: (TimelineKind?) -> Unit) {
    val kinds = listOf(
        null to R.string.timeline_filter_all,
        TimelineKind.FILE to R.string.timeline_filter_files,
        TimelineKind.CLIP to R.string.timeline_filter_clips,
        TimelineKind.LINK to R.string.timeline_filter_links,
        TimelineKind.PHOTO to R.string.timeline_filter_photos,
        TimelineKind.RECORDING to R.string.timeline_filter_recordings,
        TimelineKind.SESSION to R.string.timeline_filter_sessions,
        TimelineKind.MESSAGE to R.string.timeline_filter_notes,
    )
    ChipRow {
        kinds.forEach { (kind, label) ->
            FilterChip(selected = kind == selected, onClick = { onSelect(kind) }, label = { Text(stringResource(label)) })
        }
    }
}

@Composable
private fun DayLabel(day: String) {
    Text(
        labelText(day),
        style = labelStyle(day, MaterialTheme.typography.labelLarge),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(start = 20.dp, end = 16.dp, top = 16.dp, bottom = 8.dp).semantics { heading() },
    )
}

@Composable
private fun dayLabels(entries: List<TimelineEntry>): List<String> {
    val today = stringResource(R.string.timeline_today)
    val yesterday = stringResource(R.string.timeline_yesterday)
    return remember(entries, today, yesterday) { timelineDayLabels(entries, today, yesterday) }
}

@Composable
private fun TimelineRow(
    entry: TimelineEntry,
    first: Boolean,
    last: Boolean,
    devicePaired: Boolean,
    source: TimelineSource,
    onOpenChat: (String) -> Unit,
    onDelete: () -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val clipId = entry.refId.takeIf { entry.kind == TimelineKind.CLIP && entry.clipAvailable }
    val isPicture = clipId != null && isPictureClip(entry)
    val picture = clipPicture(clipId.takeIf { isPicture }, source.loadClipImage)
    val isFile = entry.kind == TimelineKind.FILE || entry.kind == TimelineKind.PHOTO || entry.kind == TimelineKind.RECORDING
    val onPhone by produceState(initialValue = entry.target.startsWith("content://"), entry.target, isFile) {
        if (isFile && entry.target.isNotEmpty() && !entry.target.startsWith("content://")) {
            value = withContext(Dispatchers.IO) { File(entry.target).exists() }
        }
    }
    val hidden = remember(entry.id, entry.title, entry.target) { isSecretEntry(entry) }
    var revealed by remember(entry.id) { mutableStateOf(false) }
    val concealed = hidden && !revealed
    var saved by remember(entry.id) { mutableStateOf(false) }

    fun copy() {
        when (entry.kind) {
            TimelineKind.CLIP -> clipId?.let(source.copyClip)
            TimelineKind.LINK -> PhoneClipboard.write(context, entry.target.ifEmpty { entry.title })
            TimelineKind.MESSAGE -> PhoneClipboard.write(context, entry.detail)
            else -> Unit
        }
    }

    val canOpen = entry.kind == TimelineKind.LINK || (isFile && onPhone)
    val canCopy = clipId != null || entry.kind == TimelineKind.LINK || entry.kind == TimelineKind.MESSAGE
    val canChat = entry.kind == TimelineKind.MESSAGE && devicePaired
    val openLabel = stringResource(R.string.timeline_action_open)
    val copyLabel = stringResource(R.string.timeline_action_copy)
    val chatLabel = stringResource(R.string.action_chat)
    val showLabel = stringResource(R.string.clipboard_preview_reveal)
    // What a tap does: the one thing it's most likely for.
    val tap: RowMenuItem? = when {
        concealed -> RowMenuItem(showLabel) { revealed = true }
        canOpen -> RowMenuItem(openLabel) { openTimelineTarget(context, entry) }
        canChat -> RowMenuItem(chatLabel) { onOpenChat(entry.deviceId) }
        canCopy -> RowMenuItem(copyLabel) { copy() }
        else -> null
    }

    val menu = buildList {
        if (canOpen) add(RowMenuItem(openLabel) { openTimelineTarget(context, entry) })
        if (hidden) {
            val label = if (revealed) stringResource(R.string.clipboard_preview_hide) else showLabel
            add(RowMenuItem(label) { revealed = !revealed })
        }
        if (isFile && (entry.incoming || onPhone)) {
            add(
                RowMenuItem(stringResource(R.string.timeline_action_folder)) {
                    if (entry.incoming) {
                        // Download/Nectarlink, in the file manager picked in Settings (#1162).
                        ReceivedFolder.open(context)
                    } else {
                        runCatching {
                            context.startActivity(Intent(DownloadManager.ACTION_VIEW_DOWNLOADS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                        }
                    }
                },
            )
        }
        if (canCopy) add(RowMenuItem(copyLabel) { copy() })
        if (isPicture && clipId != null) {
            add(
                RowMenuItem(stringResource(if (saved) R.string.clipboard_history_saved else R.string.clipboard_history_save), enabled = !saved) {
                    scope.launch {
                        val mime = entry.detail.takeIf { it.startsWith("image/", ignoreCase = true) }
                        saved = runCatching { source.saveClipImage(clipId, mime, entry.timestamp) }.getOrDefault(false)
                        Toast.makeText(context, if (saved) R.string.clipboard_saved_to_photos else R.string.clipboard_save_failed, Toast.LENGTH_SHORT).show()
                    }
                },
            )
        }
        val sendsAgain = devicePaired && (clipId != null || entry.kind == TimelineKind.LINK || (isFile && onPhone))
        if (sendsAgain) add(RowMenuItem(stringResource(R.string.timeline_action_send_again)) { source.resend(entry) })
        if (canChat) add(RowMenuItem(chatLabel) { onOpenChat(entry.deviceId) })
        add(RowMenuItem(stringResource(R.string.timeline_action_remove), onClick = onDelete))
    }

    // A message written here says how far it got, in the chat's own words.
    val direction = when (if (entry.kind == TimelineKind.MESSAGE && !entry.incoming) noteState(entry.target) else NoteState.Sent) {
        NoteState.Waiting -> stringResource(R.string.chat_state_waiting)
        NoteState.Failed -> stringResource(R.string.chat_state_failed)
        NoteState.Sent -> clipDirection(entry.incoming, entry.deviceName)
    }
    HistoryItemRow(
        icon = timelineIcon(entry),
        title = if (concealed) stringResource(R.string.clip_hidden) else timelineTitle(entry),
        meta = listOfNotNull(
            direction,
            // The day is over the group: only the time is left to say.
            DateUtils.formatDateTime(context, entry.timestamp * 1000L, DateUtils.FORMAT_SHOW_TIME),
            entry.sizeBytes.toLong().takeIf { it > 0 }?.let { FileSizes.short(context, it) },
            entry.durationSecs.toLong().takeIf { it > 0 }?.let { DateUtils.formatElapsedTime(it) },
            timelineFileNote(entry),
            if (concealed) stringResource(R.string.clip_hidden_hint) else null,
        ).joinToString(" · "),
        titleLines = if (entry.kind == TimelineKind.CLIP || entry.kind == TimelineKind.MESSAGE) 3 else 1,
        first = first,
        last = last,
        menu = menu,
        onClick = tap?.onClick,
        onClickLabel = tap?.label,
        picture = picture,
        modifier = Modifier.padding(horizontal = 16.dp),
    )
}
