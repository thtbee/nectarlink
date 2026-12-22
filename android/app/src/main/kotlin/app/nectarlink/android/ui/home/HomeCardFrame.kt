// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.VisibilityThreshold
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.collapse
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.expand
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.offset
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.TextButton
import app.nectarlink.android.ui.kit.buttonShape
import app.nectarlink.android.ui.kit.cardBorder
import app.nectarlink.android.ui.kit.cardLine
import app.nectarlink.android.ui.kit.cardTitleColor
import app.nectarlink.android.ui.kit.labelStyle
import app.nectarlink.android.ui.kit.labelText
import app.nectarlink.android.ui.kit.nectarCard
import app.nectarlink.android.ui.kit.panelRadius
import app.nectarlink.android.ui.kit.ring
import app.nectarlink.android.ui.theme.HIVE_AMOLED_HERO
import app.nectarlink.android.ui.theme.LocalGraphiteTheme
import app.nectarlink.android.ui.theme.LocalHiveAmoled
import app.nectarlink.android.ui.theme.LocalHomeCardColors
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.Motion
import app.nectarlink.android.ui.theme.hiveAmoledEdge
import kotlinx.coroutines.delay

/**
 * The frame every card on Home sits in.
 * - Normally: the card with its title, which folds it at a tap and has the card's options on a
 *   long press (and as actions for TalkBack).
 * - Arranging Home ([editing]): one row with the card's name, its size and buttons to move it.
 *   A tap opens what else can be changed ([opened]). The card's content isn't there, so the
 *   whole Home fits on the screen and nothing on it can be tapped by accident.
 */
@Composable
internal fun HomeCardFrame(
    entry: HomeCardEntry,
    spec: CardSpec,
    title: String,
    position: Int,
    totalVisible: Int,
    editing: Boolean,
    heroSurface: Boolean = false,
    /**
     * Whether the title row shows. The device card leaves it out: its name is its title. A
     * folded card always shows it, so it can be unfolded.
     */
    showHeader: Boolean = true,
    highlighted: Boolean = false,
    flashTrigger: Int = 0,
    /** Why the card isn't on Home right now, shown while arranging. */
    ghostNote: String? = null,
    foldedSummary: String? = null,
    headerAction: (@Composable () -> Unit)? = null,
    canMoveUp: Boolean,
    canMoveDown: Boolean,
    onMoveUp: () -> Unit,
    onMoveDown: () -> Unit,
    onResize: (CardSize) -> Unit,
    onToggleFold: () -> Unit,
    onToggleAutoHide: (() -> Unit)? = null,
    onChooseItems: (() -> Unit)? = null,
    onHide: (() -> Unit)? = null,
    onEnterEdit: () -> Unit,
    opened: Boolean = false,
    onToggleOpened: () -> Unit = {},
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    val reducedMotion = LocalReducedMotion.current
    val scheme = MaterialTheme.colorScheme
    val customHero = if (heroSurface) LocalHomeCardColors.current else null
    // Graphite's cards are all paper with a line; Bloom's main card keeps its own colour.
    val tinted = heroSurface && !LocalGraphiteTheme.current
    val baseColor = when {
        customHero != null -> customHero.background.copy(alpha = if (customHero.exact) 1f else scheme.primaryContainer.alpha)
        tinted && LocalHiveAmoled.current -> HIVE_AMOLED_HERO
        tinted -> scheme.primaryContainer
        else -> scheme.surfaceContainer
    }
    val ink = when {
        customHero != null -> customHero.ink
        tinted -> scheme.onPrimaryContainer
        else -> scheme.onSurface
    }
    // Hive AMOLED: a honey hairline on black, a little stronger on the big honey card.
    val line = if (heroSurface && LocalHiveAmoled.current) hiveAmoledEdge(0.24f) else cardLine()
    val radius = panelRadius()

    // Lights up once when it was added from Add cards.
    val flash = remember { Animatable(0f) }
    LaunchedEffect(flashTrigger) {
        if (flashTrigger <= 0) return@LaunchedEffect
        flash.animateTo(1f, Motion.fade(Motion.FAST))
        if (reducedMotion) delay(400)
        flash.animateTo(0f, Motion.fade(420))
    }

    Column(
        modifier = modifier
            .fillMaxWidth()
            .graphicsLayer { alpha = if (editing && ghostNote != null) 0.72f else 1f }
            .nectarCard(radius = radius, color = baseColor, line = line)
            .ring(scheme.primary, radius) { if (highlighted) 1f else flash.value },
    ) {
        CompositionLocalProvider(LocalContentColor provides ink) {
            if (editing) {
                CardEditRow(
                    entry = entry,
                    spec = spec,
                    title = title,
                    position = position,
                    totalVisible = totalVisible,
                    note = ghostNote,
                    ink = ink,
                    canMoveUp = canMoveUp,
                    canMoveDown = canMoveDown,
                    onMoveUp = onMoveUp,
                    onMoveDown = onMoveDown,
                    onResize = onResize,
                    onToggleAutoHide = onToggleAutoHide,
                    onChooseItems = onChooseItems,
                    onHide = onHide,
                    opened = opened,
                    onToggleOpened = onToggleOpened,
                )
            } else {
                CardView(
                    entry = entry,
                    spec = spec,
                    title = title,
                    headerShown = showHeader || entry.folded,
                    foldedSummary = foldedSummary,
                    headerAction = headerAction,
                    onResize = onResize,
                    onToggleFold = onToggleFold,
                    onToggleAutoHide = onToggleAutoHide,
                    onChooseItems = onChooseItems,
                    onHide = onHide,
                    onEnterEdit = onEnterEdit,
                    content = content,
                )
            }
        }
    }
}

/** How a card's body opens and closes: with the card's height, the content fading over it. */
@Composable
internal fun foldIn(): EnterTransition =
    if (LocalReducedMotion.current) EnterTransition.None else expandVertically(Motion.standard(IntSize.VisibilityThreshold)) + fadeIn(Motion.fade(Motion.FAST))

@Composable
internal fun foldOut(): ExitTransition =
    if (LocalReducedMotion.current) ExitTransition.None else shrinkVertically(Motion.standard(IntSize.VisibilityThreshold)) + fadeOut(Motion.fade(Motion.FAST))

@Composable
private fun CardView(
    entry: HomeCardEntry,
    spec: CardSpec,
    title: String,
    headerShown: Boolean,
    foldedSummary: String?,
    headerAction: (@Composable () -> Unit)?,
    onResize: (CardSize) -> Unit,
    onToggleFold: () -> Unit,
    onToggleAutoHide: (() -> Unit)?,
    onChooseItems: (() -> Unit)?,
    onHide: (() -> Unit)?,
    onEnterEdit: () -> Unit,
    content: @Composable () -> Unit,
) {
    Column(
        // The title row is 48 dp to the thumb and holds its words in the middle, so with 4 dp over
        // it they sit where the 16 dp of the sides put them.
        Modifier.padding(start = 16.dp, end = 16.dp, top = if (headerShown) 4.dp else 16.dp, bottom = if (entry.folded) 4.dp else 0.dp),
    ) {
        if (headerShown) {
            CardHeader(
                entry = entry,
                spec = spec,
                title = title,
                foldedSummary = foldedSummary,
                headerAction = headerAction,
                onResize = onResize,
                onToggleFold = onToggleFold,
                onToggleAutoHide = onToggleAutoHide,
                onChooseItems = onChooseItems,
                onHide = onHide,
                onEnterEdit = onEnterEdit,
            )
        }
        AnimatedVisibility(visible = !entry.folded, enter = foldIn(), exit = foldOut()) {
            Box(Modifier.fillMaxWidth().padding(bottom = 16.dp)) { content() }
        }
    }
}

/** How far the title row's press highlight reaches past the title, each side. */
private val HEADER_OUTSET = 8.dp

/** Makes what follows [by] wider on each side than the place it takes. */
private fun Modifier.outset(by: Dp): Modifier = layout { measurable, constraints ->
    val room = by.roundToPx()
    val placeable = measurable.measure(constraints.offset(horizontal = room * 2))
    layout((placeable.width - room * 2).coerceAtLeast(0), placeable.height) { placeable.place(-room, 0) }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun CardHeader(
    entry: HomeCardEntry,
    spec: CardSpec,
    title: String,
    foldedSummary: String?,
    headerAction: (@Composable () -> Unit)?,
    onResize: (CardSize) -> Unit,
    onToggleFold: () -> Unit,
    onToggleAutoHide: (() -> Unit)?,
    onChooseItems: (() -> Unit)?,
    onHide: (() -> Unit)?,
    onEnterEdit: () -> Unit,
) {
    val haptic = LocalHapticFeedback.current
    val view = LocalView.current
    var menuOpen by remember { mutableStateOf(false) }
    val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
    val chevron = animateFloatAsState(
        targetValue = if (entry.folded) (if (rtl) 90f else -90f) else 0f,
        animationSpec = Motion.orSnap(LocalReducedMotion.current, Motion.standard()),
        label = "card_fold_chevron",
    )
    val hideLabel = stringResource(R.string.home_hide_from_home)
    val hiddenAnnouncement = stringResource(R.string.home_card_hidden_snackbar, title)
    val editLabel = stringResource(R.string.home_edit)
    Box(Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                // The press highlight has room around the title, which stays in line with the card.
                .outset(HEADER_OUTSET)
                .clip(MaterialTheme.shapes.small)
                .combinedClickable(
                    role = Role.Button,
                    onClick = onToggleFold,
                    onLongClick = {
                        haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                        menuOpen = true
                    },
                )
                .semantics {
                    heading()
                    if (entry.folded) {
                        expand { onToggleFold(); true }
                    } else {
                        collapse { onToggleFold(); true }
                    }
                    customActions = buildList {
                        if (spec.hideable && onHide != null) {
                            add(
                                CustomAccessibilityAction(hideLabel) {
                                    onHide()
                                    @Suppress("DEPRECATION")
                                    view.announceForAccessibility(hiddenAnnouncement)
                                    true
                                },
                            )
                        }
                        add(CustomAccessibilityAction(editLabel) { onEnterEdit(); true })
                    }
                }
                .heightIn(min = 48.dp)
                .padding(horizontal = HEADER_OUTSET),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            val summary = foldedSummary?.takeIf { entry.folded && it.isNotBlank() }
            Text(
                text = labelText(title),
                style = labelStyle(title, MaterialTheme.typography.titleSmall),
                color = cardTitleColor(),
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                modifier = if (summary == null) Modifier.weight(1f) else Modifier,
            )
            if (summary != null) {
                Text(
                    text = summary,
                    style = MaterialTheme.typography.bodySmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
            }
            if (headerAction != null && !entry.folded) headerAction()
            Icon(
                painter = painterResource(NectarIcons.ExpandMore),
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.size(NectarIconSize.Md).graphicsLayer { rotationZ = chevron.value },
            )
        }
        CardOptionsMenu(
            expanded = menuOpen,
            onDismiss = { menuOpen = false },
            entry = entry,
            spec = spec,
            onResize = onResize,
            onToggleAutoHide = onToggleAutoHide,
            onChooseItems = onChooseItems,
            onHide = onHide,
            onEnterEdit = onEnterEdit,
        )
    }
}

/** A card while arranging Home: 64 dp with its name, and what can be changed once it's opened. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun CardEditRow(
    entry: HomeCardEntry,
    spec: CardSpec,
    title: String,
    position: Int,
    totalVisible: Int,
    note: String?,
    ink: Color,
    canMoveUp: Boolean,
    canMoveDown: Boolean,
    onMoveUp: () -> Unit,
    onMoveDown: () -> Unit,
    onResize: (CardSize) -> Unit,
    onToggleAutoHide: (() -> Unit)?,
    onChooseItems: (() -> Unit)?,
    onHide: (() -> Unit)?,
    opened: Boolean,
    onToggleOpened: () -> Unit,
) {
    val view = LocalView.current
    fun announce(message: String) {
        @Suppress("DEPRECATION")
        view.announceForAccessibility(message)
    }
    val sizeLabel = stringResource(cardSizeNameRes(entry.size))
    val state = stringResource(R.string.home_card_state_position, position, totalVisible, sizeLabel)
    val moveUpLabel = stringResource(R.string.home_move_card_up, title)
    val moveDownLabel = stringResource(R.string.home_move_card_down, title)
    val movedUp = stringResource(R.string.home_moved_to_position, (position - 1).coerceAtLeast(1))
    val movedDown = stringResource(R.string.home_moved_to_position, (position + 1).coerceAtMost(totalVisible))
    val hideLabel = stringResource(R.string.home_hide_from_home)
    val hiddenAnnouncement = stringResource(R.string.home_card_hidden_snackbar, title)
    val chooseLabel = stringResource(R.string.home_choose_items)
    val at = spec.sizes.indexOf(entry.size)
    val steps = listOf(
        spec.sizes.getOrNull(at - 1) to stringResource(R.string.home_make_smaller),
        spec.sizes.getOrNull(at + 1) to stringResource(R.string.home_make_larger),
    ).mapNotNull { (size, label) -> size?.let { Triple(it, label, stringResource(R.string.home_resized_to, stringResource(cardSizeNameRes(it)))) } }
    val chooses = onChooseItems != null && spec.defaultItems.isNotEmpty()
    val hides = spec.hideable && onHide != null
    val opens = spec.sizes.size > 1 || chooses || hides

    Column(Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clickable(enabled = opens, role = Role.Button, onClick = onToggleOpened)
                .semantics {
                    contentDescription = title
                    stateDescription = state
                    if (opens) {
                        if (opened) collapse { onToggleOpened(); true } else expand { onToggleOpened(); true }
                    }
                    customActions = buildList {
                        if (canMoveUp) add(CustomAccessibilityAction(moveUpLabel) { onMoveUp(); announce(movedUp); true })
                        if (canMoveDown) add(CustomAccessibilityAction(moveDownLabel) { onMoveDown(); announce(movedDown); true })
                        steps.forEach { (size, label, done) ->
                            add(CustomAccessibilityAction(label) { onResize(size); announce(done); true })
                        }
                        if (chooses) add(CustomAccessibilityAction(chooseLabel) { onChooseItems?.invoke(); true })
                        if (hides) add(CustomAccessibilityAction(hideLabel) { onHide?.invoke(); announce(hiddenAnnouncement); true })
                    }
                }
                .heightIn(min = 64.dp)
                .padding(start = 16.dp, end = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Icon(painterResource(homeCardIcon(entry.id)), contentDescription = null, modifier = Modifier.size(NectarIconSize.Md))
            Column(Modifier.weight(1f).padding(horizontal = 8.dp, vertical = 8.dp)) {
                Text(title, style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
                Text(
                    note ?: if (hides) sizeLabel else stringResource(R.string.home_always_on_home),
                    style = MaterialTheme.typography.bodySmall,
                    color = ink.copy(alpha = 0.78f),
                )
            }
            MoveButton(NectarIcons.ArrowUp, moveUpLabel, canMoveUp) { onMoveUp(); announce(movedUp) }
            MoveButton(NectarIcons.ArrowDown, moveDownLabel, canMoveDown) { onMoveDown(); announce(movedDown) }
            val turn = animateFloatAsState(
                targetValue = if (opened) 180f else 0f,
                animationSpec = Motion.orSnap(LocalReducedMotion.current, Motion.standard()),
                label = "card_options_chevron",
            )
            Icon(
                painterResource(NectarIcons.ExpandMore),
                contentDescription = null,
                modifier = Modifier
                    .padding(start = 4.dp)
                    .size(NectarIconSize.Md)
                    .graphicsLayer {
                        rotationZ = turn.value
                        alpha = if (opens) 1f else 0f
                    },
            )
        }
        AnimatedVisibility(visible = opened && opens, enter = foldIn(), exit = foldOut()) {
            FlowRow(
                modifier = Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, bottom = 12.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                itemVerticalAlignment = Alignment.CenterVertically,
            ) {
                if (spec.sizes.size > 1) SizeSegmentedControl(spec.sizes, entry.size, ink, onResize)
                if (chooses) EditAction(NectarIcons.Tune, stringResource(R.string.home_choose_short), ink) { onChooseItems?.invoke() }
                if (hides) {
                    EditAction(NectarIcons.VisibilityOff, stringResource(R.string.home_hide), ink) {
                        onHide?.invoke()
                        announce(hiddenAnnouncement)
                    }
                }
                if (spec.supportsAutoHide && onToggleAutoHide != null) {
                    FilterChip(
                        selected = entry.autoHide,
                        onClick = onToggleAutoHide,
                        label = { Text(stringResource(R.string.home_auto_hide_now_playing)) },
                    )
                }
            }
        }
    }
}

@Composable
private fun MoveButton(icon: Int, label: String, enabled: Boolean, onClick: () -> Unit) {
    val ink = LocalContentColor.current
    IconButton(onClick = onClick, enabled = enabled, modifier = Modifier.size(40.dp)) {
        Icon(
            painterResource(icon),
            contentDescription = label,
            tint = if (enabled) ink else ink.copy(alpha = 0.3f),
            modifier = Modifier.size(NectarIconSize.Md),
        )
    }
}

@Composable
private fun EditAction(icon: Int, label: String, ink: Color, onClick: () -> Unit) {
    TextButton(onClick = onClick, contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp)) {
        Icon(painterResource(icon), contentDescription = null, tint = ink, modifier = Modifier.size(NectarIconSize.Sm))
        Spacer(Modifier.width(6.dp))
        Text(label, color = ink)
    }
}

@Composable
private fun SizeSegmentedControl(
    sizes: List<CardSize>,
    selected: CardSize,
    ink: Color,
    onSelect: (CardSize) -> Unit,
) {
    Surface(
        shape = buttonShape(),
        color = Color.Transparent,
        border = BorderStroke(1.dp, ink.copy(alpha = 0.30f)),
    ) {
        Row(modifier = Modifier.padding(2.dp).selectableGroup(), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
            sizes.forEach { size ->
                val isSelected = size == selected
                val spoken = stringResource(cardSizeNameRes(size))
                Surface(
                    onClick = { onSelect(size) },
                    shape = buttonShape(),
                    color = if (isSelected) ink.copy(alpha = 0.16f) else Color.Transparent,
                    contentColor = ink,
                    modifier = Modifier.semantics {
                        role = Role.RadioButton
                        this.selected = isSelected
                        contentDescription = spoken
                    },
                ) {
                    Box(Modifier.heightIn(min = 36.dp).padding(horizontal = 16.dp), contentAlignment = Alignment.Center) {
                        Text(stringResource(cardSizeShortRes(size)), style = MaterialTheme.typography.labelLarge)
                    }
                }
            }
        }
    }
}

/** The options a long press on a card's title opens. */
@Composable
private fun CardOptionsMenu(
    expanded: Boolean,
    onDismiss: () -> Unit,
    entry: HomeCardEntry,
    spec: CardSpec,
    onResize: (CardSize) -> Unit,
    onToggleAutoHide: (() -> Unit)?,
    onChooseItems: (() -> Unit)?,
    onHide: (() -> Unit)?,
    onEnterEdit: () -> Unit,
) {
    DropdownMenu(expanded = expanded, onDismissRequest = onDismiss, shape = MaterialTheme.shapes.small, border = cardBorder()) {
        if (spec.sizes.size > 1) {
            Text(
                text = stringResource(R.string.home_size_label),
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = 14.dp, vertical = 6.dp),
            )
            Box(modifier = Modifier.padding(horizontal = 12.dp, vertical = 4.dp)) {
                SizeSegmentedControl(spec.sizes, entry.size, MaterialTheme.colorScheme.onSurface) {
                    onDismiss()
                    onResize(it)
                }
            }
            Spacer(Modifier.height(4.dp))
            HorizontalDivider()
        }
        if (spec.supportsAutoHide && onToggleAutoHide != null) {
            DropdownMenuItem(
                text = { Text(stringResource(R.string.home_auto_hide_now_playing)) },
                leadingIcon = {
                    if (entry.autoHide) {
                        Icon(painterResource(NectarIcons.Check), contentDescription = null, modifier = Modifier.size(NectarIconSize.Md))
                    } else {
                        Spacer(Modifier.size(NectarIconSize.Md))
                    }
                },
                onClick = {
                    onDismiss()
                    onToggleAutoHide()
                },
            )
        }
        if (spec.defaultItems.isNotEmpty() && onChooseItems != null) {
            MenuRow(stringResource(R.string.home_choose_items), NectarIcons.Tune) {
                onDismiss()
                onChooseItems()
            }
        }
        if (spec.hideable && onHide != null) {
            MenuRow(stringResource(R.string.home_hide_from_home), NectarIcons.VisibilityOff) {
                onDismiss()
                onHide()
            }
        }
        MenuRow(stringResource(R.string.home_edit), NectarIcons.Edit) {
            onDismiss()
            onEnterEdit()
        }
    }
}
