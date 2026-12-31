// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import androidx.annotation.DrawableRes
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.RadioButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import app.nectarlink.android.ui.kit.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.layoutId
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.buttonShape
import app.nectarlink.android.ui.kit.cardRadius
import app.nectarlink.android.ui.kit.labelStyle
import app.nectarlink.android.ui.kit.labelText
import app.nectarlink.android.ui.theme.LocalGlassTheme
import app.nectarlink.android.ui.theme.LocalGraphiteTheme
import app.nectarlink.android.ui.theme.LocalHiveTheme
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.Tokens
import app.nectarlink.android.ui.theme.glassModalContainerColor
import app.nectarlink.android.ui.theme.glassModalScrimColor
import app.nectarlink.android.ui.theme.hiveAmoledEdge
import app.nectarlink.android.ui.theme.liquidGlassCard
import app.nectarlink.android.ui.theme.nectarSwitchColors
import kotlinx.coroutines.delay

/** Text past this scale puts a row's value under its title instead of beside it. */
private const val LARGE_TEXT_SCALE = 1.3f

/** Greyed out text stays readable (it was 0.38, too faint). */
internal const val DISABLED_ALPHA = 0.62f

/** Each row is at least this tall: one easy target for a thumb. */
internal val ROW_MIN_HEIGHT = 56.dp

@Composable
internal fun largeText(): Boolean = LocalDensity.current.fontScale >= LARGE_TEXT_SCALE

/** The test tag a row carries, so tests and landing find it. */
internal fun rowTag(key: String) = "row:$key"

internal fun androidx.compose.ui.graphics.drawscope.DrawScope.drawStartBar(color: Color) {
    val width = 3.dp.toPx()
    val x = if (layoutDirection == androidx.compose.ui.unit.LayoutDirection.Rtl) size.width - width else 0f
    drawRect(color, topLeft = Offset(x, 0f), size = Size(width, size.height))
}

/**
 * Where each row of the page on screen sits, for landing on one: rows report their
 * place here, and the page scrolls to the row a search result or a link named.
 */
@Stable
internal class RowAnchors {
    private val rows = HashMap<String, LayoutCoordinates>()
    var content: LayoutCoordinates? = null

    fun put(key: String, coordinates: LayoutCoordinates) {
        rows[key] = coordinates
    }

    /** The row's top within the scrolled content, or null if it isn't on the page. */
    fun topOf(key: String): Float? {
        val row = rows[key]?.takeIf { it.isAttached } ?: return null
        val inside = content?.takeIf { it.isAttached } ?: return null
        return inside.localPositionOf(row, Offset.Zero).y
    }
}

internal val LocalRowAnchors = compositionLocalOf<RowAnchors?> { null }

/** The row lighting up right now, set once its page has scrolled to it. */
internal val LocalRowFlash = compositionLocalOf<SettingsHighlight?> { null }

/**
 * A row's place for landing, its test tag, and the short light behind it when a search
 * result or a link lands on it: a soft tint that fades (Graphite: an ink bar and the
 * raised paper colour). With reduced motion it's the same light, nothing moves.
 */
@Composable
internal fun Modifier.settingsRow(key: String): Modifier {
    val anchors = LocalRowAnchors.current
    val flash = LocalRowFlash.current
    val glow = remember(key) { Animatable(0f) }
    val graphite = LocalGraphiteTheme.current
    val primary = MaterialTheme.colorScheme.primary
    val raised = MaterialTheme.colorScheme.surfaceContainerHighest
    LaunchedEffect(flash) {
        if (flash != null && flash.row == key) {
            glow.snapTo(1f)
            delay(450)
            glow.animateTo(0f, tween(1350, easing = LinearEasing))
        }
    }
    return this
        .testTag(rowTag(key))
        .then(if (anchors != null) Modifier.onGloballyPositioned { anchors.put(key, it) } else Modifier)
        .drawBehind {
            val a = glow.value
            if (a <= 0f) return@drawBehind
            if (graphite) {
                drawRect(raised.copy(alpha = a))
                drawStartBar(primary.copy(alpha = a))
            } else {
                drawRect(primary.copy(alpha = 0.22f * a))
            }
        }
}

/** Marks a row that leads with an icon, so the line above it starts past the icon. */
internal const val LEAD_INSET = "settings-lead-inset"

/** Where the card's hairlines go, found while it places its rows. */
private class CardLines {
    val ys = ArrayList<Float>()
    val lead = ArrayList<Boolean>()
}

/** A group's name above its card: a heading for TalkBack. Graphite: mono, a short one in capitals. */
@Composable
internal fun GroupLabel(text: String, modifier: Modifier = Modifier, top: Dp = 22.dp) {
    val graphite = LocalGraphiteTheme.current
    Text(
        labelText(text),
        style = labelStyle(text, MaterialTheme.typography.labelLarge),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = modifier
            .padding(start = if (graphite) 4.dp else 20.dp, top = top, bottom = 8.dp, end = 16.dp)
            .semantics { heading() },
    )
}

/** A card with its group's name over it, or a small gap when the group has none. */
@Composable
internal fun SettingsGroup(label: String?, content: @Composable SettingsCardScope.() -> Unit) {
    if (label != null) GroupLabel(label) else Spacer(Modifier.size(12.dp))
    SettingsCardColumn(content)
}

/** What the rows of a card are written in: marks them as rows of a [SettingsCardColumn]. */
internal object SettingsCardScope

/**
 * A card of rows. Graphite's cards are the page's own colour, so they draw a 1 px
 * outlineVariant border; Bloom's are filled. A hairline sits between the rows that show,
 * however many are conditional, past the icon of a row that leads with one.
 */
@Composable
internal fun SettingsCardColumn(content: @Composable SettingsCardScope.() -> Unit) {
    val glass = LocalGlassTheme.current
    val graphite = LocalGraphiteTheme.current
    val scheme = MaterialTheme.colorScheme
    val radius = cardRadius()
    // Hive AMOLED: full-strength hairlines, which vanish on black at 60%, and a honey edge.
    val hiveEdge = hiveAmoledEdge()
    val line = scheme.outlineVariant.copy(alpha = if (glass || hiveEdge.alpha > 0f) 1f else 0.6f)
    val lines = remember { CardLines() }
    Layout(
        content = { SettingsCardScope.content() },
        modifier = Modifier
            .fillMaxWidth()
            .liquidGlassCard(
                cornerRadius = radius,
                isGlass = glass,
                baseColor = if (graphite) Color.Transparent else scheme.surfaceContainer,
                outlineColor = if (glass || graphite) scheme.outlineVariant else hiveEdge,
            )
            .clip(RoundedCornerShape(radius))
            .drawWithContent {
                drawContent()
                val stroke = 1.dp.toPx()
                val end = 16.dp.toPx()
                val ltr = layoutDirection == androidx.compose.ui.unit.LayoutDirection.Ltr
                lines.ys.forEachIndexed { i, y ->
                    val start = (if (lines.lead[i]) 56.dp else 16.dp).toPx()
                    val x0 = if (ltr) start else end
                    val x1 = size.width - (if (ltr) end else start)
                    drawLine(line, Offset(x0, y), Offset(x1, y), strokeWidth = stroke)
                }
            },
    ) { measurables, constraints ->
        val loose = constraints.copy(minHeight = 0)
        val shown = measurables
            .map { it.measure(loose) to (it.layoutId == LEAD_INSET) }
            .filter { it.first.height > 0 }
        val height = shown.sumOf { it.first.height }
        lines.ys.clear()
        lines.lead.clear()
        layout(constraints.maxWidth, height.coerceIn(constraints.minHeight, constraints.maxHeight)) {
            var y = 0
            shown.forEachIndexed { i, (placeable, lead) ->
                if (i > 0) {
                    lines.ys += y.toFloat()
                    lines.lead += lead
                }
                placeable.placeRelative(0, y)
                y += placeable.height
            }
        }
    }
}

/** A row's title and hint, and its [value] under them when it doesn't go beside ([ValueRow]). */
@Composable
private fun RowText(title: String, hint: String?, value: String?, dim: Boolean, hintColor: Color? = null, hintIcon: Boolean = false, modifier: Modifier) {
    val scheme = MaterialTheme.colorScheme
    Column(modifier) {
        Text(
            title,
            style = MaterialTheme.typography.bodyLarge.copy(fontWeight = FontWeight.Medium),
            color = scheme.onSurface.copy(alpha = if (dim) DISABLED_ALPHA else 1f),
        )
        if (!hint.isNullOrEmpty()) {
            Row(verticalAlignment = Alignment.Top, modifier = Modifier.padding(top = 2.dp)) {
                if (hintIcon) {
                    Icon(
                        painterResource(NectarIcons.Pref.Warning),
                        contentDescription = null,
                        tint = hintColor ?: scheme.onSurfaceVariant,
                        modifier = Modifier.padding(end = 4.dp, top = 1.dp).size(16.dp),
                    )
                }
                Text(
                    hint,
                    style = MaterialTheme.typography.bodyMedium,
                    color = (hintColor ?: scheme.onSurfaceVariant).copy(alpha = if (dim) DISABLED_ALPHA else 1f),
                )
            }
        }
        if (!value.isNullOrEmpty()) {
            Text(
                value,
                style = MaterialTheme.typography.bodyMedium,
                color = scheme.onSurfaceVariant,
                modifier = Modifier.padding(top = 2.dp),
            )
        }
    }
}

@Composable
private fun LeadIcon(@DrawableRes icon: Int?) {
    if (icon == null) return
    Icon(
        painterResource(icon),
        contentDescription = null,
        tint = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.size(24.dp),
    )
}

/** The most of a row's width its title and value may take side by side. */
private const val BESIDE_SHARE = 0.6f

/** A value this short always fits beside its title. */
private const val SHORT_VALUE = 12

/**
 * Lays a row out with [content], telling it whether the value goes under the title: with
 * large text, or when the two together would leave the hint a thin column.
 */
@Composable
private fun ValueRow(title: String, value: String?, modifier: Modifier, content: @Composable (under: Boolean) -> Unit) {
    if (value == null || value.length <= SHORT_VALUE || largeText()) {
        Box(modifier) { content(largeText()) }
        return
    }
    val measurer = rememberTextMeasurer()
    val titleStyle = MaterialTheme.typography.bodyLarge
    val valueStyle = MaterialTheme.typography.bodyMedium
    BoxWithConstraints(modifier) {
        val room = constraints.maxWidth
        val under = remember(title, value, room, titleStyle, valueStyle) {
            val both = measurer.measure(title, titleStyle, maxLines = 1).size.width +
                measurer.measure(value, valueStyle, maxLines = 1).size.width
            both > room * BESIDE_SHARE
        }
        content(under)
    }
}

@Composable
private fun RowValue(value: String?) {
    if (value.isNullOrEmpty()) return
    Text(
        value,
        style = MaterialTheme.typography.bodyMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        modifier = Modifier.widthIn(max = 160.dp),
    )
}

/** What a row needs before its switch does anything, and how to get it. */
internal enum class Needs { ELEVATED, ASSIST }

/** A second control under a switch (Forget them, Clear): its own target for TalkBack. */
internal data class RowAction(val label: String, val onClick: () -> Unit)

/**
 * A setting that's on or off. The whole row is one switch for touch and TalkBack (its
 * title, hint and state read as one); a reason line with its own button, or a second
 * action, sits below as separate controls, never inside the switch.
 *
 * With [needs] unmet the switch can't be turned on: it says "Needs Elevated" and offers
 * **Set up**, instead of sitting on and doing nothing. One left on can still be turned off.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun SettingsCardScope.SwitchRow(
    key: String,
    title: String,
    hint: String?,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
    enabled: Boolean = true,
    needs: Needs? = null,
    needsMet: Boolean = true,
    onSetUp: (() -> Unit)? = null,
    @DrawableRes icon: Int? = null,
    action: RowAction? = null,
    note: (@Composable () -> Unit)? = null,
) {
    val blocked = needs != null && !needsMet
    // Blocked, it can still be turned off: nobody is stuck with a switch left on.
    val active = enabled && (!blocked || checked)
    Column(
        Modifier
            .fillMaxWidth()
            .then(if (icon != null) Modifier.layoutId(LEAD_INSET) else Modifier)
            .settingsRow(key),
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(16.dp),
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = ROW_MIN_HEIGHT)
                .toggleable(value = checked, enabled = active, role = Role.Switch, onValueChange = onCheckedChange)
                .padding(horizontal = 16.dp, vertical = 12.dp),
        ) {
            LeadIcon(icon)
            RowText(title, hint, null, dim = !active || blocked, modifier = Modifier.weight(1f))
            Switch(
                checked = checked,
                onCheckedChange = null,
                enabled = active,
                colors = nectarSwitchColors(),
            )
        }
        val reason = blocked && onSetUp != null
        if (reason || action != null || note != null) {
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.Center,
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = if (icon != null) 56.dp else 16.dp, end = 8.dp, bottom = 6.dp),
            ) {
                if (reason) {
                    NeedsLine(needs!!, Modifier.align(Alignment.CenterVertically))
                    TextButton(onClick = onSetUp!!) { Text(stringResource(R.string.elevated_set_up)) }
                }
                note?.invoke()
                if (action != null) TextButton(onClick = action.onClick) { Text(action.label) }
            }
        }
    }
}

/** "Needs Elevated" with its warning glyph, so the meaning never rests on colour. */
@Composable
internal fun NeedsLine(needs: Needs, modifier: Modifier = Modifier) {
    val color = warnColor()
    Row(verticalAlignment = Alignment.CenterVertically, modifier = modifier.padding(vertical = 4.dp)) {
        Icon(painterResource(NectarIcons.Pref.Warning), contentDescription = null, tint = color, modifier = Modifier.size(16.dp))
        Spacer(Modifier.size(6.dp))
        Text(
            stringResource(if (needs == Needs.ELEVATED) R.string.settings_needs_elevated else R.string.settings_needs_assist),
            style = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.Medium),
            color = color,
        )
    }
}

/**
 * The look's warning colour from the design tokens (amber, never green or a glow). The
 * glyph and the words carry the meaning; the colour only adds to it.
 */
@Composable
internal fun warnColor(): Color {
    val dark = MaterialTheme.colorScheme.surface.luminance() < 0.5f
    return when {
        LocalGraphiteTheme.current -> if (dark) Tokens.graphiteSlateWarning else Tokens.graphitePaperWarning
        LocalHiveTheme.current -> if (dark) Tokens.hiveCombWarning else Tokens.hiveWaxWarning
        else -> if (dark) Tokens.warningDark else Tokens.warningLight
    }
}

/** A row that opens a page, with its current value at the end. */
@Composable
internal fun SettingsCardScope.NavRow(
    key: String,
    title: String,
    hint: String? = null,
    value: String? = null,
    @DrawableRes icon: Int? = null,
    onClick: () -> Unit,
) {
    ValueRow(
        title = title,
        value = value,
        modifier = Modifier
            .fillMaxWidth()
            .then(if (icon != null) Modifier.layoutId(LEAD_INSET) else Modifier)
            .settingsRow(key)
            .semantics { if (value != null) stateDescription = value }
            .clickable(role = Role.Button, onClick = onClick),
    ) { under ->
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(16.dp),
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = ROW_MIN_HEIGHT)
                .padding(horizontal = 16.dp, vertical = 12.dp),
        ) {
            LeadIcon(icon)
            RowText(title, hint, value.takeIf { under }, dim = false, modifier = Modifier.weight(1f))
            if (!under) RowValue(value)
            Icon(
                painterResource(NectarIcons.Pref.Chevron),
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.size(20.dp),
            )
        }
    }
}

/** A row that opens a sheet of choices: its value at the end and a small arrow down. */
@Composable
internal fun SettingsCardScope.PickRow(
    key: String,
    title: String,
    hint: String? = null,
    value: String,
    @DrawableRes icon: Int? = null,
    action: RowAction? = null,
    onClick: () -> Unit,
) {
    Column(
        Modifier
            .fillMaxWidth()
            .then(if (icon != null) Modifier.layoutId(LEAD_INSET) else Modifier)
            .settingsRow(key),
    ) {
        ValueRow(
            title = title,
            value = value,
            modifier = Modifier
                .fillMaxWidth()
                .semantics { stateDescription = value }
                .clickable(role = Role.Button, onClick = onClick),
        ) { under ->
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(16.dp),
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = ROW_MIN_HEIGHT)
                    .padding(horizontal = 16.dp, vertical = 12.dp),
            ) {
                LeadIcon(icon)
                RowText(title, hint, value.takeIf { under }, dim = false, modifier = Modifier.weight(1f))
                if (!under) RowValue(value)
                Icon(
                    painterResource(NectarIcons.Pref.Expand),
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.size(20.dp),
                )
            }
        }
        if (action != null) {
            Row(Modifier.fillMaxWidth().padding(start = if (icon != null) 48.dp else 8.dp, bottom = 6.dp)) {
                TextButton(onClick = action.onClick) { Text(action.label) }
            }
        }
    }
}

/**
 * An Android permission: allowed reads quiet ("Allowed", Manage); off reads with a
 * warning glyph and the reason, and the row's one action is Allow. The whole row is
 * that action, so TalkBack has one target.
 */
@Composable
internal fun SettingsCardScope.PermissionRow(
    key: String,
    title: String,
    granted: Boolean,
    offText: String,
    onText: String? = null,
    actionLabel: String? = null,
    @DrawableRes icon: Int? = null,
    extra: (@Composable () -> Unit)? = null,
    onClick: () -> Unit,
) {
    val label = actionLabel ?: stringResource(if (granted) R.string.action_manage else R.string.action_allow)
    Column(
        Modifier
            .fillMaxWidth()
            .then(if (icon != null) Modifier.layoutId(LEAD_INSET) else Modifier)
            .settingsRow(key),
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(16.dp),
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = ROW_MIN_HEIGHT)
                .clickable(role = Role.Button, onClickLabel = label, onClick = onClick)
                .padding(horizontal = 16.dp, vertical = 12.dp),
        ) {
            LeadIcon(icon)
            RowText(
                title,
                if (granted) onText ?: stringResource(R.string.settings_allowed) else offText,
                null,
                dim = false,
                hintColor = if (granted) null else warnColor(),
                hintIcon = !granted,
                modifier = Modifier.weight(1f),
            )
            ButtonLook(label, filled = !granted)
        }
        if (extra != null) {
            Column(Modifier.fillMaxWidth().padding(start = if (icon != null) 56.dp else 16.dp, end = 8.dp, bottom = 6.dp)) {
                extra()
            }
        }
    }
}

/**
 * A button's look on a row that is itself the button: filled tonal for what needs doing,
 * outlined for what's done. It takes no clicks of its own.
 */
@Composable
internal fun ButtonLook(label: String, filled: Boolean) {
    val scheme = MaterialTheme.colorScheme
    val graphite = LocalGraphiteTheme.current
    val shape = buttonShape()
    val tonal = filled && !graphite
    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .heightIn(min = 40.dp)
            .clip(shape)
            .then(
                if (tonal) {
                    Modifier.drawBehind { drawRect(scheme.primaryContainer) }
                } else {
                    Modifier.border(BorderStroke(1.dp, if (filled) scheme.onSurface else scheme.outline), shape)
                },
            )
            .padding(horizontal = 18.dp, vertical = 8.dp),
    ) {
        Text(
            label,
            style = MaterialTheme.typography.labelLarge,
            color = if (tonal) scheme.onPrimaryContainer else scheme.onSurface,
            maxLines = 1,
        )
    }
}

/**
 * A row with a button at its end (Clear, Reset, Check): the button is the control. [otherHints] are
 * what [hint] says at other moments: the row is as high as the longest of them needs, so it stays
 * still when one follows the other.
 */
@Composable
internal fun SettingsCardScope.ActionRow(
    key: String,
    title: String,
    hint: String? = null,
    button: String?,
    danger: Boolean = false,
    outlined: Boolean = false,
    enabled: Boolean = true,
    otherHints: List<String> = emptyList(),
    @DrawableRes icon: Int? = null,
    onClick: () -> Unit = {},
) {
    val large = largeText()
    val scheme = MaterialTheme.colorScheme
    // A drawn button ends where the other rows' do; a text one's words do.
    val end = if (outlined) 16.dp else 4.dp
    val content: @Composable () -> Unit = {
        if (button != null) {
            val colors = if (danger) {
                androidx.compose.material3.ButtonDefaults.textButtonColors(contentColor = scheme.error)
            } else {
                androidx.compose.material3.ButtonDefaults.textButtonColors()
            }
            if (outlined) {
                app.nectarlink.android.ui.kit.OutlinedButton(onClick = onClick, enabled = enabled) { Text(button) }
            } else {
                TextButton(onClick = onClick, enabled = enabled, colors = colors) { Text(button) }
            }
        }
    }
    val text: @Composable (Modifier) -> Unit = { modifier ->
        Box(modifier, contentAlignment = Alignment.CenterStart) {
            // Only take their room: not drawn, and not there for a screen reader.
            otherHints.forEach { RowText(title, it, null, dim = false, modifier = Modifier.alpha(0f).clearAndSetSemantics {}) }
            RowText(title, hint, null, dim = false, modifier = Modifier)
        }
    }
    if (large) {
        Column(
            Modifier
                .fillMaxWidth()
                .then(if (icon != null) Modifier.layoutId(LEAD_INSET) else Modifier)
                .settingsRow(key)
                .heightIn(min = ROW_MIN_HEIGHT)
                .padding(start = 16.dp, end = end, top = 12.dp, bottom = 4.dp),
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                LeadIcon(icon)
                text(Modifier.weight(1f))
            }
            Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.CenterEnd) { content() }
        }
    } else {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(16.dp),
            modifier = Modifier
                .fillMaxWidth()
                .then(if (icon != null) Modifier.layoutId(LEAD_INSET) else Modifier)
                .settingsRow(key)
                .heightIn(min = ROW_MIN_HEIGHT)
                .padding(start = 16.dp, end = end, top = 8.dp, bottom = 8.dp),
        ) {
            LeadIcon(icon)
            text(Modifier.weight(1f).padding(vertical = 4.dp))
            content()
        }
    }
}

/** Text only: a fact about the phone, nothing to change. */
@Composable
internal fun SettingsCardScope.InfoRow(key: String, title: String, hint: String? = null, @DrawableRes icon: Int? = null) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
        modifier = Modifier
            .fillMaxWidth()
            .then(if (icon != null) Modifier.layoutId(LEAD_INSET) else Modifier)
            .settingsRow(key)
            .heightIn(min = ROW_MIN_HEIGHT)
            .semantics(mergeDescendants = true) {}
            .padding(horizontal = 16.dp, vertical = 12.dp),
    ) {
        LeadIcon(icon)
        RowText(title, hint, null, dim = false, modifier = Modifier.weight(1f))
    }
}

/** A row that leaves for somewhere else: a website, another screen of the app. */
@Composable
internal fun SettingsCardScope.LinkRow(
    key: String,
    title: String,
    hint: String? = null,
    @DrawableRes icon: Int? = null,
    external: Boolean = true,
    onClick: () -> Unit,
) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
        modifier = Modifier
            .fillMaxWidth()
            .then(if (icon != null) Modifier.layoutId(LEAD_INSET) else Modifier)
            .settingsRow(key)
            .heightIn(min = ROW_MIN_HEIGHT)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 12.dp),
    ) {
        LeadIcon(icon)
        RowText(title, hint, null, dim = false, modifier = Modifier.weight(1f))
        Icon(
            painterResource(if (external) NectarIcons.Pref.Open else NectarIcons.Pref.Chevron),
            contentDescription = null,
            tint = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.size(20.dp),
        )
    }
}

/** A row with its title and a short choice (Mode, Resolution, buffer). */
@Composable
internal fun SettingsCardScope.SegmentRow(
    key: String,
    title: String,
    hint: String? = null,
    options: List<Pair<String, String>>,
    selected: String,
    enabled: Boolean = true,
    wrap: Boolean = false,
    onSelect: (String) -> Unit,
) {
    Column(
        Modifier
            .fillMaxWidth()
            .settingsRow(key)
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        RowText(title, hint, null, dim = !enabled, modifier = Modifier.fillMaxWidth())
        if (wrap) AdaptiveChoice(options, selected, title, enabled, onSelect)
        else Choice(options, selected, enabled, onSelect)
    }
}

/** Keep the segmented row when the widest translated label fits in every segment. */
@Composable
internal fun AdaptiveChoice(
    options: List<Pair<String, String>>,
    selected: String,
    contentLabel: String,
    enabled: Boolean = true,
    onSelect: (String) -> Unit,
) {
    val measurer = rememberTextMeasurer()
    val style = MaterialTheme.typography.labelLarge
    val padding = SegmentedButtonDefaults.ContentPadding
    val direction = LocalLayoutDirection.current
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val widest = options.maxOf { measurer.measure(it.second, style, maxLines = 1).size.width }
        val segment = with(LocalDensity.current) { widest.toDp() } +
            padding.calculateLeftPadding(direction) + padding.calculateRightPadding(direction)
        if (maxWidth >= segment.coerceAtLeast(48.dp) * options.size) {
            Choice(options, selected, enabled, onSelect)
        } else {
            ChoiceChips(options, selected, enabled, contentLabel, maxPerRow = 2, onSelect = onSelect)
        }
    }
}

/** Levels or other short choices that wrap onto more lines rather than squeeze. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun ChoiceChips(
    options: List<Pair<String, String>>,
    selected: String?,
    enabled: Boolean = true,
    contentLabel: String,
    maxPerRow: Int = Int.MAX_VALUE,
    onSelect: (String) -> Unit,
) {
    FlowRow(
        maxItemsInEachRow = maxPerRow,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
        modifier = Modifier.selectableGroup().semantics { contentDescription = contentLabel },
    ) {
        options.forEach { (value, label) ->
            FilterChip(
                selected = value == selected,
                onClick = { onSelect(value) },
                enabled = enabled,
                label = { Text(label) },
                colors = FilterChipDefaults.filterChipColors(
                    selectedContainerColor = MaterialTheme.colorScheme.secondaryContainer,
                    selectedLabelColor = MaterialTheme.colorScheme.onSecondaryContainer,
                ),
                modifier = Modifier.heightIn(min = 48.dp),
            )
        }
    }
}

/** Touchpad speed and the like: a title with its value, and a slider under it. */
@Composable
internal fun SettingsCardScope.SliderRow(
    key: String,
    title: String,
    value: Float,
    valueText: String,
    range: ClosedFloatingPointRange<Float>,
    onChange: (Float) -> Unit,
) {
    Column(
        Modifier
            .fillMaxWidth()
            .settingsRow(key)
            .padding(horizontal = 16.dp, vertical = 12.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                title,
                style = MaterialTheme.typography.bodyLarge.copy(fontWeight = FontWeight.Medium),
                modifier = Modifier.weight(1f),
            )
            Text(valueText, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Slider(
            value = value,
            onValueChange = onChange,
            valueRange = range,
            modifier = Modifier.semantics {
                contentDescription = title
                stateDescription = valueText
            },
        )
    }
}

/** A free-form row inside a card, for the few blocks that aren't a plain row. */
@Composable
internal fun SettingsCardScope.BlockRow(key: String, content: @Composable () -> Unit) {
    Column(
        Modifier
            .fillMaxWidth()
            .settingsRow(key)
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) { content() }
}

/** A short note under a card, or at the top of a page. */
@Composable
internal fun PageNote(text: String, modifier: Modifier = Modifier) {
    Text(
        text,
        style = MaterialTheme.typography.bodyMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = modifier.padding(start = 20.dp, end = 20.dp, top = 6.dp),
    )
}

/** One choice in a sheet or a list of radio rows: the whole row picks it. */
@Composable
internal fun RadioOption(label: String, selected: Boolean, onSelect: () -> Unit, enabled: Boolean = true, leading: (@Composable () -> Unit)? = null) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = ROW_MIN_HEIGHT)
            .selectable(selected = selected, enabled = enabled, role = Role.RadioButton, onClick = onSelect)
            .padding(horizontal = 24.dp),
    ) {
        RadioButton(selected = selected, onClick = null, enabled = enabled)
        leading?.invoke()
        Text(
            label,
            style = MaterialTheme.typography.bodyLarge,
            color = MaterialTheme.colorScheme.onSurface.copy(alpha = if (enabled) 1f else DISABLED_ALPHA),
        )
    }
}

/** A sheet of choices from the bottom, one picked; long lists scroll. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ChoiceSheet(
    title: String,
    options: List<Pair<String, String>>,
    selected: String?,
    onSelect: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val state = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = state,
        containerColor = glassModalContainerColor(),
        contentColor = MaterialTheme.colorScheme.onSurface,
        scrimColor = glassModalScrimColor(),
    ) {
        Column(Modifier.fillMaxWidth().padding(bottom = 24.dp)) {
            Text(
                title,
                style = MaterialTheme.typography.titleLarge,
                modifier = Modifier.padding(start = 24.dp, end = 24.dp, bottom = 8.dp).semantics { heading() },
            )
            Column(
                Modifier
                    .fillMaxWidth()
                    .heightIn(max = 480.dp)
                    .verticalScroll(rememberScrollState())
                    .selectableGroup(),
            ) {
                options.forEach { (value, label) ->
                    RadioOption(label, value == selected, onSelect = { onSelect(value) })
                }
            }
        }
    }
}

/** Gives rows their landing places and the light, for one scrolled page. */
@Composable
internal fun ProvideRowLanding(anchors: RowAnchors, flash: SettingsHighlight?, content: @Composable () -> Unit) {
    CompositionLocalProvider(LocalRowAnchors provides anchors, LocalRowFlash provides flash, content = content)
}

/**
 * Lands on [highlight]'s row once the page has settled: scrolls it a third of the way
 * down the screen, then lights it up. [onLanded] clears it so it doesn't light again.
 */
@Composable
internal fun RowLanding(
    page: SettingsPage,
    highlight: SettingsHighlight?,
    anchors: RowAnchors,
    scroll: ScrollState,
    viewportHeight: () -> Int,
    onFlash: (SettingsHighlight) -> Unit,
) {
    val reduced = LocalReducedMotion.current
    LaunchedEffect(highlight) {
        val shown = highlight?.takeIf { it.page == page } ?: return@LaunchedEffect
        // After the page has slid in, and its rows have their places.
        delay(if (reduced) 60 else 340)
        val top = anchors.topOf(shown.row)
        if (top != null) {
            val target = (top - viewportHeight() / 3f).toInt().coerceIn(0, scroll.maxValue)
            if (reduced) scroll.scrollTo(target) else scroll.animateScrollTo(target)
        }
        onFlash(shown)
    }
}

/** A tonal surface for the card at the top of Settings and the few banners like it. */
@Composable
internal fun StatusSurface(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    val graphite = LocalGraphiteTheme.current
    val glass = LocalGlassTheme.current
    val scheme = MaterialTheme.colorScheme
    val hiveEdge = hiveAmoledEdge()
    Surface(
        shape = RoundedCornerShape(cardRadius()),
        color = if (graphite) Color.Transparent else scheme.surfaceContainer,
        border = when {
            graphite -> BorderStroke(1.dp, scheme.outline)
            glass -> BorderStroke(1.dp, scheme.outlineVariant)
            hiveEdge.alpha > 0f -> BorderStroke(1.dp, hiveEdge)
            else -> null
        },
        modifier = modifier.fillMaxWidth(),
    ) { content() }
}
