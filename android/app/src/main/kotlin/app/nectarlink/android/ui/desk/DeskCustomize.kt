// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.desk

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalLocale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import app.nectarlink.android.R
import app.nectarlink.android.notifications.BatteryLimits
import app.nectarlink.android.tasks.DeskTask
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.settings.BatteryLimitsControls
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.nectarSwitchColors

/**
 * Customize (#1219): Background, Clock (font and layout), what to show, the to-do
 * list, Night, and the charging limits. Each change shows at once behind the sheet.
 */
@Composable
internal fun DeskCustomize(
    visible: Boolean,
    style: DeskStyle,
    onStyle: (DeskStyle) -> Unit,
    limits: BatteryLimits,
    onLimits: (BatteryLimits) -> Unit,
    tasks: List<DeskTask>,
    onTasks: () -> Unit,
    landscape: Boolean,
    onDismiss: () -> Unit,
) {
    DeskSheet(
        visible = visible,
        landscape = landscape,
        closeLabel = stringResource(R.string.desk_close_customize),
        onDismiss = onDismiss,
    ) {
        CustomizeBody(style, onStyle, limits, onLimits, tasks, onTasks)
    }
}

@Composable
private fun CustomizeBody(
    style: DeskStyle,
    onStyle: (DeskStyle) -> Unit,
    limits: BatteryLimits,
    onLimits: (BatteryLimits) -> Unit,
    tasks: List<DeskTask>,
    onTasks: () -> Unit,
) {
    val look = LocalDeskLook.current
    val colors = MaterialTheme.colorScheme
    DeskSheetTitle(stringResource(R.string.desk_customize))

    SectionLabel(stringResource(R.string.desk_background))
    DeskSegmented(
        options = listOf(
            DeskStyle.Background.Black to stringResource(R.string.desk_background_black),
            DeskStyle.Background.Graphite to stringResource(R.string.desk_background_graphite),
            DeskStyle.Background.Accent to stringResource(R.string.desk_background_accent),
        ),
        selected = style.background,
        onSelect = { onStyle(style.copy(background = it)) },
    )

    SectionLabel(stringResource(R.string.desk_font))
    DeskSegmented(
        options = listOf(
            DeskStyle.Font.Theme to stringResource(R.string.desk_font_theme),
            DeskStyle.Font.Sans to stringResource(R.string.desk_font_sans),
            DeskStyle.Font.Serif to stringResource(R.string.desk_font_serif),
            DeskStyle.Font.Mono to stringResource(R.string.desk_font_mono),
        ),
        selected = style.font,
        onSelect = { onStyle(style.copy(font = it)) },
    )
    DeskSegmented(
        options = listOf(
            DeskStyle.Layout.Wide to stringResource(R.string.desk_layout_wide),
            DeskStyle.Layout.Stacked to stringResource(R.string.desk_layout_stacked),
        ),
        selected = style.layout,
        onSelect = { onStyle(style.copy(layout = it)) },
    )
    Note(stringResource(R.string.desk_layout_note))

    SectionLabel(stringResource(R.string.desk_show))
    SwitchRow(stringResource(R.string.desk_show_date), style.date) { onStyle(style.copy(date = it)) }
    SwitchRow(stringResource(R.string.desk_show_battery), style.battery) { onStyle(style.copy(battery = it)) }
    SwitchRow(stringResource(R.string.desk_show_media), style.media) { onStyle(style.copy(media = it)) }
    SwitchRow(stringResource(R.string.desk_show_seconds), style.seconds) { onStyle(style.copy(seconds = it)) }

    SectionLabel(stringResource(R.string.desk_tasks_section))
    TasksRow(tasks, onTasks)
    // The rest only once there's a list to set up.
    if (tasks.isNotEmpty()) {
        SwitchRow(stringResource(R.string.desk_tasks_show), style.tasks) { onStyle(style.copy(tasks = it)) }
        if (style.tasks) {
            Note(stringResource(R.string.desk_tasks_night))
            DeskSegmented(
                options = listOf(
                    DeskStyle.TasksAtNight.Dim to stringResource(R.string.desk_tasks_night_dim),
                    DeskStyle.TasksAtNight.Hide to stringResource(R.string.desk_tasks_night_hide),
                ),
                selected = style.tasksAtNight,
                onSelect = { onStyle(style.copy(tasksAtNight = it)) },
            )
        }
        SwitchRow(
            stringResource(R.string.desk_tasks_clear_daily),
            style.clearTasksDaily,
            hint = stringResource(R.string.desk_tasks_clear_daily_hint),
        ) { onStyle(style.copy(clearTasksDaily = it)) }
    }

    SectionLabel(stringResource(R.string.desk_night))
    SwitchRow(
        stringResource(R.string.desk_night_auto),
        style.autoNight,
        hint = stringResource(R.string.desk_night_auto_hint),
    ) { onStyle(style.copy(autoNight = it)) }

    SectionLabel(stringResource(R.string.desk_auto_return))
    DeskSegmented(
        options = listOf(
            DeskStyle.AutoReturn.Off to stringResource(R.string.desk_auto_return_off),
            DeskStyle.AutoReturn.Seconds45 to stringResource(R.string.desk_auto_return_45s),
            DeskStyle.AutoReturn.Seconds90 to stringResource(R.string.desk_auto_return_90s),
            DeskStyle.AutoReturn.Minutes3 to stringResource(R.string.desk_auto_return_3m),
        ),
        selected = style.autoReturn,
        onSelect = { onStyle(style.copy(autoReturn = it)) },
    )
    Note(stringResource(R.string.desk_auto_return_note))

    SectionLabel(stringResource(R.string.desk_section_battery))
    var open by remember { mutableStateOf(false) }
    val reduced = LocalReducedMotion.current
    val summary = when {
        limits.unplugAt != null && limits.plugInAt != null ->
            stringResource(R.string.desk_limits_both, limits.upper, limits.lower)
        limits.unplugAt != null -> stringResource(R.string.desk_limits_upper, limits.upper)
        limits.plugInAt != null -> stringResource(R.string.desk_limits_lower, limits.lower)
        else -> stringResource(R.string.desk_limits_off)
    }
    val title = stringResource(R.string.desk_charging_limits)
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .clickable(role = Role.Button) { open = !open }
            .semantics { stateDescription = summary },
    ) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(title, style = look.words.copy(fontFamily = look.fonts.sans, fontSize = 16.sp), color = colors.onSurface)
            Text(summary, style = look.words.copy(fontFamily = look.fonts.sans, fontSize = 13.sp), color = colors.onSurfaceVariant)
        }
        val turn by animateFloatAsState(
            if (open) 180f else 0f,
            if (reduced) snap() else spring(),
            label = "limitsChevron",
        )
        Icon(
            painterResource(NectarIcons.ExpandMore),
            contentDescription = null,
            tint = colors.onSurfaceVariant,
            modifier = Modifier.size(24.dp).rotate(turn),
        )
    }
    AnimatedVisibility(
        visible = open,
        enter = if (reduced) fadeIn(tween(120)) else fadeIn() + expandVertically(),
        exit = if (reduced) fadeOut(tween(120)) else shrinkVertically() + fadeOut(),
    ) {
        val rule = colors.outlineVariant
        Box(
            Modifier
                .fillMaxWidth()
                .padding(top = 2.dp, bottom = 6.dp)
                .drawBehind {
                    val width = 2.dp.toPx()
                    val x = if (layoutDirection == androidx.compose.ui.unit.LayoutDirection.Rtl) size.width - width else 0f
                    drawRect(rule, topLeft = androidx.compose.ui.geometry.Offset(x, 0f), size = Size(width, size.height))
                }
                .padding(start = 16.dp),
        ) {
            BatteryLimitsControls(limits = limits, onChange = onLimits)
        }
    }
}

/** Opens the to-do list, and says how much is on it. */
@Composable
private fun TasksRow(tasks: List<DeskTask>, onClick: () -> Unit) {
    val look = LocalDeskLook.current
    val colors = MaterialTheme.colorScheme
    val open = tasks.count { !it.done }
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .clickable(role = Role.Button, onClick = onClick),
    ) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                stringResource(if (tasks.isEmpty()) R.string.desk_task_hint else R.string.desk_tasks),
                style = look.words.copy(fontFamily = look.fonts.sans, fontSize = 16.sp),
                color = colors.onSurface,
            )
            Text(
                when {
                    tasks.isEmpty() -> stringResource(R.string.desk_tasks_add_first_hint)
                    open == 0 -> stringResource(R.string.desk_tasks_all_done)
                    else -> pluralStringResource(R.plurals.desk_tasks_open, open, open)
                },
                style = look.words.copy(fontFamily = look.fonts.sans, fontSize = 13.sp),
                color = colors.onSurfaceVariant,
            )
        }
        Icon(
            painterResource(NectarIcons.Pref.Chevron),
            contentDescription = null,
            tint = colors.onSurfaceVariant,
            modifier = Modifier.size(24.dp),
        )
    }
}

@Composable
private fun SectionLabel(text: String) {
    val look = LocalDeskLook.current
    val locale = LocalLocale.current.platformLocale
    Text(
        look.caps(text, locale),
        style = if (look.graphite) {
            look.words.copy(fontFamily = look.fonts.mono, fontSize = 10.5.sp, letterSpacing = 0.12.em)
        } else {
            look.words.copy(fontFamily = look.fonts.sans, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
        },
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(top = 16.dp, bottom = 8.dp).semantics { heading() },
    )
}

@Composable
internal fun Note(text: String) {
    Text(
        text,
        style = LocalDeskLook.current.words.copy(fontFamily = LocalDeskLook.current.fonts.sans, fontSize = 12.5.sp),
        color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.8f),
        modifier = Modifier.padding(start = 2.dp, end = 2.dp, top = 2.dp, bottom = 4.dp),
    )
}

/** A row of choices, one picked, each 48 dp tall. */
@Composable
internal fun <T> DeskSegmented(options: List<Pair<T, String>>, selected: T, onSelect: (T) -> Unit) {
    val look = LocalDeskLook.current
    val colors = MaterialTheme.colorScheme
    val shape = if (look.graphite) RoundedCornerShape(3.dp) else RoundedCornerShape(20.dp)
    val line = if (look.graphite) colors.outlineVariant else colors.outline
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(top = 4.dp, bottom = 6.dp)
            .clip(shape)
            .border(1.dp, line, shape)
            .selectableGroup(),
    ) {
        options.forEachIndexed { index, (value, label) ->
            val on = value == selected
            if (index > 0) Box(Modifier.width(1.dp).heightIn(min = 48.dp).background(line))
            Box(
                contentAlignment = Alignment.Center,
                modifier = Modifier
                    .weight(1f)
                    .heightIn(min = 48.dp)
                    .background(
                        when {
                            !on -> Color.Transparent
                            look.graphite -> colors.onSurface
                            else -> colors.secondaryContainer
                        },
                    )
                    .selectable(selected = on, role = Role.RadioButton, onClick = { onSelect(value) }),
            ) {
                Text(
                    label,
                    style = look.words.copy(fontFamily = look.fonts.sans, fontSize = 14.sp, fontWeight = FontWeight.SemiBold),
                    color = when {
                        !on -> colors.onSurface
                        look.graphite -> colors.surface
                        else -> colors.onSecondaryContainer
                    },
                    textAlign = TextAlign.Center,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.padding(horizontal = 4.dp),
                )
            }
        }
    }
}

@Composable
private fun SwitchRow(label: String, checked: Boolean, hint: String? = null, onChecked: (Boolean) -> Unit) {
    val look = LocalDeskLook.current
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            // The whole row, read once with its state.
            .toggleable(value = checked, role = Role.Switch, onValueChange = onChecked),
    ) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(label, style = look.words.copy(fontFamily = look.fonts.sans, fontSize = 16.sp), color = MaterialTheme.colorScheme.onSurface)
            if (hint != null) {
                Text(
                    hint,
                    style = look.words.copy(fontFamily = look.fonts.sans, fontSize = 13.sp),
                    color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.85f),
                )
            }
        }
        Switch(
            checked = checked,
            onCheckedChange = null,
            colors = nectarSwitchColors(),
        )
    }
}
