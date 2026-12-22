// SPDX-License-Identifier: GPL-3.0-or-later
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
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalLocale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.min
import androidx.compose.ui.unit.sp
import app.nectarlink.android.R
import app.nectarlink.android.notifications.BatteryLimits
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.settings.BatteryLimitsControls
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.nectarSwitchColors

/**
 * Customize (#1219): Background, Clock (font and layout), what to show, Night,
 * and the charging limits. Each change shows at once behind the sheet. A sheet
 * from the bottom in portrait; from the right in landscape, so the clock stays
 * in sight on its left.
 */
@Composable
internal fun DeskCustomize(
    visible: Boolean,
    style: DeskStyle,
    onStyle: (DeskStyle) -> Unit,
    limits: BatteryLimits,
    onLimits: (BatteryLimits) -> Unit,
    landscape: Boolean,
    onDismiss: () -> Unit,
) {
    val reduced = LocalReducedMotion.current
    AnimatedVisibility(visible = visible, enter = fadeIn(tween(250)), exit = fadeOut(tween(200))) {
        Box(
            Modifier
                .fillMaxSize()
                .background(Color.Black.copy(alpha = 0.55f))
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClickLabel = stringResource(R.string.desk_close_customize),
                    onClick = onDismiss,
                ),
        )
    }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val look = LocalDeskLook.current
        val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
        val panelWidth = min(360.dp, maxWidth * 0.56f)
        AnimatedVisibility(
            visible = visible,
            enter = when {
                reduced -> fadeIn(tween(120))
                landscape -> slideInHorizontally(GENTLE) { DeskDirection.customizeSlideOffset(it, rtl) }
                else -> slideInVertically(GENTLE) { it }
            },
            exit = when {
                reduced -> fadeOut(tween(120))
                landscape -> slideOutHorizontally(tween(300)) { DeskDirection.customizeSlideOffset(it, rtl) }
                else -> slideOutVertically(tween(300)) { it }
            },
            modifier = Modifier.align(if (landscape) Alignment.CenterEnd else Alignment.BottomCenter),
        ) {
            val shape = when {
                look.graphite -> RoundedCornerShape(0.dp)
                landscape -> RoundedCornerShape(topStart = 28.dp, bottomStart = 28.dp)
                else -> RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp)
            }
            Column(
                modifier = Modifier
                    .then(
                        if (landscape) {
                            Modifier.width(panelWidth).fillMaxHeight()
                        } else {
                            Modifier.fillMaxWidth().heightIn(max = maxHeight * 0.88f)
                        },
                    )
                    .clip(shape)
                    .background(if (look.graphite) MaterialTheme.colorScheme.surface else MaterialTheme.colorScheme.surfaceContainer)
                    .then(if (look.graphite) Modifier.border(1.dp, MaterialTheme.colorScheme.outlineVariant, shape) else Modifier)
                    // Taps on the sheet stay on the sheet.
                    .pointerInput(Unit) { detectTapGestures { } }
                    .verticalScroll(rememberScrollState())
                    .padding(start = 22.dp, end = 22.dp, top = 10.dp, bottom = 24.dp),
            ) {
                CustomizeBody(style, onStyle, limits, onLimits)
            }
        }
    }
}

/** The gentle spring for panels (docs/design/tokens.json). */
private val GENTLE = spring<IntOffset>(dampingRatio = 0.88f, stiffness = 220f)

@Composable
private fun CustomizeBody(
    style: DeskStyle,
    onStyle: (DeskStyle) -> Unit,
    limits: BatteryLimits,
    onLimits: (BatteryLimits) -> Unit,
) {
    val look = LocalDeskLook.current
    val colors = MaterialTheme.colorScheme
    Box(Modifier.size(14.dp))
    Text(
        stringResource(R.string.desk_customize),
        style = if (look.graphite) {
            TextStyle(fontFamily = look.fonts.serif, fontSize = 28.sp)
        } else {
            TextStyle(fontFamily = look.fonts.sans, fontSize = 22.sp, fontWeight = FontWeight.SemiBold)
        },
        color = colors.onSurface,
        modifier = Modifier.semantics { heading() },
    )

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
            Text(title, style = TextStyle(fontFamily = look.fonts.sans, fontSize = 16.sp), color = colors.onSurface)
            Text(summary, style = TextStyle(fontFamily = look.fonts.sans, fontSize = 13.sp), color = colors.onSurfaceVariant)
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

@Composable
private fun SectionLabel(text: String) {
    val look = LocalDeskLook.current
    val locale = LocalLocale.current.platformLocale
    Text(
        look.caps(text, locale),
        style = if (look.graphite) {
            TextStyle(fontFamily = look.fonts.mono, fontSize = 10.5.sp, letterSpacing = 0.12.em)
        } else {
            TextStyle(fontFamily = look.fonts.sans, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
        },
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(top = 16.dp, bottom = 8.dp).semantics { heading() },
    )
}

@Composable
private fun Note(text: String) {
    Text(
        text,
        style = TextStyle(fontFamily = LocalDeskLook.current.fonts.sans, fontSize = 12.5.sp),
        color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.8f),
        modifier = Modifier.padding(start = 2.dp, end = 2.dp, top = 2.dp, bottom = 4.dp),
    )
}

/** A row of choices, one picked, each 48 dp tall. */
@Composable
private fun <T> DeskSegmented(options: List<Pair<T, String>>, selected: T, onSelect: (T) -> Unit) {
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
                    style = TextStyle(fontFamily = look.fonts.sans, fontSize = 14.sp, fontWeight = FontWeight.SemiBold),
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
            Text(label, style = TextStyle(fontFamily = look.fonts.sans, fontSize = 16.sp), color = MaterialTheme.colorScheme.onSurface)
            if (hint != null) {
                Text(
                    hint,
                    style = TextStyle(fontFamily = look.fonts.sans, fontSize = 13.sp),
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
