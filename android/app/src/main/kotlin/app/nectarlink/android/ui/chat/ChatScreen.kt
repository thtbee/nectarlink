// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.chat

import android.graphics.BitmapFactory
import android.media.ThumbnailUtils
import android.net.Uri
import android.os.Build
import android.util.LruCache
import android.util.Size
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.derivedStateOf
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import app.nectarlink.android.files.ANY_FILE
import app.nectarlink.android.files.FileSizes
import app.nectarlink.android.files.pick
import app.nectarlink.android.ui.kit.Button
import app.nectarlink.android.ui.kit.ConfirmDialog
import app.nectarlink.android.ui.kit.PAGE_MAX_WIDTH
import app.nectarlink.android.ui.kit.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.chat.ChatNotifications
import app.nectarlink.android.clipboard.PhoneClipboard
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.home.openTimelineFile
import app.nectarlink.android.ui.home.queueReason
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.home.shareTimelineFile
import app.nectarlink.android.ui.home.timelineDayLabel
import app.nectarlink.android.ui.kit.ToolTitle
import app.nectarlink.android.ui.kit.cardBorder
import app.nectarlink.android.ui.theme.LocalGraphiteTheme
import app.nectarlink.android.ui.theme.Motion
import app.nectarlink.android.ui.theme.glassModalContainerColor
import app.nectarlink.core.TransferStatus
import java.io.File
import java.io.InputStream
import java.util.Date
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** How many entries the chat reads at first, and how many more each time it's asked. */
private const val NOTES_STEP = 250

/** Keeps the chat's box when Android makes the screen anew. */
private val DraftSaver: Saver<ChatDraft, Any> = listSaver(
    save = { listOf(it.text, it.editing, it.kept) },
    restore = { (text, editing, kept) -> ChatDraft(text.orEmpty(), editing, kept.orEmpty()) },
)

/**
 * The chat with one paired device (#698): notes typed here show there and
 * the other way round, oldest at the top, with the files, photos and
 * recordings sent between the two among them. What the other device sent
 * sits on the left, this phone's on the right; a tap on a note copies,
 * changes or deletes it, one on a file opens, shares or removes it. Pictures
 * open in a viewer here and videos play here (#766). What's written or sent
 * while the device is away shows as waiting, and goes once it connects.
 */
@Composable
fun ChatScreen(
    device: Device,
    core: Core,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val revision by core.timelineRevision.collectAsStateWithLifecycle()
    val unsupported by core.chatUnsupported.collectAsStateWithLifecycle()
    var limit by remember(device.id) { mutableIntStateOf(NOTES_STEP) }
    var itemsRead by remember(device.id) { mutableStateOf<List<ChatItem>>(emptyList()) }
    var hasMore by remember(device.id) { mutableStateOf(false) }
    var loaded by remember(device.id) { mutableStateOf(false) }

    val sends by remember(core, device.id) {
        core.state.map { state ->
            val paused = state.transfers.filter { it.status is TransferStatus.Paused }.mapTo(HashSet()) { it.id }
            queuedSends(state.sendQueue, device.id, paused)
        }.distinctUntilChanged()
    }.collectAsStateWithLifecycle(emptyList())
    // Files added, sent or taken out: the chat is read again. How far they got is not.
    val sendList = sends.map { it.transferId to it.queued?.files }
    LaunchedEffect(device.id, revision, limit, sendList) {
        // The queue as it was before the read: a send goes on the timeline before it leaves
        // the queue, so one that's through meanwhile is in one of the two. Until it's read,
        // the chat stays as it is, and nothing blinks.
        val queued = sends
        val read = core.chatEntries(device.id, limit) ?: return@LaunchedEffect
        itemsRead = chatItems(read.first, device.id, queued)
        hasMore = read.second
        loaded = true
    }
    val items = remember(itemsRead, sends) { withProgress(itemsRead, sends) }

    // On screen while the app is in front: no notification for this chat, and none left over.
    val lifecycleOwner = LocalLifecycleOwner.current
    DisposableEffect(lifecycleOwner, device.id) {
        val observer = LifecycleEventObserver { _, event ->
            when (event) {
                Lifecycle.Event.ON_RESUME -> {
                    ChatNotifications.onScreen = device.id
                    ChatNotifications.cancel(context, device.id)
                }
                Lifecycle.Event.ON_PAUSE -> if (ChatNotifications.onScreen == device.id) ChatNotifications.onScreen = null
                else -> Unit
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        if (lifecycleOwner.lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) {
            ChatNotifications.onScreen = device.id
            ChatNotifications.cancel(context, device.id)
        }
        onDispose {
            lifecycleOwner.lifecycle.removeObserver(observer)
            if (ChatNotifications.onScreen == device.id) ChatNotifications.onScreen = null
        }
    }

    // Known from what it offered when it connected, or from a note it turned down.
    val tooOld = device.id in unsupported || (device.online && !core.chatOffered(device.id))
    var draft by rememberSaveable(device.id, stateSaver = DraftSaver) { mutableStateOf(ChatDraft()) }
    val editingId = draft.editing
    val editingNote = editingId?.let { id -> items.firstOrNull { it is ChatNote && it.noteId == id } as ChatNote? }
    val block = composerBlock(online = device.online, tooOld = tooOld, editing = editingNote)
    var sending by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf<ChatNote?>(null) }
    var selecting by remember { mutableStateOf<ChatNote?>(null) }
    // The pictures in the viewer and the one shown, or the video playing.
    var viewing by remember(device.id) { mutableStateOf<Pair<List<ChatAttachment>, Int>?>(null) }
    var playing by remember(device.id) { mutableStateOf<ChatAttachment?>(null) }

    // The note being changed is gone (deleted on the other device): nothing left to change.
    LaunchedEffect(items, loaded) {
        val id = draft.editing ?: return@LaunchedEffect
        if (loaded && items.none { it is ChatNote && it.noteId == id }) draft = draft.stopEditing()
    }

    val listState = rememberLazyListState()
    // The newest item, at the bottom, stays in view as messages and files arrive, unless
    // someone reads further up: then a button says there's something new.
    val newest = items.lastOrNull()
    val atEnd by remember { derivedStateOf { listState.firstVisibleItemIndex <= 2 } }
    var seenNewest by remember(device.id) { mutableStateOf<ChatItem?>(null) }
    var moreBelow by remember(device.id) { mutableStateOf(false) }
    // The last message that came in while the chat was open, for TalkBack to read out.
    var arrived by remember(device.id) { mutableStateOf<ChatNote?>(null) }
    LaunchedEffect(newest?.key) {
        val before = seenNewest
        seenNewest = newest
        if (before != null && newest is ChatNote && newest.incoming && newest.timestamp >= before.timestamp) arrived = newest
        when (chatArrival(before, newest, items, atEnd)) {
            ChatArrival.FOLLOW -> listState.animateScrollToItem(0)
            ChatArrival.TELL -> moreBelow = true
            ChatArrival.STAY -> Unit
        }
    }
    LaunchedEffect(atEnd) { if (atEnd) moreBelow = false }

    fun send() {
        val text = noteText(draft.text)
        if (!sendable(text) || sending) return
        val editing = draft.editing
        sending = true
        scope.launch {
            val ok = if (editing != null) {
                core.editChat(device.id, editing, text)
            } else {
                core.sendChat(device.id, text)
            }
            sending = false
            // What was typed while it was on its way is the next message.
            if (ok) draft = draft.arrived(editing, text)
        }
    }

    var askClear by remember { mutableStateOf(false) }
    Column(modifier = modifier.fillMaxSize(), horizontalAlignment = Alignment.CenterHorizontally) {
        ChatHeader(
            device = device,
            onBack = onBack,
            onClear = if (items.any { it is ChatNote }) ({ askClear = true }) else null,
        )
        Box(Modifier.weight(1f).widthIn(max = PAGE_MAX_WIDTH).fillMaxWidth()) {
            if (loaded && items.isEmpty()) {
                Text(
                    stringResource(R.string.chat_empty, device.name),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.align(Alignment.Center).padding(horizontal = 32.dp),
                )
            }
            val todayLabel = stringResource(R.string.timeline_today)
            val yesterdayLabel = stringResource(R.string.timeline_yesterday)
            val timeFormat = remember(context) { android.text.format.DateFormat.getTimeFormat(context) }
            // Bottom up: the newest note is the first item, so the list opens at it
            // and stays there while the keyboard opens.
            LazyColumn(
                state = listState,
                reverseLayout = true,
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(horizontal = 16.dp, vertical = 12.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                for (index in items.indices.reversed()) {
                    val chatItem = items[index]
                    if (chatItem is ChatAttachment) {
                        item(key = chatItem.key, contentType = "file") {
                            AttachmentBubble(
                                attachment = chatItem,
                                deviceName = device.name,
                                time = timeFormat.format(Date(chatItem.timestamp * 1000L)),
                                onView = {
                                    scope.launch {
                                        val pictures = withContext(Dispatchers.IO) { chatPictures(items, ::onThisPhone) }
                                        val at = pictures.indexOfFirst { it.entryId == chatItem.entryId }
                                        if (at >= 0) viewing = pictures to at
                                    }
                                },
                                onPlay = { playing = chatItem },
                                onAction = { action ->
                                    val target = chatItem.singleTarget
                                    when (action) {
                                        AttachmentAction.Open ->
                                            if (target != null) openTimelineFile(context, chatItem.kind, target)
                                        AttachmentAction.Share ->
                                            if (target != null) shareTimelineFile(context, chatItem.kind, target)
                                        AttachmentAction.Remove -> core.deleteTimelineEntry(chatItem.entryId)
                                        AttachmentAction.Cancel -> chatItem.queued?.let { core.cancelQueueItem(it.id) }
                                    }
                                },
                                onCancel = { core.cancelQueueItem(it) },
                                onCancelFile = { id, file, name -> core.cancelQueuedFile(id, file, name) },
                                onRetry = { core.retryQueueItem(it) },
                                onResume = { core.resumeTransfer(it) },
                            )
                        }
                    }
                    val note = chatItem as? ChatNote
                    if (note != null) item(key = note.key, contentType = "note") {
                        NoteBubble(
                            note = note,
                            deviceName = device.name,
                            time = timeFormat.format(Date(note.timestamp * 1000L)),
                            online = device.online,
                            actions = noteActions(note, online = device.online, tooOld = tooOld),
                            onAction = { action ->
                                when (action) {
                                    NoteAction.Copy -> PhoneClipboard.write(context, note.text)
                                    NoteAction.Select -> selecting = note
                                    NoteAction.Retry -> core.retryChat(device.id, note.noteId)
                                    NoteAction.Edit -> draft = draft.edit(note.noteId, note.text)
                                    NoteAction.Delete -> deleting = note
                                }
                            },
                        )
                    }
                    if (startsDay(items, index)) {
                        item(key = "day_${chatItem.key}", contentType = "day") {
                            Text(
                                timelineDayLabel(chatItem.timestamp, todayLabel, yesterdayLabel),
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(top = 10.dp, bottom = 4.dp)
                                    .semantics { heading() },
                                textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                            )
                        }
                    }
                }
                if (hasMore) {
                    item(key = "earlier", contentType = "earlier") {
                        Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                            TextButton(onClick = { limit += NOTES_STEP }) {
                                Text(stringResource(R.string.chat_earlier))
                            }
                        }
                    }
                }
            }
            androidx.compose.animation.AnimatedVisibility(
                visible = moreBelow,
                enter = fadeIn(Motion.fade(Motion.FAST)),
                exit = fadeOut(Motion.fade(Motion.FAST)),
                modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 8.dp),
            ) {
                Button(onClick = {
                    moreBelow = false
                    scope.launch { listState.animateScrollToItem(0) }
                }) {
                    Icon(painterResource(NectarIcons.ArrowDown), contentDescription = null, modifier = Modifier.size(NectarIconSize.Sm))
                    Spacer(Modifier.width(6.dp))
                    Text(stringResource(R.string.chat_new_below))
                }
            }
            val spoken = arrived?.let {
                stringResource(R.string.chat_note_from, device.name, timeFormat.format(Date(it.timestamp * 1000L)), it.text)
            }
            Box(
                Modifier.size(1.dp).semantics {
                    liveRegion = LiveRegionMode.Polite
                    contentDescription = spoken.orEmpty()
                },
            )
        }
        Composer(
            device = device,
            draft = draft.text,
            onDraft = { draft = draft.copy(text = it) },
            editing = editingId != null,
            onCancelEdit = { draft = draft.stopEditing() },
            block = block,
            waits = !device.online && block == null,
            sending = sending,
            onSend = ::send,
            canAttach = canAttach(device.online, device.isAndroid, device::has),
            onAttach = { uris -> core.sendFiles(device.id, uris) },
        )
    }

    viewing?.let { (pictures, at) ->
        ChatPictureViewer(pictures = pictures, startIndex = at, deviceName = device.name, onDismiss = { viewing = null })
    }
    playing?.let { video ->
        ChatVideoPlayer(video = video, deviceName = device.name, onDismiss = { playing = null })
    }

    if (askClear) {
        ConfirmDialog(
            title = stringResource(R.string.chat_clear_title),
            text = listOfNotNull(
                stringResource(R.string.chat_clear_text, device.name),
                if (items.any { it is ChatNote && it.state == NoteState.Waiting }) stringResource(R.string.chat_clear_waiting) else null,
            ).joinToString(" "),
            confirm = stringResource(R.string.chat_clear),
            onConfirm = {
                askClear = false
                draft = draft.stopEditing()
                core.clearChat(device.id)
            },
            onDismiss = { askClear = false },
        )
    }

    selecting?.let { note -> SelectTextDialog(note.text, onDismiss = { selecting = null }) }

    deleting?.let { note ->
        AlertDialog(
            onDismissRequest = { deleting = null },
            containerColor = glassModalContainerColor(),
            title = { Text(stringResource(R.string.chat_delete_title)) },
            text = {
                Text(
                    stringResource(
                        when {
                            note.state != NoteState.Sent -> R.string.chat_delete_text_waiting
                            device.online -> R.string.chat_delete_text
                            else -> R.string.chat_delete_text_offline
                        },
                        device.name,
                    ),
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    deleting = null
                    if (editingId == note.noteId) draft = draft.stopEditing()
                    core.deleteChat(device.id, note.noteId)
                }) { Text(stringResource(R.string.chat_action_delete)) }
            },
            dismissButton = {
                TextButton(onClick = { deleting = null }) { Text(stringResource(R.string.action_cancel)) }
            },
        )
    }
}

@Composable
private fun ChatHeader(device: Device, onBack: () -> Unit, onClear: (() -> Unit)?) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(start = 16.dp, top = 12.dp, end = 16.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconButton(onClick = onBack) {
            Icon(
                painter = painterResource(NectarIcons.Back),
                contentDescription = stringResource(R.string.action_back),
            )
        }
        Spacer(Modifier.width(4.dp))
        ToolTitle(
            tool = stringResource(R.string.action_chat),
            deviceName = device.name,
            online = device.online,
            modifier = Modifier.weight(1f),
        )
        if (onClear != null) {
            var menuOpen by remember { mutableStateOf(false) }
            Box {
                IconButton(onClick = { menuOpen = true }) {
                    Icon(painterResource(NectarIcons.MoreVertical), contentDescription = stringResource(R.string.home_more_options))
                }
                DropdownMenu(expanded = menuOpen, onDismissRequest = { menuOpen = false }, shape = MaterialTheme.shapes.small, border = cardBorder()) {
                    DropdownMenuItem(
                        text = { Text(stringResource(R.string.chat_clear)) },
                        onClick = {
                            menuOpen = false
                            onClear()
                        },
                    )
                }
            }
        }
    }
}

/** Round, with a small corner towards whoever wrote it; Graphite's is square all round. */
@Composable
private fun bubbleShape(mine: Boolean): Shape = when {
    LocalGraphiteTheme.current -> RoundedCornerShape(4.dp)
    mine -> RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp, bottomStart = 20.dp, bottomEnd = 6.dp)
    else -> RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp, bottomStart = 6.dp, bottomEnd = 20.dp)
}

/** Longer than a note takes to a connected device: until then it doesn't show as waiting. */
private const val SHOW_WAITING_AFTER_MS = 2_000L

/** How long the copy button shows that it copied. */
private const val SHOW_COPIED_MS = 1_500L

/**
 * A note, with its time and a small copy button under the text. A clock before the time says it
 * still waits for the device. TalkBack reads the note as one and finds the button beside it.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun NoteBubble(
    note: ChatNote,
    deviceName: String,
    time: String,
    online: Boolean,
    actions: List<NoteAction>,
    onAction: (NoteAction) -> Unit,
) {
    val mine = !note.incoming
    var menuOpen by remember { mutableStateOf(false) }
    // Connected, it's there in a moment: a clock would only flash.
    var late by remember(note.state, online) { mutableStateOf(false) }
    LaunchedEffect(note.state, online) {
        if (note.state == NoteState.Waiting && online) {
            delay(SHOW_WAITING_AFTER_MS)
            late = true
        }
    }
    val failed = note.state == NoteState.Failed
    val waiting = note.state == NoteState.Waiting && (!online || late)
    val stateText = when {
        failed -> stringResource(R.string.chat_state_failed)
        waiting -> stringResource(R.string.chat_state_waiting)
        else -> null
    }
    val said = if (mine) {
        stringResource(R.string.chat_note_mine, time, note.text)
    } else {
        stringResource(R.string.chat_note_from, deviceName, time, note.text)
    }
    val described = listOfNotNull(said, stateText).joinToString(". ")
    val optionsLabel = stringResource(R.string.chat_note_options)
    val shape = bubbleShape(mine)
    Box(Modifier.fillMaxWidth()) {
        Box(
            modifier = Modifier
                .fillMaxWidth(0.82f)
                .align(if (mine) Alignment.CenterEnd else Alignment.CenterStart),
            contentAlignment = if (mine) Alignment.CenterEnd else Alignment.CenterStart,
        ) {
            Surface(
                shape = shape,
                border = cardBorder(),
                color = if (mine) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surfaceContainerHigh,
                contentColor = if (mine) MaterialTheme.colorScheme.onPrimaryContainer else MaterialTheme.colorScheme.onSurface,
                modifier = Modifier
                    .combinedClickable(
                        onClickLabel = optionsLabel,
                        onLongClickLabel = optionsLabel,
                        onLongClick = { menuOpen = true },
                        onClick = { menuOpen = true },
                    )
                    .semantics { contentDescription = described },
            ) {
                Box {
                    // Read as the description above, all in one.
                    Column(
                        Modifier
                            .padding(start = 14.dp, end = 14.dp, top = 9.dp, bottom = 7.dp)
                            .clearAndSetSemantics { },
                    ) {
                        Text(note.text, style = MaterialTheme.typography.bodyLarge)
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            // The rest of the line is the copy button's.
                            modifier = Modifier.align(Alignment.End).padding(top = 2.dp, end = 22.dp),
                        ) {
                            val quiet = if (failed) MaterialTheme.colorScheme.error else LocalContentColor.current.copy(alpha = 0.72f)
                            androidx.compose.animation.AnimatedVisibility(
                                visible = waiting || failed,
                                enter = fadeIn(Motion.fade(Motion.FAST)),
                                exit = fadeOut(Motion.fade(Motion.FAST)),
                            ) {
                                Icon(
                                    painter = painterResource(if (failed) NectarIcons.Pref.Warning else NectarIcons.Schedule),
                                    contentDescription = null,
                                    tint = quiet,
                                    modifier = Modifier.padding(end = 4.dp).size(12.dp),
                                )
                            }
                            Text(
                                if (failed) "$stateText · $time" else time,
                                style = MaterialTheme.typography.labelSmall,
                                color = quiet,
                            )
                        }
                    }
                    CopyButton(
                        onCopy = { onAction(NoteAction.Copy) },
                        modifier = Modifier.align(Alignment.BottomEnd),
                    )
                }
            }
            DropdownMenu(expanded = menuOpen, onDismissRequest = { menuOpen = false }, shape = MaterialTheme.shapes.small, border = cardBorder()) {
                actions.forEach { action ->
                    DropdownMenuItem(
                        text = {
                            Text(
                                stringResource(
                                    when (action) {
                                        NoteAction.Copy -> R.string.chat_action_copy
                                        NoteAction.Select -> R.string.chat_action_select
                                        NoteAction.Retry -> R.string.send_queue_retry
                                        NoteAction.Edit -> R.string.chat_action_edit
                                        NoteAction.Delete -> R.string.chat_action_delete
                                    },
                                ),
                            )
                        },
                        onClick = {
                            menuOpen = false
                            onAction(action)
                        },
                    )
                }
            }
        }
    }
}

/**
 * Copies a note: a small icon in the bubble's corner, on the line with the time, with a touch
 * area of 48 dp around it that reaches up into the text's last line. It turns into a check for a
 * moment once pressed.
 */
@Composable
private fun CopyButton(onCopy: () -> Unit, modifier: Modifier = Modifier) {
    var copies by remember { mutableIntStateOf(0) }
    var copied by remember { mutableStateOf(false) }
    LaunchedEffect(copies) {
        if (copies == 0) return@LaunchedEffect
        copied = true
        delay(SHOW_COPIED_MS)
        copied = false
    }
    val label = stringResource(R.string.chat_action_copy)
    val done = stringResource(R.string.clipboard_history_copied)
    Box(
        contentAlignment = Alignment.BottomEnd,
        modifier = modifier
            .size(48.dp)
            .clip(CircleShape)
            .clickable(role = Role.Button) {
                onCopy()
                copies += 1
            }
            .semantics {
                contentDescription = label
                if (copied) stateDescription = done
            },
    ) {
        Crossfade(copied, animationSpec = Motion.fade(Motion.FAST), label = "copied") { on ->
            Icon(
                painter = painterResource(if (on) NectarIcons.Check else NectarIcons.Copy),
                contentDescription = null,
                tint = LocalContentColor.current.copy(alpha = 0.6f),
                modifier = Modifier.padding(end = 12.dp, bottom = 8.dp).size(14.dp),
            )
        }
    }
}

/** A note's text, to select and copy a part of. */
@Composable
private fun SelectTextDialog(text: String, onDismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = glassModalContainerColor(),
        title = { Text(stringResource(R.string.chat_action_select)) },
        text = {
            SelectionContainer(Modifier.verticalScroll(rememberScrollState())) {
                Text(text, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.fillMaxWidth())
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) { Text(stringResource(R.string.action_done)) }
        },
    )
}

/**
 * A file, photo or recording in the chat, with its name and size. A picture
 * or video on this phone shows large; a tap opens a picture in the viewer and
 * plays a video here (#766). Anything else shows an icon, and a tap opens,
 * shares or removes it. A long press always offers those.
 *
 * One still in the send queue looks the same and says how it stands, with Cancel beside it.
 * Several files are listed under it until they begin to go, each with a Cancel of its own.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun AttachmentBubble(
    attachment: ChatAttachment,
    deviceName: String,
    time: String,
    onView: () -> Unit,
    onPlay: () -> Unit,
    onAction: (AttachmentAction) -> Unit,
    onCancel: (String) -> Unit,
    onCancelFile: (String, Int, String) -> Unit,
    onRetry: (String) -> Unit,
    onResume: (String) -> Unit,
) {
    val queued = attachment.queued
    val context = LocalContext.current
    val mine = !attachment.incoming
    val target = attachment.singleTarget
    val look = remember(attachment) { attachmentLook(attachment) }
    val onPhone by produceState(initialValue = target?.startsWith("content://") == true, target) {
        if (target != null && !target.startsWith("content://")) {
            value = withContext(Dispatchers.IO) { File(target).exists() }
        }
    }
    val thumbnail by produceState(
        initialValue = target?.let { thumbnailCache.get(it) },
        target,
        onPhone,
        look,
    ) {
        if (value != null || target == null || !onPhone) return@produceState
        if (look != AttachmentLook.Image && look != AttachmentLook.Video) return@produceState
        val loaded = loadThumbnail(context, target, look)
        if (loaded != null) thumbnailCache.put(target, loaded)
        value = loaded
    }
    var menuOpen by remember { mutableStateOf(false) }
    val size = if (attachment.sizeBytes > 0) FileSizes.short(context, attachment.sizeBytes) else null
    val missing = when {
        queued != null -> queuedText(queued)
        // Sent from here: what went out may have been a copy made for the wait, gone since.
        onPhone || mine -> null
        else -> stringResource(R.string.chat_file_missing)
    }
    val failed = queued?.state == SendState.Failed
    val meta = if (failed) missing.orEmpty() else listOfNotNull(size, missing).joinToString(" · ")
    val summary = listOfNotNull(attachment.name, size, missing).joinToString(", ")
    val progress by animateFloatAsState(queued?.progress ?: 0f, Motion.standard<Float>(), label = "sent")
    val described = if (mine) {
        stringResource(R.string.chat_note_mine, time, summary)
    } else {
        stringResource(R.string.chat_note_from, deviceName, time, summary)
    }
    val optionsLabel = stringResource(R.string.chat_file_options)
    val tap = attachmentTap(look, onPhone = onPhone && target != null)
    val tapLabel = when (tap) {
        AttachmentTap.View -> stringResource(R.string.chat_view_picture)
        AttachmentTap.Play -> stringResource(R.string.chat_play_video)
        AttachmentTap.Menu -> optionsLabel
    }
    val shape = bubbleShape(mine)
    // Its name, and its size and time under it.
    val details: @Composable (Modifier) -> Unit = { detailsModifier ->
        Column(detailsModifier) {
            Text(
                attachment.name,
                style = MaterialTheme.typography.bodyMedium,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (meta.isNotEmpty()) {
                    Text(
                        meta,
                        style = MaterialTheme.typography.labelSmall,
                        color = if (failed) MaterialTheme.colorScheme.error else LocalContentColor.current.copy(alpha = 0.72f),
                        maxLines = if (failed) 3 else 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                    Spacer(Modifier.width(8.dp))
                }
                Text(
                    time,
                    style = MaterialTheme.typography.labelSmall,
                    color = LocalContentColor.current.copy(alpha = 0.72f),
                )
            }
        }
    }
    val barColor = MaterialTheme.colorScheme.primary
    Column(Modifier.fillMaxWidth(), horizontalAlignment = if (mine) Alignment.End else Alignment.Start) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            // Before the bubble, on the side that's free: it moves nothing when it goes.
            if (queued != null) SendButtons(queued, attachment.name, onCancel, onRetry, onResume)
            Box(
                modifier = if (queued != null) Modifier.weight(1f, fill = false) else Modifier.fillMaxWidth(0.82f),
                contentAlignment = if (mine) Alignment.CenterEnd else Alignment.CenterStart,
            ) {
                Surface(
                    shape = shape,
                    border = cardBorder(),
                    color = if (mine) MaterialTheme.colorScheme.primaryContainer else MaterialTheme.colorScheme.surfaceContainerHigh,
                    contentColor = if (mine) MaterialTheme.colorScheme.onPrimaryContainer else MaterialTheme.colorScheme.onSurface,
                    modifier = Modifier
                        .drawWithContent {
                            drawContent()
                            if (queued?.progress != null) drawSent(progress, barColor)
                        }
                        .combinedClickable(
                            onClickLabel = tapLabel,
                            onLongClickLabel = optionsLabel,
                            onLongClick = { menuOpen = true },
                            onClick = {
                                when (tap) {
                                    AttachmentTap.View -> onView()
                                    AttachmentTap.Play -> onPlay()
                                    AttachmentTap.Menu -> menuOpen = true
                                }
                            },
                        )
                        .clearAndSetSemantics { contentDescription = described },
                ) {
                    val large = thumbnail
                    if (large != null && tap != AttachmentTap.Menu) {
                        // A picture or video on this phone, large.
                        Column(Modifier.width(LARGE_PREVIEW_DP.dp).padding(4.dp)) {
                            Box(contentAlignment = Alignment.Center) {
                                Image(
                                    bitmap = large,
                                    contentDescription = null,
                                    contentScale = ContentScale.Crop,
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .aspectRatio(previewRatio(large.width, large.height))
                                        .clip(RoundedCornerShape(16.dp)),
                                )
                                if (look == AttachmentLook.Video) {
                                    Box(
                                        modifier = Modifier
                                            .size(52.dp)
                                            .clip(RoundedCornerShape(26.dp))
                                            .background(Color.Black.copy(alpha = 0.6f)),
                                        contentAlignment = Alignment.Center,
                                    ) {
                                        Icon(
                                            painter = painterResource(NectarIcons.Play),
                                            contentDescription = null,
                                            tint = Color.White,
                                            modifier = Modifier.size(NectarIconSize.Lg),
                                        )
                                    }
                                }
                            }
                            details(Modifier.padding(start = 8.dp, end = 8.dp, top = 6.dp, bottom = 4.dp))
                        }
                    } else Row(
                        modifier = Modifier.padding(8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        val tile = Modifier.size(56.dp).clip(RoundedCornerShape(14.dp))
                        val image = thumbnail
                        if (image != null) {
                            Box(contentAlignment = Alignment.Center) {
                                Image(
                                    bitmap = image,
                                    contentDescription = null,
                                    contentScale = ContentScale.Crop,
                                    modifier = tile,
                                )
                                if (look == AttachmentLook.Video) {
                                    Box(
                                        modifier = Modifier
                                            .size(24.dp)
                                            .clip(RoundedCornerShape(12.dp))
                                            .background(Color.Black.copy(alpha = 0.55f)),
                                        contentAlignment = Alignment.Center,
                                    ) {
                                        Icon(
                                            painter = painterResource(NectarIcons.Play),
                                            contentDescription = null,
                                            tint = Color.White,
                                            modifier = Modifier.size(NectarIconSize.Xs),
                                        )
                                    }
                                }
                            }
                        } else {
                            Box(
                                modifier = tile.background(LocalContentColor.current.copy(alpha = 0.10f)),
                                contentAlignment = Alignment.Center,
                            ) {
                                Icon(
                                    painter = painterResource(if (look == AttachmentLook.Audio) NectarIcons.Music else NectarIcons.File),
                                    contentDescription = null,
                                    modifier = Modifier.size(NectarIconSize.Lg),
                                )
                            }
                        }
                        Spacer(Modifier.width(10.dp))
                        details(Modifier.weight(1f, fill = false).padding(end = 6.dp))
                    }
                }
                DropdownMenu(expanded = menuOpen, onDismissRequest = { menuOpen = false }, shape = MaterialTheme.shapes.small, border = cardBorder()) {
                    attachmentActions(onPhone = onPhone && target != null, queued = queued != null).forEach { action ->
                        DropdownMenuItem(
                            text = {
                                Text(
                                    stringResource(
                                        when (action) {
                                            AttachmentAction.Open -> R.string.timeline_action_open
                                            AttachmentAction.Share -> R.string.chat_action_share
                                            AttachmentAction.Remove -> R.string.chat_action_remove
                                            AttachmentAction.Cancel ->
                                                if (failed) R.string.chat_action_remove else R.string.action_cancel
                                        },
                                    ),
                                )
                            },
                            onClick = {
                                menuOpen = false
                                onAction(action)
                            },
                        )
                    }
                }
            }
        }
        if (queued != null && queued.files.isNotEmpty()) QueuedFiles(queued, onCancelFile)
    }
}

/** How files in the send queue stand, in words. */
@Composable
private fun queuedText(queued: QueuedSend): String = when (queued.state) {
    SendState.Waiting -> stringResource(R.string.chat_state_waiting)
    SendState.Sending -> stringResource(R.string.send_queue_sending)
    SendState.Paused -> stringResource(R.string.recorder_status_paused)
    SendState.Failed -> queued.reason?.let { queueReason(it) } ?: stringResource(R.string.chat_state_failed)
}

/** Cancel beside files that still have to go, and Retry or Resume when they don't go by themselves. */
@Composable
private fun SendButtons(
    queued: QueuedSend,
    name: String,
    onCancel: (String) -> Unit,
    onRetry: (String) -> Unit,
    onResume: (String) -> Unit,
) {
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    if (queued.state == SendState.Failed || queued.state == SendState.Paused) {
        val failed = queued.state == SendState.Failed
        IconButton(onClick = { if (failed) onRetry(queued.id) else onResume(queued.id) }) {
            Icon(
                painter = painterResource(if (failed) NectarIcons.Refresh else NectarIcons.Play),
                contentDescription = stringResource(if (failed) R.string.send_queue_retry else R.string.transfer_resume),
                tint = quiet,
                modifier = Modifier.size(NectarIconSize.Sm),
            )
        }
    }
    IconButton(onClick = { onCancel(queued.id) }) {
        Icon(
            painter = painterResource(NectarIcons.Close),
            contentDescription = when {
                queued.state == SendState.Failed -> stringResource(R.string.chat_action_remove)
                queued.fileCount > 1 -> stringResource(R.string.send_queue_cancel_all)
                else -> stringResource(R.string.chat_cancel_file, name)
            },
            tint = quiet,
            modifier = Modifier.size(NectarIconSize.Sm),
        )
    }
}

/** The files listed at first under a send of several, and how many more each time it's asked. */
private const val FEW_FILES = 3
private const val MORE_FILES = 20

/** The files of a send that waits, each with its own Cancel. */
@Composable
private fun QueuedFiles(queued: QueuedSend, onCancelFile: (String, Int, String) -> Unit) {
    var shown by remember(queued.id) { mutableIntStateOf(FEW_FILES) }
    Column(Modifier.fillMaxWidth(0.82f).padding(top = 2.dp), horizontalAlignment = Alignment.End) {
        queued.files.take(shown).forEachIndexed { index, name ->
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    name,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                IconButton(onClick = { onCancelFile(queued.id, index, name) }) {
                    Icon(
                        painter = painterResource(NectarIcons.Close),
                        contentDescription = stringResource(R.string.chat_cancel_file, name),
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.size(NectarIconSize.Xs),
                    )
                }
            }
        }
        if (queued.files.size > shown) {
            TextButton(onClick = { shown += MORE_FILES }) { Text(stringResource(R.string.timeline_action_load_more)) }
        } else if (queued.fileCount > queued.files.size) {
            Text(
                stringResource(R.string.whats_new_more, queued.fileCount - queued.files.size),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(end = 16.dp, top = 4.dp, bottom = 4.dp),
            )
        }
    }
}

/** A thin line along the bubble's bottom for how much went, drawn over it so it takes no room. */
private fun DrawScope.drawSent(progress: Float, color: Color) {
    val inset = 18.dp.toPx()
    val width = size.width - 2 * inset
    if (width <= 0f) return
    val y = size.height - 4.dp.toPx()
    val stroke = 2.dp.toPx()
    drawLine(color.copy(alpha = 0.2f), Offset(inset, y), Offset(inset + width, y), stroke, StrokeCap.Round)
    val done = width * progress.coerceIn(0f, 1f)
    if (done <= 0f) return
    // Filled from where reading starts.
    val start = if (layoutDirection == LayoutDirection.Rtl) size.width - inset else inset
    val end = if (layoutDirection == LayoutDirection.Rtl) start - done else start + done
    drawLine(color, Offset(start, y), Offset(end, y), stroke, StrokeCap.Round)
}

/** The composer's attach button: photos and videos from the photo picker, or any files. */
@Composable
private fun AttachButton(enabled: Boolean, onAttach: (List<Uri>) -> Unit) {
    val context = LocalContext.current
    var menuOpen by remember { mutableStateOf(false) }
    val pickMedia = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia()) { uris ->
        if (uris.isNotEmpty()) onAttach(uris)
    }
    val pickFiles = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isNotEmpty()) onAttach(uris)
    }
    Box {
        IconButton(onClick = { menuOpen = true }, enabled = enabled) {
            Icon(
                painter = painterResource(NectarIcons.Add),
                contentDescription = stringResource(R.string.chat_attach),
                modifier = Modifier.size(NectarIconSize.Lg),
            )
        }
        DropdownMenu(expanded = menuOpen, onDismissRequest = { menuOpen = false }, shape = MaterialTheme.shapes.small, border = cardBorder()) {
            DropdownMenuItem(
                text = { Text(stringResource(R.string.chat_attach_media)) },
                onClick = {
                    menuOpen = false
                    pickMedia.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo))
                },
            )
            DropdownMenuItem(
                text = { Text(stringResource(R.string.chat_attach_files)) },
                onClick = {
                    menuOpen = false
                    pickFiles.pick(context, ANY_FILE)
                },
            )
        }
    }
}

/** Thumbnails already made, by target, up to about 24 MB of them. */
private val thumbnailCache = object : LruCache<String, ImageBitmap>(24 * 1024) {
    override fun sizeOf(key: String, value: ImageBitmap): Int = (value.width * value.height * 4 / 1024).coerceAtLeast(1)
}

/** The longest side of a thumbnail, in pixels: sharp at the large preview's width. */
private const val THUMB_PX = 640

/** How wide a picture or video shows in the chat. */
private const val LARGE_PREVIEW_DP = 240

/** A file on this phone: a `content://` URI, or a path that's still there. */
private fun onThisPhone(target: String): Boolean = target.startsWith("content://") || File(target).exists()

/** A small picture of the image or video at [target] (a path or a `content://` URI), or null. */
private suspend fun loadThumbnail(
    context: android.content.Context,
    target: String,
    look: AttachmentLook,
): ImageBitmap? = withContext(Dispatchers.IO) {
    runCatching {
        val size = Size(THUMB_PX, THUMB_PX)
        val bitmap = if (target.startsWith("content://")) {
            val uri = Uri.parse(target)
            when {
                Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q -> context.contentResolver.loadThumbnail(uri, size, null)
                look == AttachmentLook.Image -> decodeSampled { context.contentResolver.openInputStream(uri) }
                else -> null
            }
        } else {
            val file = File(target)
            when {
                Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q -> if (look == AttachmentLook.Image) {
                    ThumbnailUtils.createImageThumbnail(file, size, null)
                } else {
                    ThumbnailUtils.createVideoThumbnail(file, size, null)
                }
                look == AttachmentLook.Image -> decodeSampled { file.inputStream() }
                else -> @Suppress("DEPRECATION") ThumbnailUtils.createVideoThumbnail(
                    file.path,
                    android.provider.MediaStore.Images.Thumbnails.MINI_KIND,
                )
            }
        }
        bitmap?.asImageBitmap()
    }.getOrNull()
}

/** An image decoded at about [THUMB_PX] on its longest side; [open] gives its bytes, once per read. */
private fun decodeSampled(open: () -> InputStream?): android.graphics.Bitmap? = decodeSampledWith(
    open = open,
    readBounds = { stream ->
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeStream(stream, null, bounds)
        bounds.outWidth to bounds.outHeight
    },
    decode = { stream, sample ->
        BitmapFactory.decodeStream(stream, null, BitmapFactory.Options().apply { inSampleSize = sample })
    },
)

/**
 * Two-pass sampled image decode: reads dimensions from a first stream, computes the power-of-two
 * sample size for [maxSide], and decodes from a fresh second stream. Returns null when either
 * stream is unavailable or the decoded bounds are non-positive.
 */
internal fun <T> decodeSampledWith(
    open: () -> InputStream?,
    readBounds: (InputStream) -> Pair<Int, Int>,
    decode: (InputStream, Int) -> T?,
    maxSide: Int = THUMB_PX,
): T? {
    val boundsStream = open() ?: return null
    val (width, height) = boundsStream.use(readBounds)
    if (width <= 0 || height <= 0) return null
    var sample = 1
    while (maxOf(width, height) / (sample * 2) >= maxSide) sample *= 2
    val imageStream = open() ?: return null
    return imageStream.use { decode(it, sample) }
}

@Composable
private fun Composer(
    device: Device,
    draft: String,
    onDraft: (String) -> Unit,
    editing: Boolean,
    onCancelEdit: () -> Unit,
    block: ComposerBlock?,
    waits: Boolean,
    sending: Boolean,
    onSend: () -> Unit,
    canAttach: Boolean,
    onAttach: (List<Uri>) -> Unit,
) {
    val over = charsOver(noteText(draft))
    // Down to the screen's edge, under the system's bar: the bar's room is inside it.
    Surface(color = MaterialTheme.colorScheme.surfaceContainer, modifier = Modifier.fillMaxWidth()) {
        Column(
            Modifier
                .wrapContentWidth(Alignment.CenterHorizontally)
                .widthIn(max = PAGE_MAX_WIDTH)
                .fillMaxWidth()
                .windowInsetsPadding(WindowInsets.navigationBars)
                .padding(start = 8.dp, end = 12.dp, top = 8.dp, bottom = 10.dp),
        ) {
            if (editing) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        stringResource(R.string.chat_editing),
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.primary,
                        modifier = Modifier.weight(1f).padding(start = 8.dp),
                    )
                    TextButton(onClick = onCancelEdit) { Text(stringResource(R.string.action_cancel)) }
                }
            }
            val reason = when (block) {
                ComposerBlock.Offline -> stringResource(R.string.chat_not_connected, device.name)
                ComposerBlock.TooOld -> stringResource(R.string.chat_too_old, device.name)
                null -> if (waits) stringResource(R.string.chat_waits, device.name) else null
            }
            // The last one, while it folds away.
            var line by remember { mutableStateOf(reason.orEmpty()) }
            LaunchedEffect(reason) { if (reason != null) line = reason }
            AnimatedVisibility(
                visible = reason != null,
                enter = fadeIn(Motion.fade(Motion.FAST)) + expandVertically(Motion.standard()),
                exit = fadeOut(Motion.fade(Motion.FAST)) + shrinkVertically(Motion.standard()),
            ) {
                Text(
                    reason ?: line,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(start = 8.dp, bottom = 6.dp),
                )
            }
            if (over > 0) {
                Text(
                    stringResource(R.string.chat_too_long, CHAT_MAX_CHARS),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.error,
                    modifier = Modifier.padding(start = 8.dp, bottom = 6.dp),
                )
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                AttachButton(enabled = canAttach && !editing, onAttach = onAttach)
                Spacer(Modifier.width(4.dp))
                val label = stringResource(R.string.chat_composer_label, device.name)
                OutlinedTextField(
                    value = draft,
                    onValueChange = onDraft,
                    // Always there to type in, also while the device is away: a note waits for it.
                    placeholder = { Text(stringResource(R.string.chat_composer_hint, device.name)) },
                    maxLines = 6,
                    isError = over > 0,
                    shape = if (LocalGraphiteTheme.current) RoundedCornerShape(3.dp) else RoundedCornerShape(24.dp),
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
                    modifier = Modifier
                        .weight(1f)
                        .heightIn(min = 52.dp)
                        .semantics { contentDescription = label },
                )
                Spacer(Modifier.width(8.dp))
                FilledIconButton(
                    onClick = onSend,
                    enabled = block == null && !sending && sendable(draft),
                    modifier = Modifier.size(48.dp),
                ) {
                    Icon(
                        painter = painterResource(NectarIcons.Send),
                        contentDescription = stringResource(if (editing) R.string.chat_save else R.string.chat_send),
                        modifier = Modifier.size(NectarIconSize.Md),
                    )
                }
            }
        }
    }
}
