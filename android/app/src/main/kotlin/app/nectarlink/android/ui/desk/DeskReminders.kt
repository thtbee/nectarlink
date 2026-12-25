// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.desk

import android.Manifest
import android.content.Context
import android.os.Build
import android.text.format.DateFormat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TimeInput
import androidx.compose.material3.TimePicker
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLocale
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.edit
import androidx.lifecycle.compose.LifecycleResumeEffect
import app.nectarlink.android.R
import app.nectarlink.android.tasks.DeskTask
import app.nectarlink.android.tasks.TaskReminders
import app.nectarlink.android.tasks.TaskTimes
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.TextButton
import app.nectarlink.android.ui.rememberPermissionRequest
import app.nectarlink.android.ui.theme.glassModalContainerColor
import java.time.Instant
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.ZoneId

/** The clock's [minute] as the date and time here. */
internal fun deskNow(minute: Long): LocalDateTime =
    Instant.ofEpochMilli(minute * 60_000L).atZone(ZoneId.systemDefault()).toLocalDateTime()

/** What TalkBack says about [task]'s time, or null when it has none left to say. */
@Composable
internal fun dueDescription(task: DeskTask, minute: Long): String? {
    val due = task.takeIf { !it.done }?.let { TaskTimes.shown(it, ZoneId.systemDefault()) } ?: return null
    val now = deskNow(minute)
    val text = TaskTimes.text(LocalContext.current, LocalLocale.current.platformLocale, due, now)
    val overdue = TaskTimes.tone(due, now) == TaskTimes.Tone.Overdue
    return stringResource(if (overdue) R.string.desk_task_overdue else R.string.desk_task_due, text)
}

/** A task's time at the end of its line: quiet, then in the theme's color within the hour, then a bell once it passed. */
@Composable
internal fun DueTag(task: DeskTask, minute: Long, modifier: Modifier = Modifier) {
    val look = LocalDeskLook.current
    val colors = MaterialTheme.colorScheme
    val locale = LocalLocale.current.platformLocale
    val due = task.takeIf { !it.done }?.let { TaskTimes.shown(it, ZoneId.systemDefault()) } ?: return
    val now = deskNow(minute)
    val tone = TaskTimes.tone(due, now)
    val color = when (tone) {
        TaskTimes.Tone.Later -> colors.onSurfaceVariant.copy(alpha = 0.75f)
        TaskTimes.Tone.Soon -> if (look.graphite) colors.onSurface else colors.primary
        TaskTimes.Tone.Overdue -> look.warning
    }
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(5.dp),
        modifier = modifier,
    ) {
        if (tone != TaskTimes.Tone.Later) {
            Icon(
                painterResource(if (tone == TaskTimes.Tone.Overdue) NectarIcons.NotificationsActive else NectarIcons.Schedule),
                contentDescription = null,
                tint = color,
                modifier = Modifier.size(15.dp),
            )
        }
        Text(
            look.caps(TaskTimes.text(LocalContext.current, locale, due, now), locale),
            style = look.label(13.5.sp, if (tone == TaskTimes.Tone.Later) FontWeight.Medium else FontWeight.SemiBold)
                .copy(fontFeatureSettings = "tnum", textDirection = TextDirection.Content),
            color = color,
            maxLines = 1,
        )
    }
}

/**
 * A reminder on the clock, in place of a dialog: what it is and when, 10 more minutes, and
 * Done. A tap on the words puts it away and stops the ringing; the task stays. A ringing
 * one says Stop too, with its answers under the words so they all fit. At night there's no
 * Done, so a sleepy hand can't tick it.
 */
@Composable
internal fun ReminderPill(
    task: DeskTask,
    minute: Long,
    night: Boolean,
    onStop: () -> Unit,
    onSnooze: () -> Unit,
    onDone: () -> Unit,
) {
    val look = LocalDeskLook.current
    val colors = MaterialTheme.colorScheme
    val ink = if (look.graphite) colors.onSurface else colors.onPrimaryContainer
    val shape = if (look.graphite) RoundedCornerShape(3.dp) else RoundedCornerShape(28.dp)
    val alpha = animateFloatAsState(if (night) 0.6f else 1f, tween(1_400), label = "reminderAlpha")
    val ringing = task.ringingSince != null
    val stop = stringResource(if (ringing) R.string.action_stop else R.string.action_dismiss)
    val time = task.due?.let { TaskTimes.text(LocalContext.current, LocalLocale.current.platformLocale, it, deskNow(minute)) }
    val words: @Composable (Modifier) -> Unit = { m ->
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            modifier = m
                .clip(shape)
                .clickable(onClickLabel = stop, role = Role.Button, onClick = onStop)
                .semantics { liveRegion = LiveRegionMode.Polite }
                .heightIn(min = 48.dp)
                .padding(start = 14.dp, end = 6.dp, top = 4.dp, bottom = 4.dp),
        ) {
            Icon(painterResource(NectarIcons.forRing(ringing)), contentDescription = null, tint = ink, modifier = Modifier.size(20.dp))
            Column {
                Text(
                    task.text,
                    style = look.words.copy(
                        fontFamily = look.fonts.sans,
                        fontSize = 15.sp,
                        fontWeight = FontWeight.SemiBold,
                        textDirection = TextDirection.Content,
                    ),
                    color = ink,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (time != null) {
                    Text(
                        stringResource(R.string.desk_task_due, time),
                        style = look.words.copy(fontFamily = look.fonts.sans, fontSize = 12.5.sp),
                        color = ink.copy(alpha = 0.8f),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
    val answers: @Composable () -> Unit = {
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            if (ringing) {
                PillButton(
                    stop,
                    spoken = null,
                    fill = if (look.graphite) Color.Transparent else ink.copy(alpha = 0.12f),
                    ink = ink,
                    onClick = onStop,
                )
            }
            PillButton(
                stringResource(R.string.desk_task_snooze_short),
                spoken = stringResource(R.string.desk_task_snooze),
                fill = if (look.graphite) Color.Transparent else ink.copy(alpha = 0.12f),
                ink = ink,
                onClick = onSnooze,
            )
            if (!night) {
                PillButton(
                    stringResource(R.string.action_done),
                    spoken = null,
                    fill = if (look.graphite) colors.onSurface else colors.primary,
                    ink = if (look.graphite) colors.surface else colors.onPrimary,
                    onClick = onDone,
                )
            }
        }
    }
    val pill = Modifier
        .fades(alpha)
        .clip(shape)
        .background(if (look.graphite) Color.Transparent else colors.primaryContainer)
        .then(if (look.graphite) Modifier.border(1.dp, ink, shape) else Modifier)
        .padding(4.dp)
    if (ringing || LocalDensity.current.fontScale > LARGE_TEXT) {
        Column(modifier = pill) {
            words(Modifier)
            Box(Modifier.align(Alignment.End)) { answers() }
        }
    } else {
        Row(verticalAlignment = Alignment.CenterVertically, modifier = pill) {
            words(Modifier.weight(1f, fill = false))
            answers()
        }
    }
}

@Composable
private fun PillButton(text: String, spoken: String?, fill: Color, ink: Color, onClick: () -> Unit) {
    val look = LocalDeskLook.current
    val shape = if (look.graphite) RoundedCornerShape(3.dp) else RoundedCornerShape(24.dp)
    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .heightIn(min = 48.dp)
            .clip(shape)
            .background(fill)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 14.dp),
    ) {
        Text(
            text,
            style = look.words.copy(fontFamily = look.fonts.sans, fontSize = 13.5.sp, fontWeight = FontWeight.SemiBold),
            color = ink,
            maxLines = 1,
            modifier = if (spoken == null) Modifier else Modifier.clearAndSetSemantics { contentDescription = spoken },
        )
    }
}

/** Android's clock face to pick a time, or two fields where that doesn't fit (sideways, large text). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun TaskTimeDialog(initial: LocalTime, onPick: (LocalTime) -> Unit, onDismiss: () -> Unit) {
    val density = LocalDensity.current
    val height = with(density) { LocalWindowInfo.current.containerSize.height.toDp() }
    val state = rememberTimePickerState(initial.hour, initial.minute, DateFormat.is24HourFormat(LocalContext.current))
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = glassModalContainerColor(),
        title = { Text(stringResource(R.string.desk_task_pick_time)) },
        text = {
            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                modifier = Modifier.verticalScroll(rememberScrollState()),
            ) {
                if (height < 600.dp || density.fontScale > LARGE_TEXT) TimeInput(state) else TimePicker(state)
            }
        },
        confirmButton = {
            TextButton(onClick = { onPick(LocalTime.of(state.hour.coerceIn(0, 23), state.minute.coerceIn(0, 59))) }) {
                Text(stringResource(R.string.action_done))
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.action_cancel)) } },
    )
}

/** What Android lets reminders do, and asking for it: the first time a task gets a time, or from the note about it. */
internal class ReminderAccess(
    /** Notifications are off: nothing sounds, and only the clock shows a reminder. */
    val silent: Boolean,
    /** Reminders can come late while the phone sleeps. */
    val inexact: Boolean,
    /** Opens Android's page for exact alarms; null where there's nothing to allow. */
    val allowExact: (() -> Unit)?,
    val allowNotifications: () -> Unit,
    /** A task got a time: asks for what's missing, for exact alarms only this once. */
    val onTimeSet: () -> Unit,
)

@Composable
internal fun rememberReminderAccess(): ReminderAccess {
    val context = LocalContext.current
    // Looked at again on the way back from Android's prompts and pages.
    var looks by remember { mutableIntStateOf(0) }
    LifecycleResumeEffect(Unit) {
        looks++
        onPauseOrDispose { }
    }
    val silent = remember(looks) { !NotificationManagerCompat.from(context).areNotificationsEnabled() }
    val inexact = remember(looks) { !TaskReminders.exact(context) }
    val settings = remember(looks) { TaskReminders.exactSettings(context) }
    var explaining by remember { mutableStateOf(false) }
    val explainOnce = {
        if (TaskReminders.exactSettings(context) != null && firstExactAsk(context)) explaining = true
    }
    var afterAnswer by remember { mutableStateOf(false) }
    val notifications = rememberPermissionRequest {
        looks++
        if (afterAnswer) {
            afterAnswer = false
            explainOnce()
        }
    }
    val openExact: () -> Unit = {
        if (settings != null) runCatching { context.startActivity(settings) }
    }
    if (explaining) {
        AlertDialog(
            onDismissRequest = { explaining = false },
            containerColor = glassModalContainerColor(),
            title = { Text(stringResource(R.string.desk_task_exact_title)) },
            text = { Text(stringResource(R.string.desk_task_exact_text)) },
            confirmButton = {
                TextButton(
                    onClick = {
                        explaining = false
                        openExact()
                    },
                ) { Text(stringResource(R.string.action_allow)) }
            },
            dismissButton = { TextButton(onClick = { explaining = false }) { Text(stringResource(R.string.action_not_now)) } },
        )
    }
    return ReminderAccess(
        silent = silent,
        inexact = inexact,
        allowExact = openExact.takeIf { settings != null },
        allowNotifications = {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                notifications.ask(Manifest.permission.POST_NOTIFICATIONS)
            } else {
                app.nectarlink.android.ui.settings.openAppInfoSettings(context)
            }
        },
        onTimeSet = {
            if (silent && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                afterAnswer = true
                notifications.askQuietly(Manifest.permission.POST_NOTIFICATIONS)
            } else {
                explainOnce()
            }
        },
    )
}

/** True the first time only: a no is a no, and the note in Tasks still offers it. */
private fun firstExactAsk(context: Context): Boolean {
    val prefs = context.applicationContext.getSharedPreferences("desk", Context.MODE_PRIVATE)
    if (prefs.getBoolean(ASKED_EXACT, false)) return false
    prefs.edit { putBoolean(ASKED_EXACT, true) }
    return true
}

private const val ASKED_EXACT = "asked_exact_alarms"
