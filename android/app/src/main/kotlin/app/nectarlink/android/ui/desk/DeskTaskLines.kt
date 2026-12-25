// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.desk

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalLocale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.nectarlink.android.R
import app.nectarlink.android.tasks.DeskTask
import app.nectarlink.android.tasks.DeskTaskRules
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.theme.LocalReducedMotion
import kotlinx.coroutines.delay

/** How long a ticked task keeps its place, so a second tick never lands on the wrong one. */
internal const val TICK_HOLD_MS = 1_500L

/**
 * The to-do list on the resting clock (#1470): a few quiet lines with no fill behind them,
 * under the status line, or beside the time in landscape. As many whole rows as there's
 * room for ([DeskTaskLayout]), never scrolling, then how many more there are.
 *
 * By day a tap on a task's circle ticks it and one on its text opens the list ([onOpen]).
 * At night ([night]) touches fall through to the clock, whose first tap wakes the tray:
 * a sleepy hand can't tick anything. TalkBack's double tap is never that, so it works
 * either way.
 */
@Composable
internal fun DeskTaskLines(
    tasks: List<DeskTask>,
    minute: Long,
    night: Boolean,
    media: Boolean,
    landscape: Boolean,
    enabled: Boolean,
    onToggle: (String) -> Unit,
    onOpen: (String?) -> Unit,
    modifier: Modifier = Modifier,
) {
    val look = LocalDeskLook.current
    val locale = LocalLocale.current.platformLocale
    val colors = MaterialTheme.colorScheme
    val size = if (landscape) 18.sp else 17.sp
    val shown = rememberHeldOrder(tasks)
    val rowHeight = DeskTaskLayout.rowHeight(with(LocalDensity.current) { (size * LINE).toDp().value }).dp
    BoxWithConstraints(
        contentAlignment = if (landscape) Alignment.CenterStart else Alignment.TopStart,
        // With the tray up, only the tray is there to find.
        modifier = if (enabled) modifier else modifier.clearAndSetSemantics {},
    ) {
        val open = shown.count { !it.done }
        val fit = DeskTaskLayout.fit(maxHeight.value, rowHeight.value, open, shown.size - open, media)
        Column(Modifier.fillMaxWidth()) {
            shown.take(fit.rows).forEach { task ->
                key(task.id) {
                    TaskLine(
                        task = task,
                        minute = minute,
                        style = look.words.copy(fontFamily = look.fonts.sans, fontSize = size, fontWeight = FontWeight.Medium, lineHeight = size * LINE),
                        touchable = enabled && !night,
                        onToggle = { onToggle(task.id) },
                        onOpen = { onOpen(task.id) },
                        modifier = Modifier.height(rowHeight),
                    )
                }
            }
            if (fit.more > 0) {
                val text = if (fit.rows == 0) {
                    pluralStringResource(R.plurals.desk_tasks_open, fit.more, fit.more)
                } else {
                    pluralStringResource(R.plurals.desk_tasks_more, fit.more, fit.more)
                }
                val label = stringResource(R.string.desk_tasks_open_list)
                Box(
                    contentAlignment = Alignment.CenterStart,
                    modifier = Modifier
                        .height(rowHeight)
                        .then(if (enabled && !night) Modifier.quietClick { onOpen(null) } else Modifier)
                        .semantics(mergeDescendants = true) {
                            role = Role.Button
                            onClick(label = label) {
                                onOpen(null)
                                true
                            }
                        }
                        .padding(start = if (fit.rows == 0) 0.dp else TICK_ROOM, end = 16.dp),
                ) {
                    Text(
                        look.caps(text, locale),
                        style = look.label(13.5.sp, FontWeight.Medium),
                        color = colors.onSurfaceVariant.copy(alpha = 0.7f),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}

@Composable
private fun TaskLine(
    task: DeskTask,
    minute: Long,
    style: TextStyle,
    touchable: Boolean,
    onToggle: () -> Unit,
    onOpen: () -> Unit,
    modifier: Modifier,
) {
    val tick = stringResource(if (task.done) R.string.desk_task_mark_open else R.string.desk_task_mark_done)
    val edit = stringResource(R.string.chat_action_edit)
    val spoken = listOfNotNull(task.text, dueDescription(task, minute)).joinToString(", ")
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = modifier
            .fillMaxWidth()
            .semantics(mergeDescendants = true) {}
            .clearAndSetSemantics {
                contentDescription = spoken
                role = Role.Checkbox
                toggleableState = ToggleableState(task.done)
                onClick(label = tick) {
                    onToggle()
                    true
                }
                customActions = listOf(
                    CustomAccessibilityAction(edit) {
                        onOpen()
                        true
                    },
                )
            },
    ) {
        Box(
            contentAlignment = Alignment.CenterStart,
            modifier = Modifier
                .width(TICK_ROOM)
                .fillMaxHeight()
                .then(if (touchable) Modifier.quietClick(onToggle) else Modifier),
        ) { TaskTick(task.done) }
        Row(
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier
                .weight(1f)
                .fillMaxHeight()
                .then(if (touchable) Modifier.quietClick(onOpen) else Modifier),
        ) {
            TaskText(task, style, maxLines = 1, modifier = Modifier.weight(1f))
            DueTag(task, minute, Modifier.padding(start = 10.dp))
        }
    }
}

/** A tap with nothing drawn for it: the resting clock doesn't flash. A swipe is still the pager's. */
@Composable
private fun Modifier.quietClick(onClick: () -> Unit): Modifier =
    clickable(interactionSource = remember { MutableInteractionSource() }, indication = null, onClick = onClick)

/** The room a tick has at the start of its row, a finger wide. */
internal val TICK_ROOM = 48.dp
private const val LINE = 1.3f

/** The circle of a task, or Graphite's square: an outline, then filled with a check. Never green. */
@Composable
internal fun TaskTick(done: Boolean) {
    val look = LocalDeskLook.current
    val colors = MaterialTheme.colorScheme
    val reduced = LocalReducedMotion.current
    val filled by animateFloatAsState(
        if (done) 1f else 0f,
        if (reduced) tween(120) else spring(dampingRatio = 0.77f, stiffness = 380f),
        label = "tick",
    )
    val shape = if (look.graphite) RoundedCornerShape(3.dp) else CircleShape
    val size = if (look.graphite) 18.dp else 20.dp
    Box(contentAlignment = Alignment.Center, modifier = Modifier.size(size)) {
        Box(
            Modifier
                .fillMaxSize()
                .graphicsLayer { alpha = (1f - filled).coerceIn(0f, 1f) }
                .border(if (look.graphite) 1.5.dp else 1.8.dp, colors.outline, shape),
        )
        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier
                .fillMaxSize()
                .graphicsLayer {
                    alpha = filled.coerceIn(0f, 1f)
                    val scale = if (reduced) 1f else 0.7f + 0.3f * filled
                    scaleX = scale
                    scaleY = scale
                }
                .clip(shape)
                .background(if (look.graphite) colors.onSurface else colors.primaryContainer),
        ) {
            Icon(
                painterResource(NectarIcons.Check),
                contentDescription = null,
                tint = if (look.graphite) colors.surface else colors.onPrimaryContainer,
                modifier = Modifier.size(14.dp),
            )
        }
    }
}

/** What a task says, struck through and faint once it's done. It starts at its tick, whatever script it's in. */
@Composable
internal fun TaskText(task: DeskTask, style: TextStyle, maxLines: Int, modifier: Modifier = Modifier) {
    val colors = MaterialTheme.colorScheme
    val strength by animateFloatAsState(if (task.done) 0.42f else 0.9f, tween(if (LocalReducedMotion.current) 120 else 250), label = "taskInk")
    val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
    Text(
        task.text,
        style = style.copy(
            textDirection = TextDirection.Content,
            textAlign = if (rtl) TextAlign.Right else TextAlign.Left,
            textDecoration = if (task.done) TextDecoration.LineThrough else TextDecoration.None,
        ),
        color = (if (task.done) colors.onSurfaceVariant else colors.onSurface).copy(alpha = strength),
        maxLines = maxLines,
        overflow = TextOverflow.Ellipsis,
        modifier = modifier,
    )
}

/**
 * The [tasks] in the order they're shown ([DeskTaskRules.ordered]), except that one just
 * ticked or unticked stays where it is for [TICK_HOLD_MS] after the last tick.
 */
@Composable
internal fun rememberHeldOrder(tasks: List<DeskTask>): List<DeskTask> {
    var order by remember { mutableStateOf(DeskTaskRules.ordered(tasks).map { it.id }) }
    var settledDone by remember { mutableStateOf(tasks.doneIds()) }
    LaunchedEffect(tasks) {
        val done = tasks.doneIds()
        if (done != settledDone) delay(TICK_HOLD_MS)
        order = DeskTaskRules.ordered(tasks).map { it.id }
        settledDone = done
    }
    return if (tasks.doneIds() == settledDone) DeskTaskRules.ordered(tasks) else held(order, tasks)
}

private fun List<DeskTask>.doneIds(): Set<String> = mapNotNullTo(mutableSetOf()) { if (it.done) it.id else null }

/** The [tasks] in [order]; ones it doesn't know yet come after. */
internal fun held(order: List<String>, tasks: List<DeskTask>): List<DeskTask> {
    val byId = tasks.associateBy { it.id }
    val known = order.toSet()
    return order.mapNotNull(byId::get) + tasks.filter { it.id !in known }
}
