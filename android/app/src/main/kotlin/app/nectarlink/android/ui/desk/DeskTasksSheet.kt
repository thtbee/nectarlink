// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.desk

import android.view.View
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLocale
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.tasks.DeskTask
import app.nectarlink.android.tasks.DeskTaskRules
import app.nectarlink.android.tasks.DeskTaskStore
import app.nectarlink.android.tasks.RemovedTask
import app.nectarlink.android.tasks.TaskTimes
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.Button
import app.nectarlink.android.ui.kit.TextButton
import app.nectarlink.android.ui.rememberControlsTimeout
import java.time.LocalDateTime
import java.time.temporal.ChronoUnit
import kotlinx.coroutines.delay

/** How long Undo is offered. */
private const val UNDO_MS = 4_000L

/**
 * Tasks (#1470): the whole to-do list, to add to, tick, change, sort and clear. [edit] is
 * the task to open for changes, when one was tapped on the clock. [onFirst] hears that a
 * task went on an empty list, so the clock shows the list from then on.
 */
@Composable
internal fun DeskTasksSheet(
    visible: Boolean,
    store: DeskTaskStore,
    minute: Long,
    edit: String?,
    landscape: Boolean,
    onFirst: () -> Unit,
    onDismiss: () -> Unit,
) {
    DeskSheet(
        visible = visible,
        landscape = landscape,
        closeLabel = stringResource(R.string.desk_tasks_close),
        onDismiss = onDismiss,
    ) {
        TasksBody(store, minute, edit, onFirst)
    }
}

/** Tasks just taken off the list, and what to say about it. */
private class Undo(val message: Int, val removed: List<RemovedTask>)

@Composable
private fun TasksBody(store: DeskTaskStore, minute: Long, edit: String?, onFirst: () -> Unit) {
    val tasks by store.tasks.collectAsStateWithLifecycle()
    val saved by store.saved.collectAsStateWithLifecycle()
    LaunchedEffect(store) { store.saveAgain() }
    var editing by remember { mutableStateOf(edit) }
    var undo by remember { mutableStateOf<Undo?>(null) }
    val access = rememberReminderAccess()
    val undoFor = rememberControlsTimeout(UNDO_MS)
    LaunchedEffect(undo, undoFor) {
        if (undo != null && undoFor != null) {
            delay(undoFor)
            undo = null
        }
    }
    val delete = { id: String ->
        if (editing == id) editing = null
        undo = Undo(R.string.desk_task_deleted, store.remove(id))
    }

    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
    ) {
        DeskSheetTitle(stringResource(R.string.desk_tasks), Modifier.weight(1f))
        if (tasks.any { it.done }) {
            TextButton(
                onClick = {
                    if (tasks.any { it.done && it.id == editing }) editing = null
                    undo = Undo(R.string.desk_tasks_cleared, store.clearDone())
                },
            ) { Text(stringResource(R.string.desk_tasks_clear_done)) }
        }
    }

    val current = tasks.firstOrNull { it.id == editing }
    key(current?.id) {
        TaskEditor(
            task = current,
            // Straight to typing on an empty list; otherwise the list comes first.
            focus = current == null && tasks.isEmpty() && undo == null,
            onSave = { text, due, ring ->
                val newTime = due != null && due != current?.due
                if (current != null) {
                    store.edit(current.id, text, due, ring)
                    editing = null
                } else {
                    val first = tasks.isEmpty()
                    if (store.add(text, due, ring) && first) onFirst()
                }
                if (newTime) access.onTimeSet()
            },
            onDelete = { current?.let { delete(it.id) } },
            onCancel = { editing = null },
        )
    }

    if (!saved) Note(stringResource(R.string.desk_tasks_not_saved))
    if (tasks.any { !it.done && it.due != null }) ReminderNote(access)

    undo?.let { gone ->
        UndoLine(stringResource(gone.message)) {
            store.restore(gone.removed)
            undo = null
        }
    }

    if (tasks.isEmpty()) {
        Text(
            stringResource(R.string.desk_tasks_empty),
            style = LocalDeskLook.current.words.copy(fontFamily = LocalDeskLook.current.fonts.sans, fontSize = 15.sp),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(vertical = 14.dp),
        )
    } else {
        TaskRows(
            tasks = tasks,
            minute = minute,
            editing = editing,
            onToggle = store::toggle,
            onEdit = { editing = it },
            onDelete = delete,
            onMove = store::move,
            onReorder = store::reorder,
        )
    }
    Note(stringResource(R.string.desk_tasks_private))
}

/** What keeps reminders from coming on time or being heard, with the way to change it. Nothing when all is well. */
@Composable
private fun ReminderNote(access: ReminderAccess) {
    val text: Int
    val action: Pair<Int, () -> Unit>?
    when {
        access.silent -> {
            text = R.string.desk_task_silent_note
            action = R.string.action_turn_on to access.allowNotifications
        }
        access.inexact -> {
            text = R.string.desk_task_late_note
            action = access.allowExact?.let { R.string.action_allow to it }
        }
        else -> return
    }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        Box(Modifier.weight(1f)) { Note(stringResource(text)) }
        action?.let { (label, onClick) ->
            TextButton(onClick = onClick, modifier = Modifier.heightIn(min = 48.dp)) { Text(stringResource(label)) }
        }
    }
}

/**
 * The line a task is written on, for a new one or for [task], and when to remind. Enter
 * saves, also from a PC's keyboard.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun TaskEditor(
    task: DeskTask?,
    focus: Boolean,
    onSave: (String, LocalDateTime?, Boolean) -> Unit,
    onDelete: () -> Unit,
    onCancel: () -> Unit,
) {
    val look = LocalDeskLook.current
    var text by remember { mutableStateOf(task?.text.orEmpty()) }
    var due by remember { mutableStateOf(task?.due) }
    var ring by remember { mutableStateOf(task?.ring == true) }
    val ready = DeskTaskRules.clean(text).isNotEmpty()
    val focusRequester = remember { FocusRequester() }
    LaunchedEffect(Unit) {
        if (focus) {
            // Once the sheet is laid out: before that there's nothing to focus.
            withFrameNanos { }
            runCatching { focusRequester.requestFocus() }
        }
    }
    val save = {
        if (ready) {
            onSave(text, due, ring)
            if (task == null) {
                text = ""
                due = null
                ring = false
            }
        }
    }
    OutlinedTextField(
        value = text,
        onValueChange = { text = it.take(DeskTaskRules.MAX_TEXT) },
        placeholder = { Text(stringResource(R.string.desk_task_hint)) },
        textStyle = look.words.copy(fontFamily = look.fonts.sans, fontSize = 16.sp),
        singleLine = true,
        shape = if (look.graphite) RoundedCornerShape(3.dp) else RoundedCornerShape(20.dp),
        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
        keyboardActions = KeyboardActions(onDone = { save() }),
        modifier = Modifier.fillMaxWidth().padding(top = 8.dp).focusRequester(focusRequester),
    )
    TimeChips(
        due = due,
        ring = ring,
        onDue = { due = it },
        onRing = { ring = it },
    )
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
        verticalArrangement = Arrangement.spacedBy(4.dp),
        modifier = Modifier.fillMaxWidth().padding(top = 8.dp, bottom = 6.dp),
    ) {
        if (task != null) {
            TextButton(onClick = onDelete, modifier = Modifier.heightIn(min = 48.dp)) {
                Text(stringResource(R.string.chat_action_delete))
            }
            TextButton(onClick = onCancel, modifier = Modifier.heightIn(min = 48.dp)) {
                Text(stringResource(R.string.action_cancel))
            }
        }
        Button(onClick = save, enabled = ready, modifier = Modifier.heightIn(min = 48.dp)) {
            Text(stringResource(if (task == null) R.string.home_add else R.string.chat_save))
        }
    }
}

/** When to remind: a few quick times, then the one that was picked and whether it rings. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun TimeChips(due: LocalDateTime?, ring: Boolean, onDue: (LocalDateTime?) -> Unit, onRing: (Boolean) -> Unit) {
    val context = LocalContext.current
    val locale = LocalLocale.current.platformLocale
    // The day a time is being picked for, and where the clock starts.
    var picking by remember { mutableStateOf<LocalDateTime?>(null) }
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
        modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
    ) {
        if (due == null) {
            DeskChip(stringResource(R.string.desk_task_in_30)) {
                onDue(LocalDateTime.now().plusMinutes(30).truncatedTo(ChronoUnit.MINUTES))
            }
            val nextHour = { LocalDateTime.now().plusHours(1).truncatedTo(ChronoUnit.HOURS) }
            DeskChip(stringResource(R.string.desk_task_today)) {
                picking = LocalDateTime.now().toLocalDate().atTime(nextHour().toLocalTime())
            }
            DeskChip(stringResource(R.string.desk_task_tomorrow)) {
                picking = LocalDateTime.now().toLocalDate().plusDays(1).atTime(9, 0)
            }
        } else {
            DeskChip(
                TaskTimes.text(context, locale, due, LocalDateTime.now()),
                on = true,
                icon = NectarIcons.Schedule,
                label = stringResource(R.string.desk_task_change_time),
            ) { picking = due }
            DeskChip(stringResource(R.string.desk_task_no_time)) { onDue(null) }
            DeskChip(stringResource(R.string.desk_task_ring), on = ring, toggles = true) { onRing(!ring) }
        }
    }
    picking?.let { from ->
        TaskTimeDialog(
            initial = from.toLocalTime(),
            onPick = { time ->
                picking = null
                onDue(TaskTimes.pick(from.toLocalDate(), time, LocalDateTime.now()))
            },
            onDismiss = { picking = null },
        )
    }
}

/** A small choice, filled while it's [on]. [toggles] is one that's switched on and off. */
@Composable
private fun DeskChip(
    text: String,
    on: Boolean = false,
    toggles: Boolean = false,
    icon: Int? = null,
    label: String? = null,
    onClick: () -> Unit,
) {
    val look = LocalDeskLook.current
    val colors = MaterialTheme.colorScheme
    val shape = if (look.graphite) RoundedCornerShape(3.dp) else RoundedCornerShape(24.dp)
    val ink = when {
        !on -> colors.onSurface
        look.graphite -> colors.surface
        else -> colors.onSecondaryContainer
    }
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        modifier = Modifier
            .heightIn(min = 48.dp)
            .clip(shape)
            .background(
                when {
                    !on -> Color.Transparent
                    look.graphite -> colors.onSurface
                    else -> colors.secondaryContainer
                },
            )
            .border(1.dp, if (on) Color.Transparent else colors.outlineVariant, shape)
            .then(
                if (toggles) {
                    Modifier.toggleable(value = on, role = Role.Switch, onValueChange = { onClick() })
                } else {
                    Modifier.clickable(role = Role.Button, onClickLabel = label, onClick = onClick)
                },
            )
            .padding(horizontal = 14.dp, vertical = 6.dp),
    ) {
        if (icon != null) Icon(painterResource(icon), contentDescription = null, tint = ink, modifier = Modifier.size(16.dp))
        Text(text, style = look.words.copy(fontFamily = look.fonts.sans, fontSize = 14.sp), color = ink)
    }
}

/** What just went, with Undo. TalkBack says it by itself. */
@Composable
private fun UndoLine(message: String, onUndo: () -> Unit) {
    val look = LocalDeskLook.current
    val colors = MaterialTheme.colorScheme
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 4.dp)
            .clip(if (look.graphite) RoundedCornerShape(3.dp) else RoundedCornerShape(20.dp))
            .background(colors.surfaceContainerHighest)
            .padding(start = 14.dp, end = 6.dp),
    ) {
        Text(
            message,
            style = look.words.copy(fontFamily = look.fonts.sans, fontSize = 14.sp),
            color = colors.onSurface,
            modifier = Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite },
        )
        TextButton(onClick = onUndo, modifier = Modifier.heightIn(min = 48.dp)) { Text(stringResource(R.string.home_undo)) }
    }
}

/** Where a dragged row goes, apart from the drawing. */
internal object TaskDrag {
    /**
     * The order and what's left of [offset] after dragging [id] that far from its place in
     * [order]: it changes places with a neighbor once it's halfway over it. [height] is how
     * tall a row is.
     */
    fun step(order: List<String>, id: String, offset: Float, height: (String) -> Int): Pair<List<String>, Float> {
        val ids = order.toMutableList()
        var at = ids.indexOf(id)
        var left = offset
        if (at < 0) return order to 0f
        while (true) {
            val next = if (left > 0f) at + 1 else at - 1
            val room = ids.getOrNull(next)?.let(height)?.toFloat() ?: break
            if (room <= 0f || kotlin.math.abs(left) <= room / 2f) break
            ids[at] = ids[next]
            ids[next] = id
            left += if (next > at) -room else room
            at = next
        }
        return ids to left
    }
}

/** The row under the finger, while one is dragged. */
@Stable
private class DragState {
    val heights = HashMap<String, Int>()
    var id by mutableStateOf<String?>(null)
    var offset by mutableFloatStateOf(0f)

    /** The open tasks as dragged so far; null once the list has the new order. */
    var order by mutableStateOf<List<String>?>(null)
}

@Composable
private fun TaskRows(
    tasks: List<DeskTask>,
    minute: Long,
    editing: String?,
    onToggle: (String) -> Unit,
    onEdit: (String) -> Unit,
    onDelete: (String) -> Unit,
    onMove: (String, Int) -> Unit,
    onReorder: (List<String>) -> Unit,
) {
    val view = LocalView.current
    val held = rememberHeldOrder(tasks)
    val open = tasks.filterNot { it.done }.map { it.id }
    val currentOpen by rememberUpdatedState(open)
    val drag = remember { DragState() }
    // The dropped order stays on screen until the list has it, so nothing jumps back between.
    LaunchedEffect(tasks) { if (drag.id == null) drag.order = null }
    val rows = drag.order?.let { order -> held(order, tasks.filterNot { it.done }) + DeskTaskRules.ordered(tasks).filter { it.done } } ?: held
    Column {
        rows.forEach { task ->
            key(task.id) {
                val place = open.indexOf(task.id)
                val dragged = drag.id == task.id
                TaskRow(
                    task = task,
                    minute = minute,
                    place = place,
                    count = open.size,
                    selected = task.id == editing,
                    view = view,
                    onToggle = { onToggle(task.id) },
                    onEdit = { onEdit(task.id) },
                    onDelete = { onDelete(task.id) },
                    onMove = { by -> onMove(task.id, by) },
                    handle = Modifier.pointerInput(task.id) {
                        detectVerticalDragGestures(
                            onDragStart = {
                                drag.order = currentOpen
                                drag.offset = 0f
                                drag.id = task.id
                            },
                            onDragEnd = {
                                drag.id = null
                                drag.offset = 0f
                                val order = drag.order
                                if (order == null || order == currentOpen) drag.order = null else onReorder(order)
                            },
                            onDragCancel = {
                                drag.id = null
                                drag.offset = 0f
                                drag.order = null
                            },
                        ) { change, by ->
                            change.consume()
                            val (order, left) = TaskDrag.step(drag.order ?: currentOpen, task.id, drag.offset + by) { drag.heights[it] ?: 0 }
                            drag.order = order
                            drag.offset = left
                        }
                    },
                    modifier = Modifier
                        .zIndex(if (dragged) 1f else 0f)
                        .graphicsLayer { translationY = if (dragged) drag.offset else 0f }
                        .onSizeChanged { drag.heights[task.id] = it.height },
                )
            }
        }
    }
}

@Composable
private fun TaskRow(
    task: DeskTask,
    minute: Long,
    place: Int,
    count: Int,
    selected: Boolean,
    view: View,
    onToggle: () -> Unit,
    onEdit: () -> Unit,
    onDelete: () -> Unit,
    onMove: (Int) -> Unit,
    handle: Modifier,
    modifier: Modifier,
) {
    val look = LocalDeskLook.current
    val colors = MaterialTheme.colorScheme
    val tick = stringResource(if (task.done) R.string.desk_task_mark_open else R.string.desk_task_mark_done)
    val edit = stringResource(R.string.chat_action_edit)
    val delete = stringResource(R.string.chat_action_delete)
    val up = stringResource(R.string.home_move_card_up, task.text)
    val down = stringResource(R.string.home_move_card_down, task.text)
    // Places are said from 1.
    val movedUp = stringResource(R.string.home_moved_to_position, place)
    val movedDown = stringResource(R.string.home_moved_to_position, place + 2)
    val spoken = listOfNotNull(task.text, dueDescription(task, minute)).joinToString(", ")
    val sorts = place >= 0 && count > 1
    fun move(by: Int, said: String): Boolean {
        onMove(by)
        @Suppress("DEPRECATION")
        view.announceForAccessibility(said)
        return true
    }
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(if (look.graphite) 3.dp else 14.dp))
            .background(if (selected) colors.onSurface.copy(alpha = 0.07f) else Color.Transparent)
            .heightIn(min = 48.dp)
            // One stop for TalkBack, with everything the row can do.
            .semantics(mergeDescendants = true) {}
            .clearAndSetSemantics {
                contentDescription = spoken
                role = Role.Checkbox
                toggleableState = ToggleableState(task.done)
                onClick(label = tick) {
                    onToggle()
                    true
                }
                customActions = buildList {
                    add(CustomAccessibilityAction(edit) { onEdit(); true })
                    if (sorts && place > 0) add(CustomAccessibilityAction(up) { move(-1, movedUp) })
                    if (sorts && place < count - 1) add(CustomAccessibilityAction(down) { move(1, movedDown) })
                    add(CustomAccessibilityAction(delete) { onDelete(); true })
                }
            },
    ) {
        Box(
            contentAlignment = Alignment.CenterStart,
            modifier = Modifier.size(TICK_ROOM).clickable(onClick = onToggle).padding(start = 4.dp),
        ) { TaskTick(task.done) }
        // The time beside the words, or under them when the text is large.
        val style = look.words.copy(fontFamily = look.fonts.sans, fontSize = 16.sp, lineHeight = 21.sp)
        val edits = Modifier.weight(1f).clickable(onClick = onEdit).padding(vertical = 13.dp)
        if (LocalDensity.current.fontScale > LARGE_TEXT) {
            Column(edits) {
                TaskText(task, style, maxLines = 3, modifier = Modifier.fillMaxWidth())
                DueTag(task, minute)
            }
        } else {
            Row(verticalAlignment = Alignment.CenterVertically, modifier = edits) {
                TaskText(task, style, maxLines = 3, modifier = Modifier.weight(1f))
                DueTag(task, minute, Modifier.padding(start = 10.dp))
            }
        }
        if (sorts) {
            Box(contentAlignment = Alignment.CenterEnd, modifier = handle.width(44.dp).heightIn(min = 48.dp)) {
                Icon(
                    painterResource(NectarIcons.DragIndicator),
                    contentDescription = null,
                    tint = colors.onSurfaceVariant.copy(alpha = 0.7f),
                    modifier = Modifier.padding(end = 4.dp).size(20.dp),
                )
            }
        }
    }
}
