// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import androidx.annotation.DrawableRes
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.mutableIntStateOf
import app.nectarlink.android.ui.kit.Button
import app.nectarlink.android.ui.kit.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.layout.layoutId
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.theme.LocalGraphiteTheme
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.Motion

/** What the home list shows, gathered by the screen; kept plain so tests can build it. */
internal data class SettingsHomeModel(
    val devices: List<SettingsDevice>,
    val ownName: String,
    val needs: List<NeedsYou>,
    val level: PowerLevel,
    val summaries: Map<SettingsSection, List<SummaryPart>>,
    /** Nothing at all is off, not even a permission nothing wants yet. */
    val everythingAllowed: Boolean = true,
)

/**
 * Settings' home: a big title that sits low, so the rows land under the thumb, and
 * shrinks into the bar as it scrolls; search; the card for what needs you (only then);
 * your devices; this phone's sections; the app's. [selected] lights the row whose page
 * shows beside the list on a wide screen.
 */
@Composable
internal fun SettingsHome(
    model: SettingsHomeModel,
    heroHeight: Dp,
    bottomPadding: Dp,
    highlight: SettingsHighlight?,
    onHighlightShown: (SettingsHighlight) -> Unit,
    onOpen: (SettingsPage) -> Unit,
    onSearch: () -> Unit,
    onPair: () -> Unit,
    onRename: () -> Unit,
    onFix: (NeedsYou) -> Unit,
    modifier: Modifier = Modifier,
    selected: SettingsPage? = null,
) {
    val scroll = rememberScrollState()
    val anchors = remember { RowAnchors() }
    val density = LocalDensity.current
    // The title's real height: large text can need more than the least it gets. Without a big
    // title the bar has it from the start.
    var heroPx by remember { mutableIntStateOf(0) }
    val collapsed by remember(scroll, heroHeight, density) {
        derivedStateOf { heroHeight == 0.dp || (heroPx > 0 && scroll.value > heroPx - with(density) { 8.dp.toPx() }) }
    }
    val lifted by remember(scroll) { derivedStateOf { collapsed && scroll.value > 0 } }
    val viewport = remember { intArrayOf(0) }
    var flash by remember { mutableStateOf<SettingsHighlight?>(null) }
    RowLanding(
        page = SettingsPage.Home,
        highlight = highlight,
        anchors = anchors,
        scroll = scroll,
        viewportHeight = { viewport[0] },
        onFlash = {
            flash = it
            onHighlightShown(it)
        },
    )
    Column(modifier.fillMaxSize()) {
        SettingsTopBar(
            title = stringResource(R.string.settings_title),
            onBack = null,
            titleShown = collapsed,
            lifted = lifted,
            actions = {
                AnimatedVisibility(visible = collapsed) {
                    IconButton(onClick = onSearch, modifier = Modifier.size(48.dp)) {
                        Icon(painterResource(NectarIcons.Pref.Search), contentDescription = stringResource(R.string.settings_search))
                    }
                }
            },
        )
        Box(
            Modifier
                .fillMaxWidth()
                .weight(1f)
                .onSizeChanged { viewport[0] = it.height },
            contentAlignment = Alignment.TopCenter,
        ) {
            ProvideRowLanding(anchors, flash) {
                Column(
                    Modifier
                        .fillMaxSize()
                        .verticalScroll(scroll),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Column(
                        Modifier
                            .widthIn(max = 720.dp)
                            .fillMaxWidth()
                            .onGloballyPositioned { anchors.content = it }
                            .padding(start = 16.dp, end = 16.dp, bottom = bottomPadding),
                    ) {
                        if (heroHeight > 0.dp) Box(
                            Modifier.fillMaxWidth().heightIn(min = heroHeight).onSizeChanged { heroPx = it.height },
                            contentAlignment = Alignment.BottomStart,
                        ) {
                            Text(
                                stringResource(R.string.settings_title),
                                style = heroTitleStyle(),
                                modifier = Modifier.padding(start = 4.dp, bottom = 14.dp).semantics { heading() },
                            )
                        }
                        SearchField(onSearch)
                        Spacer(Modifier.height(12.dp))
                        NeedsYouCard(model.needs, model.level, model.everythingAllowed, onFix, onMore = { onOpen(SettingsPage.Section(SettingsSection.POWER)) })
                        GroupLabel(stringResource(R.string.settings_group_devices))
                        DevicesCard(model.devices, model.ownName, selected, onOpen, onPair, onRename)
                        GroupLabel(stringResource(R.string.settings_group_phone))
                        SectionsCard(SettingsSection.entries.filter { !it.app }, model, selected, onOpen)
                        GroupLabel(stringResource(R.string.settings_group_app))
                        SectionsCard(SettingsSection.entries.filter { it.app }, model, selected, onOpen)
                    }
                }
            }
        }
    }
}

/** The search field on the home list: a tap opens search with the keyboard up. */
@Composable
private fun SearchField(onSearch: () -> Unit) {
    val graphite = LocalGraphiteTheme.current
    val scheme = MaterialTheme.colorScheme
    val shape = RoundedCornerShape(if (graphite) 3.dp else 28.dp)
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .clip(shape)
            .then(
                if (graphite) {
                    Modifier.border(BorderStroke(1.dp, scheme.outlineVariant), shape)
                } else {
                    Modifier.drawBehind { drawRect(scheme.surfaceContainerHigh) }
                },
            )
            .clickable(role = Role.Button, onClick = onSearch)
            .padding(horizontal = 16.dp)
            .testTag("settings-search-field"),
    ) {
        Icon(painterResource(NectarIcons.Pref.Search), contentDescription = null, tint = scheme.onSurfaceVariant, modifier = Modifier.size(24.dp))
        Text(stringResource(R.string.settings_search), style = MaterialTheme.typography.bodyLarge, color = scheme.onSurfaceVariant)
    }
}

/**
 * The card at the top, only while something needs you: up to three, each with one
 * button, then "And N more", so its count is always what it lists. A row folds away once
 * Android says yes, not on the tap: a "no", or a prompt Android didn't show, leaves it
 * there. With nothing needed it's one quiet line instead, which says "Everything's allowed"
 * only when [everythingAllowed].
 */
@Composable
internal fun NeedsYouCard(
    needs: List<NeedsYou>,
    level: PowerLevel,
    everythingAllowed: Boolean,
    onFix: (NeedsYou) -> Unit,
    onMore: () -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    if (needs.isEmpty()) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 6.dp, vertical = 4.dp)
                .semantics(mergeDescendants = true) {}
                .testTag("settings-needs-none"),
        ) {
            Icon(painterResource(NectarIcons.Pref.CheckCircle), contentDescription = null, tint = scheme.primary, modifier = Modifier.size(18.dp))
            Text(
                stringResource(
                    if (everythingAllowed) R.string.settings_needs_none else R.string.settings_needs_none_quiet,
                    stringResource(level.title),
                ),
                style = MaterialTheme.typography.bodyMedium,
                color = scheme.onSurfaceVariant,
            )
        }
        return
    }
    val (shown, more) = needsYouCard(needs)
    val rows = rememberFoldingRows(shown)
    val warn = warnColor()
    val reduced = LocalReducedMotion.current
    StatusSurface(Modifier.testTag("settings-needs-you")) {
        Column {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 14.dp, bottom = 4.dp).semantics { heading() },
            ) {
                Icon(painterResource(NectarIcons.Pref.Warning), contentDescription = null, tint = warn, modifier = Modifier.size(18.dp))
                Text(
                    pluralStringResource(R.plurals.settings_needs_you, needs.size, needs.size),
                    style = MaterialTheme.typography.labelLarge,
                    color = warn,
                )
            }
            rows.forEach { (item, visible) ->
                AnimatedVisibility(
                    visibleState = visible,
                    enter = if (reduced) fadeIn(Motion.fade(Motion.FAST)) else fadeIn(Motion.fade()) + expandVertically(Motion.standard()),
                    exit = if (reduced) fadeOut(Motion.fade(Motion.FAST)) else fadeOut(Motion.fade()) + shrinkVertically(Motion.standard()),
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                        modifier = Modifier
                            .fillMaxWidth()
                            .heightIn(min = ROW_MIN_HEIGHT)
                            .padding(horizontal = 16.dp, vertical = 8.dp)
                            .testTag("needs:${item.name}"),
                    ) {
                        Column(Modifier.weight(1f).semantics(mergeDescendants = true) {}) {
                            Text(stringResource(item.title), style = MaterialTheme.typography.bodyLarge)
                            Text(stringResource(item.body), style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant)
                        }
                        FilledTonalButton(onClick = { onFix(item) }) { Text(stringResource(item.action)) }
                    }
                }
            }
            if (more > 0) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = 48.dp)
                        .clickable(role = Role.Button, onClick = onMore)
                        .padding(horizontal = 16.dp, vertical = 8.dp)
                        .testTag("settings-needs-more"),
                ) {
                    Text(
                        pluralStringResource(R.plurals.settings_needs_more, more, more),
                        style = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.Medium),
                        modifier = Modifier.weight(1f),
                    )
                    Icon(painterResource(NectarIcons.Pref.Chevron), contentDescription = null, tint = scheme.onSurfaceVariant, modifier = Modifier.size(20.dp))
                }
            } else {
                Spacer(Modifier.height(6.dp))
            }
        }
    }
}

/**
 * The card's rows with whether each shows: [shown] in order, and a row that just left
 * stays in its place while it folds away. Rows there when the card first shows don't
 * animate in.
 */
@Composable
private fun rememberFoldingRows(shown: List<NeedsYou>): List<Pair<NeedsYou, MutableTransitionState<Boolean>>> {
    val states = remember { mutableMapOf<NeedsYou, MutableTransitionState<Boolean>>() }
    val firstShow = states.isEmpty()
    shown.forEach { item -> states.getOrPut(item) { MutableTransitionState(firstShow) }.targetState = true }
    states.forEach { (item, state) -> if (item !in shown) state.targetState = false }
    // Folded away: gone from the card.
    states.entries.removeAll { (item, state) -> item !in shown && state.isIdle && !state.currentState }
    return foldingOrder(shown, states.keys).map { it to states.getValue(it) }
}

/** [shown] and the rows still in the card while they fold away ([listed]), in the card's order. */
internal fun foldingOrder(shown: List<NeedsYou>, listed: Set<NeedsYou>): List<NeedsYou> =
    NeedsYou.entries.filter { it in shown || it in listed }

/** A device's round badge (Graphite: a square outline), dimmer while it's not connected. */
@Composable
internal fun DeviceBadge(@DrawableRes icon: Int, online: Boolean, size: Dp = 40.dp) {
    val scheme = MaterialTheme.colorScheme
    val graphite = LocalGraphiteTheme.current
    val shape = if (graphite) RoundedCornerShape(3.dp) else CircleShape
    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .size(size)
            .clip(shape)
            .then(
                when {
                    graphite -> Modifier.border(BorderStroke(1.dp, if (online) scheme.outline else scheme.outlineVariant), shape)
                    online -> Modifier.drawBehind { drawRect(scheme.primaryContainer) }
                    else -> Modifier.drawBehind { drawRect(scheme.surfaceContainerHighest) }
                },
            ),
    ) {
        Icon(
            painterResource(icon),
            contentDescription = null,
            tint = when {
                graphite -> if (online) scheme.onSurface else scheme.onSurfaceVariant
                online -> scheme.onPrimaryContainer
                else -> scheme.onSurfaceVariant
            },
            modifier = Modifier.size(size * 0.55f),
        )
    }
}

/** "Connected" with the theme's own dot (never green), or "Not connected" with a ring. */
@Composable
internal fun ConnectionLine(online: Boolean) {
    val scheme = MaterialTheme.colorScheme
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Spacer(
            Modifier
                .size(8.dp)
                .drawBehind {
                    if (online) {
                        drawCircle(scheme.primary)
                    } else {
                        drawCircle(scheme.outline, style = androidx.compose.ui.graphics.drawscope.Stroke(1.5.dp.toPx()))
                    }
                },
        )
        Text(
            stringResource(if (online) R.string.connected else R.string.not_connected),
            style = MaterialTheme.typography.bodyMedium,
            color = scheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun DevicesCard(
    devices: List<SettingsDevice>,
    ownName: String,
    selected: SettingsPage?,
    onOpen: (SettingsPage) -> Unit,
    onPair: () -> Unit,
    onRename: () -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    SettingsCardColumn {
        if (devices.isEmpty()) {
            Column(
                Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 20.dp).settingsRow(SettingRow.PAIR.key),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(stringResource(R.string.settings_no_devices_title), style = MaterialTheme.typography.titleMedium, modifier = Modifier.semantics { heading() })
                Text(stringResource(R.string.settings_no_devices_body), style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant)
                Spacer(Modifier.height(10.dp))
                Button(onClick = onPair) { Text(stringResource(R.string.settings_pair_device)) }
            }
        } else {
            devices.forEach { device ->
                DeviceRow(device, selected?.let { it == SettingsPage.Device(device.id) }) { onOpen(SettingsPage.Device(device.id)) }
            }
            HomeRow(
                key = SettingRow.PAIR.key,
                title = stringResource(R.string.settings_pair_device),
                lead = { DeviceBadge(NectarIcons.Pref.Add, online = false) },
                onClick = onPair,
            )
        }
        HomeRow(
            key = SettingRow.OWN_NAME.key,
            title = stringResource(R.string.settings_own_name),
            hint = ownName,
            lead = {
                Box(Modifier.size(40.dp), contentAlignment = Alignment.Center) {
                    Icon(painterResource(NectarIcons.Pref.Name), contentDescription = null, tint = scheme.onSurfaceVariant, modifier = Modifier.size(24.dp))
                }
            },
            onClick = onRename,
        )
    }
}

@Composable
private fun DeviceRow(device: SettingsDevice, selected: Boolean?, onClick: () -> Unit) {
    HomeRow(
        key = "home.dev.${device.id}",
        title = device.name,
        selected = selected,
        chevron = true,
        lead = { DeviceBadge(if (device.isPc) NectarIcons.Pref.Pc else NectarIcons.Pref.Phone, device.online) },
        below = { ConnectionLine(device.online) },
        onClick = onClick,
    )
}

/** A row on the home list: a badge or icon, a title, and what's inside or its state. */
@Composable
private fun HomeRow(
    key: String,
    title: String,
    hint: String? = null,
    hintWarn: Boolean = false,
    /** Whether its page shows beside the list, or null where there's no beside: a phone's rows are only buttons. */
    selected: Boolean? = null,
    chevron: Boolean = false,
    lead: @Composable () -> Unit,
    below: (@Composable () -> Unit)? = null,
    onClick: () -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val graphite = LocalGraphiteTheme.current
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
        modifier = Modifier
            .fillMaxWidth()
            .layoutId(LEAD_INSET)
            .then(
                if (selected == true) {
                    Modifier.drawBehind {
                        drawRect(if (graphite) scheme.surfaceContainerHighest else scheme.secondaryContainer)
                        if (graphite) drawStartBar(scheme.primary)
                    }
                } else {
                    Modifier
                },
            )
            .settingsRow(key)
            .heightIn(min = ROW_MIN_HEIGHT)
            .semantics { if (selected != null) this.selected = selected }
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 10.dp),
    ) {
        lead()
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.bodyLarge.copy(fontWeight = FontWeight.Medium))
            if (hint != null) {
                Text(
                    hint,
                    style = MaterialTheme.typography.bodyMedium,
                    color = if (hintWarn) warnColor() else scheme.onSurfaceVariant,
                )
            }
            below?.invoke()
        }
        if (chevron || hintWarn) {
            Icon(
                painterResource(if (hintWarn) NectarIcons.Pref.Warning else NectarIcons.Pref.Chevron),
                contentDescription = null,
                tint = if (hintWarn) warnColor() else scheme.onSurfaceVariant,
                modifier = Modifier.size(20.dp),
            )
        }
    }
}

@Composable
private fun SectionsCard(
    sections: List<SettingsSection>,
    model: SettingsHomeModel,
    selected: SettingsPage?,
    onOpen: (SettingsPage) -> Unit,
) {
    SettingsCardColumn {
        sections.forEach { section ->
            val warn = section == SettingsSection.POWER && model.needs.isNotEmpty()
            HomeRow(
                key = "home.${section.key}",
                title = stringResource(section.title),
                hint = summaryText(model.summaries[section].orEmpty()),
                hintWarn = warn,
                selected = selected?.let { it == SettingsPage.Section(section) },
                lead = {
                    Box(Modifier.size(24.dp), contentAlignment = Alignment.Center) {
                        Icon(painterResource(section.icon), contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(24.dp))
                    }
                },
                onClick = { onOpen(SettingsPage.Section(section)) },
            )
        }
    }
}

/** A summary's parts as one line: "Assist · 2 off". */
@Composable
internal fun summaryText(parts: List<SummaryPart>): String {
    val resources = androidx.compose.ui.platform.LocalResources.current
    return parts.joinToString(" · ") { part ->
        when (part) {
            is SummaryPart.Text -> part.text
            is SummaryPart.Plural -> resources.getQuantityString(part.id, part.count, part.count)
            is SummaryPart.Res -> if (part.args.isEmpty()) {
                resources.getString(part.id)
            } else {
                resources.getString(part.id, *part.args.map { if (it is ResArg) resources.getString(it.id) else it }.toTypedArray())
            }
        }
    }
}
