// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectTapGestures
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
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
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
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
import app.nectarlink.android.ui.kit.cardBorder
import app.nectarlink.android.ui.kit.ring
import app.nectarlink.android.ui.theme.HIVE_AMOLED_HERO
import app.nectarlink.android.ui.theme.LocalGlassTheme
import app.nectarlink.android.ui.theme.LocalHiveAmoled
import app.nectarlink.android.ui.theme.LocalHomeCardColors
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.Motion
import app.nectarlink.android.ui.theme.hiveAmoledEdge
import app.nectarlink.android.ui.theme.liquidGlassCard
import kotlinx.coroutines.delay

/** The corners of Home's cards, the same in every look. */
internal val HOME_CARD_RADIUS = 28.dp

/** How far the title row's press highlight reaches past the title, each side. */
private val HEADER_OUTSET = 8.dp

/** What presses a button from a keyboard or remote: while arranging, a card's own buttons do nothing. */
private val PRESS_KEYS = setOf(Key.Enter, Key.NumPadEnter, Key.Spacebar, Key.DirectionCenter)

/** Makes what follows [by] wider on each side than the place it takes. */
private fun Modifier.outset(by: Dp): Modifier = layout { measurable, constraints ->
    val room = by.roundToPx()
    val placeable = measurable.measure(constraints.offset(horizontal = room * 2))
    layout((placeable.width - room * 2).coerceAtLeast(0), placeable.height) { placeable.place(-room, 0) }
}

/** How a card's body opens and closes: with the card's height, the content fading over it. */
@Composable
internal fun foldIn(): EnterTransition =
    if (LocalReducedMotion.current) EnterTransition.None else expandVertically(Motion.standard(IntSize.VisibilityThreshold)) + fadeIn(Motion.fade(Motion.FAST))

@Composable
internal fun foldOut(): ExitTransition =
    if (LocalReducedMotion.current) ExitTransition.None else shrinkVertically(Motion.standard(IntSize.VisibilityThreshold)) + fadeOut(Motion.fade(Motion.FAST))

/**
 * Shared frame for every customizable Home card:
 * - Normal mode: calm surface (or PC hero surface), no permanent menu buttons; tap header to
 *   fold/unfold, long-press header for the quick menu, plus TalkBack Hide / Edit actions.
 * - Edit mode: dashed outline, grip, Move up/down buttons, overflow menu, S/M/L size chips,
 *   Choose / Hide controls, live-but-inert body (no dimming), and full TalkBack custom actions.
 */
@OptIn(ExperimentalFoundationApi::class, ExperimentalLayoutApi::class)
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
     * Whether the title row shows outside edit mode. The device card leaves it out: its name
     * is its title. A folded card always shows it, so it can be unfolded.
     */
    showHeader: Boolean = true,
    highlighted: Boolean = false,
    flashTrigger: Int = 0,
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
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    val isGlass = LocalGlassTheme.current
    val reducedMotion = LocalReducedMotion.current
    val haptic = LocalHapticFeedback.current
    val view = LocalView.current
    val scheme = MaterialTheme.colorScheme
    val customHero = if (heroSurface) LocalHomeCardColors.current else null
    val hiveAmoled = LocalHiveAmoled.current

    val baseColor = when {
        heroSurface && customHero != null ->
            customHero.background.copy(alpha = if (customHero.exact) 1f else scheme.primaryContainer.alpha)
        heroSurface && hiveAmoled -> HIVE_AMOLED_HERO
        heroSurface -> scheme.primaryContainer
        else -> scheme.surfaceContainer
    }
    // Hive AMOLED: a honey hairline on black, a little stronger on the big honey card.
    val hiveEdge = hiveAmoledEdge(if (heroSurface) 0.24f else 0.16f)
    val inkColor = when {
        heroSurface && customHero != null -> customHero.ink
        heroSurface -> scheme.onPrimaryContainer
        else -> scheme.onSurface
    }
    val mutedColor = when {
        heroSurface && customHero != null -> if (customHero.exact) customHero.ink else customHero.ink.copy(alpha = 0.78f)
        heroSurface -> scheme.onPrimaryContainer.copy(alpha = 0.75f)
        else -> scheme.onSurfaceVariant
    }

    var menuOpen by remember { mutableStateOf(false) }

    // Lights up once when it was added from Add cards.
    val flash = remember { Animatable(0f) }
    LaunchedEffect(flashTrigger) {
        if (flashTrigger <= 0) return@LaunchedEffect
        flash.animateTo(1f, Motion.fade(Motion.FAST))
        if (reducedMotion) delay(400)
        flash.animateTo(0f, Motion.fade(420))
    }

    val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
    val chevronRotation = animateFloatAsState(
        targetValue = if (entry.folded && !editing) (if (rtl) 90f else -90f) else 0f,
        animationSpec = Motion.orSnap(reducedMotion, Motion.standard()),
        label = "card_fold_chevron",
    )

    val sizeLabel = stringResource(cardSizeNameRes(entry.size))
    val stateDesc = stringResource(R.string.home_card_state_position, position, totalVisible, sizeLabel)
    val moveUpLabel = stringResource(R.string.home_move_card_up, title)
    val moveDownLabel = stringResource(R.string.home_move_card_down, title)
    val smallerLabel = stringResource(R.string.home_make_smaller)
    val largerLabel = stringResource(R.string.home_make_larger)
    val chooseLabel = stringResource(R.string.home_choose_items)
    val hideLabel = stringResource(R.string.home_hide_from_home)
    val editLabel = stringResource(R.string.home_edit)
    val movedUpAnnouncement = stringResource(R.string.home_moved_to_position, (position - 1).coerceAtLeast(1))
    val movedDownAnnouncement = stringResource(R.string.home_moved_to_position, (position + 1).coerceAtMost(totalVisible))
    val hiddenAnnouncement = stringResource(R.string.home_card_hidden_snackbar, title)
    val smallerSize = spec.sizes.getOrNull(spec.sizes.indexOf(entry.size) - 1)
    val largerSize = spec.sizes.getOrNull(spec.sizes.indexOf(entry.size) + 1)
    val smallerSizeAnnouncement = smallerSize?.let { stringResource(R.string.home_resized_to, stringResource(cardSizeNameRes(it))) }
    val largerSizeAnnouncement = largerSize?.let { stringResource(R.string.home_resized_to, stringResource(cardSizeNameRes(it))) }

    fun announce(message: String) {
        @Suppress("DEPRECATION")
        view.announceForAccessibility(message)
    }

    val headerShown = editing || showHeader || entry.folded
    val viewActions = buildList {
        if (spec.hideable && onHide != null) {
            add(CustomAccessibilityAction(hideLabel) {
                onHide()
                announce(hiddenAnnouncement)
                true
            })
        }
        add(CustomAccessibilityAction(editLabel) {
            onEnterEdit()
            true
        })
    }
    val dashedOutlineColor = if (heroSurface) inkColor.copy(alpha = 0.45f) else scheme.outline

    val cardModifier = modifier
        .fillMaxWidth()
        .graphicsLayer {
            alpha = if (editing && ghostNote != null) 0.72f else 1f
        }
        .liquidGlassCard(
            cornerRadius = HOME_CARD_RADIUS,
            isGlass = isGlass,
            baseColor = baseColor,
            outlineColor = if (isGlass) scheme.outlineVariant else hiveEdge,
        )
        .then(
            if (editing) {
                Modifier.drawWithCache {
                    val strokePx = 1.5.dp.toPx()
                    val half = strokePx * 0.5f
                    val radius = HOME_CARD_RADIUS.toPx()
                    val dash = PathEffect.dashPathEffect(floatArrayOf(12f, 8f), 0f)
                    val stroke = Stroke(width = strokePx, pathEffect = dash)
                    onDrawWithContent {
                        drawContent()
                        drawRoundRect(
                            color = dashedOutlineColor,
                            topLeft = Offset(half, half),
                            size = Size((size.width - strokePx).coerceAtLeast(0f), (size.height - strokePx).coerceAtLeast(0f)),
                            cornerRadius = CornerRadius(radius, radius),
                            style = stroke,
                        )
                    }
                }
            } else {
                Modifier
            },
        )
        .ring(scheme.primary, HOME_CARD_RADIUS) { if (highlighted) 1f else flash.value }
        .semantics {
            if (editing) {
                contentDescription = title
                stateDescription = stateDesc
                customActions = buildList {
                    if (canMoveUp) {
                        add(CustomAccessibilityAction(moveUpLabel) {
                            onMoveUp()
                            announce(movedUpAnnouncement)
                            true
                        })
                    }
                    if (canMoveDown) {
                        add(CustomAccessibilityAction(moveDownLabel) {
                            onMoveDown()
                            announce(movedDownAnnouncement)
                            true
                        })
                    }
                    if (smallerSize != null && smallerSizeAnnouncement != null) {
                        add(CustomAccessibilityAction(smallerLabel) {
                            onResize(smallerSize)
                            announce(smallerSizeAnnouncement)
                            true
                        })
                    }
                    if (largerSize != null && largerSizeAnnouncement != null) {
                        add(CustomAccessibilityAction(largerLabel) {
                            onResize(largerSize)
                            announce(largerSizeAnnouncement)
                            true
                        })
                    }
                    if (onChooseItems != null && spec.defaultItems.isNotEmpty()) {
                        add(CustomAccessibilityAction(chooseLabel) {
                            onChooseItems()
                            true
                        })
                    }
                    if (spec.hideable && onHide != null) {
                        add(CustomAccessibilityAction(hideLabel) {
                            onHide()
                            announce(hiddenAnnouncement)
                            true
                        })
                    }
                }
            } else if (!headerShown) {
                // With a title they're on its row, which TalkBack can stop at.
                customActions = viewActions
            }
        }

    CompositionLocalProvider(LocalContentColor provides inkColor) {
        Column(
            modifier = cardModifier.padding(horizontal = 18.dp, vertical = 14.dp),
        ) {
            // Card header row
            if (headerShown) {
                Box(Modifier.fillMaxWidth()) {
                    val headerModifier = if (editing) {
                        Modifier.fillMaxWidth()
                    } else {
                        Modifier
                            .fillMaxWidth()
                            // The press highlight has room around the title, which stays in line with the card.
                            .outset(HEADER_OUTSET)
                            .clip(RoundedCornerShape(10.dp))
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
                                customActions = viewActions
                            }
                            .padding(horizontal = HEADER_OUTSET, vertical = 2.dp)
                    }

                    Row(
                        modifier = headerModifier.heightIn(min = 28.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        if (editing) {
                            Icon(
                                painter = painterResource(NectarIcons.DragIndicator),
                                contentDescription = null,
                                tint = mutedColor,
                                modifier = Modifier.size(NectarIconSize.Sm),
                            )
                        }
                        val showFoldedSummary = !editing && entry.folded && !foldedSummary.isNullOrBlank()
                        Text(
                            text = title,
                            style = MaterialTheme.typography.labelMedium,
                            color = mutedColor,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                            modifier = if (showFoldedSummary) Modifier else Modifier.weight(1f),
                        )
                        if (showFoldedSummary && foldedSummary != null) {
                            Text(
                                text = foldedSummary,
                                style = MaterialTheme.typography.bodySmall,
                                color = inkColor,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier
                                    .weight(1f)
                                    .padding(start = 6.dp),
                            )
                        }
                        if (editing) {
                            IconButton(
                                onClick = {
                                    onMoveUp()
                                    announce(movedUpAnnouncement)
                                },
                                enabled = canMoveUp,
                                modifier = Modifier.size(32.dp),
                            ) {
                                Icon(
                                    painter = painterResource(NectarIcons.ArrowUp),
                                    contentDescription = moveUpLabel,
                                    tint = if (canMoveUp) inkColor else mutedColor.copy(alpha = 0.35f),
                                    modifier = Modifier.size(NectarIconSize.Sm),
                                )
                            }
                            IconButton(
                                onClick = {
                                    onMoveDown()
                                    announce(movedDownAnnouncement)
                                },
                                enabled = canMoveDown,
                                modifier = Modifier.size(32.dp),
                            ) {
                                Icon(
                                    painter = painterResource(NectarIcons.ArrowDown),
                                    contentDescription = moveDownLabel,
                                    tint = if (canMoveDown) inkColor else mutedColor.copy(alpha = 0.35f),
                                    modifier = Modifier.size(NectarIconSize.Sm),
                                )
                            }
                            IconButton(
                                onClick = { menuOpen = true },
                                modifier = Modifier.size(32.dp),
                            ) {
                                Icon(
                                    painter = painterResource(NectarIcons.MoreVertical),
                                    contentDescription = stringResource(R.string.home_more_options),
                                    tint = mutedColor,
                                    modifier = Modifier.size(NectarIconSize.Sm),
                                )
                            }
                        } else {
                            if (headerAction != null && !entry.folded) {
                                headerAction()
                            }
                            Icon(
                                painter = painterResource(NectarIcons.ExpandMore),
                                contentDescription = null,
                                tint = mutedColor,
                                modifier = Modifier
                                    .size(NectarIconSize.Xs)
                                    .graphicsLayer { rotationZ = chevronRotation.value },
                            )
                        }
                    }

                    // Header context menu (opened by long-press in normal mode or ⋮ in edit mode)
                    CardOptionsMenu(
                        expanded = menuOpen,
                        onDismiss = { menuOpen = false },
                        entry = entry,
                        spec = spec,
                        editing = editing,
                        canMoveUp = canMoveUp,
                        canMoveDown = canMoveDown,
                        onMoveUp = {
                            menuOpen = false
                            onMoveUp()
                            announce(movedUpAnnouncement)
                        },
                        onMoveDown = {
                            menuOpen = false
                            onMoveDown()
                            announce(movedDownAnnouncement)
                        },
                        onResize = { size ->
                            menuOpen = false
                            onResize(size)
                        },
                        onToggleAutoHide = onToggleAutoHide?.let { toggle ->
                            {
                                menuOpen = false
                                toggle()
                            }
                        },
                        onChooseItems = onChooseItems?.let { choose ->
                            {
                                menuOpen = false
                                choose()
                            }
                        },
                        onHide = if (spec.hideable && onHide != null) {
                            {
                                menuOpen = false
                                onHide()
                            }
                        } else {
                            null
                        },
                        onEnterEdit = {
                            menuOpen = false
                            onEnterEdit()
                        },
                    )
                }
            }

            // Inline size chips + Choose + Hide bar in edit mode
            if (editing) {
                // Large text puts what doesn't fit on a row of its own.
                FlowRow(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(top = 4.dp, bottom = 8.dp),
                    itemVerticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    if (spec.sizes.size > 1) {
                        SizeSegmentedControl(
                            sizes = spec.sizes,
                            selected = entry.size,
                            heroSurface = heroSurface,
                            inkColor = inkColor,
                            onSelect = onResize,
                        )
                    }
                    if (onChooseItems != null && spec.defaultItems.isNotEmpty()) {
                        TextButton(
                            onClick = onChooseItems,
                            contentPadding = PaddingValues(horizontal = 8.dp, vertical = 2.dp),
                            modifier = Modifier.heightIn(min = 32.dp),
                        ) {
                            Icon(
                                painter = painterResource(NectarIcons.Tune),
                                contentDescription = null,
                                tint = inkColor,
                                modifier = Modifier.size(NectarIconSize.Xs),
                            )
                            Spacer(Modifier.width(4.dp))
                            Text(
                                text = stringResource(R.string.home_choose_short),
                                style = MaterialTheme.typography.labelMedium,
                                color = inkColor,
                            )
                        }
                    }
                    Spacer(Modifier.weight(1f))
                    if (spec.hideable && onHide != null) {
                        TextButton(
                            onClick = onHide,
                            contentPadding = PaddingValues(horizontal = 8.dp, vertical = 2.dp),
                            modifier = Modifier.heightIn(min = 32.dp),
                        ) {
                            Icon(
                                painter = painterResource(NectarIcons.VisibilityOff),
                                contentDescription = null,
                                tint = mutedColor,
                                modifier = Modifier.size(NectarIconSize.Xs),
                            )
                            Spacer(Modifier.width(4.dp))
                            Text(
                                text = stringResource(R.string.home_hide),
                                style = MaterialTheme.typography.labelMedium,
                                color = mutedColor,
                            )
                        }
                    }
                }
            }

            // Card body (or ghost note when auto-hidden in edit mode)
            if (editing && ghostNote != null) {
                Text(
                    text = ghostNote,
                    style = MaterialTheme.typography.bodyMedium,
                    color = mutedColor,
                    modifier = Modifier.padding(top = 2.dp, bottom = 4.dp),
                )
            } else {
                AnimatedVisibility(
                    visible = editing || !entry.folded,
                    enter = foldIn(),
                    exit = foldOut(),
                ) {
                    val bodyTop = when {
                        editing -> 2.dp
                        headerShown -> 8.dp
                        else -> 0.dp
                    }
                    Box(modifier = Modifier.fillMaxWidth().padding(top = bodyTop)) {
                        Box(
                            modifier = Modifier
                                .fillMaxWidth()
                                .then(if (editing) Modifier.clearAndSetSemantics {}.onPreviewKeyEvent { it.key in PRESS_KEYS } else Modifier),
                        ) {
                            content()
                        }
                        if (editing) {
                            // Block taps on the content but leave drags to the Home list.
                            Box(
                                modifier = Modifier
                                    .matchParentSize()
                                    .pointerInput(Unit) { detectTapGestures {} },
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun SizeSegmentedControl(
    sizes: List<CardSize>,
    selected: CardSize,
    heroSurface: Boolean,
    inkColor: Color,
    onSelect: (CardSize) -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val borderColor = if (heroSurface) inkColor.copy(alpha = 0.30f) else scheme.outlineVariant
    val activeBg = if (heroSurface) inkColor.copy(alpha = 0.16f) else scheme.secondaryContainer
    val activeInk = if (heroSurface) inkColor else scheme.onSecondaryContainer

    Surface(
        shape = RoundedCornerShape(16.dp),
        color = Color.Transparent,
        border = BorderStroke(1.dp, borderColor),
    ) {
        Row(
            modifier = Modifier.padding(2.dp).selectableGroup(),
            horizontalArrangement = Arrangement.spacedBy(2.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            sizes.forEach { size ->
                val isSelected = size == selected
                val shortLabel = stringResource(cardSizeShortRes(size))
                val fullLabel = stringResource(cardSizeNameRes(size))
                Surface(
                    shape = RoundedCornerShape(13.dp),
                    color = if (isSelected) activeBg else Color.Transparent,
                    contentColor = if (isSelected) activeInk else inkColor,
                    onClick = { onSelect(size) },
                    modifier = Modifier
                        .heightIn(min = 26.dp)
                        .semantics {
                            role = Role.RadioButton
                            this.selected = isSelected
                            contentDescription = fullLabel
                        },
                ) {
                    Box(
                        modifier = Modifier.padding(horizontal = 11.dp, vertical = 4.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            text = shortLabel,
                            style = MaterialTheme.typography.labelMedium,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun CardOptionsMenu(
    expanded: Boolean,
    onDismiss: () -> Unit,
    entry: HomeCardEntry,
    spec: CardSpec,
    editing: Boolean,
    canMoveUp: Boolean,
    canMoveDown: Boolean,
    onMoveUp: () -> Unit,
    onMoveDown: () -> Unit,
    onResize: (CardSize) -> Unit,
    onToggleAutoHide: (() -> Unit)?,
    onChooseItems: (() -> Unit)?,
    onHide: (() -> Unit)?,
    onEnterEdit: () -> Unit,
) {
    DropdownMenu(
        expanded = expanded,
        onDismissRequest = onDismiss,
        // Graphite's and Pure black's menus share the page's colour: the line shows where they end.
        border = cardBorder(),
    ) {
        if (editing) {
            if (canMoveUp) {
                DropdownMenuItem(
                    text = { Text(stringResource(R.string.home_move_up)) },
                    leadingIcon = { Icon(painterResource(NectarIcons.ArrowUp), contentDescription = null, modifier = Modifier.size(NectarIconSize.Sm)) },
                    onClick = onMoveUp,
                )
            }
            if (canMoveDown) {
                DropdownMenuItem(
                    text = { Text(stringResource(R.string.home_move_down)) },
                    leadingIcon = { Icon(painterResource(NectarIcons.ArrowDown), contentDescription = null, modifier = Modifier.size(NectarIconSize.Sm)) },
                    onClick = onMoveDown,
                )
            }
            if (canMoveUp || canMoveDown) {
                HorizontalDivider()
            }
        }
        if (spec.sizes.size > 1) {
            Text(
                text = stringResource(R.string.home_size_label),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = 14.dp, vertical = 6.dp),
            )
            Box(modifier = Modifier.padding(horizontal = 12.dp, vertical = 4.dp)) {
                SizeSegmentedControl(
                    sizes = spec.sizes,
                    selected = entry.size,
                    heroSurface = false,
                    inkColor = MaterialTheme.colorScheme.onSurface,
                    onSelect = onResize,
                )
            }
            Spacer(Modifier.height(4.dp))
            HorizontalDivider()
        }
        if (spec.supportsAutoHide && onToggleAutoHide != null) {
            DropdownMenuItem(
                text = { Text(stringResource(R.string.home_auto_hide_now_playing)) },
                leadingIcon = {
                    if (entry.autoHide) {
                        Icon(painterResource(NectarIcons.Check), contentDescription = null, modifier = Modifier.size(NectarIconSize.Sm))
                    } else {
                        Spacer(Modifier.size(18.dp))
                    }
                },
                onClick = onToggleAutoHide,
            )
        }
        if (spec.defaultItems.isNotEmpty() && onChooseItems != null) {
            DropdownMenuItem(
                text = { Text(stringResource(R.string.home_choose_items)) },
                leadingIcon = { Icon(painterResource(NectarIcons.Tune), contentDescription = null, modifier = Modifier.size(NectarIconSize.Sm)) },
                onClick = onChooseItems,
            )
        }
        if (onHide != null) {
            DropdownMenuItem(
                text = { Text(stringResource(R.string.home_hide_from_home)) },
                leadingIcon = { Icon(painterResource(NectarIcons.VisibilityOff), contentDescription = null, modifier = Modifier.size(NectarIconSize.Sm)) },
                onClick = onHide,
            )
        }
        if (!editing) {
            DropdownMenuItem(
                text = { Text(stringResource(R.string.home_edit)) },
                leadingIcon = { Icon(painterResource(NectarIcons.Edit), contentDescription = null, modifier = Modifier.size(NectarIconSize.Sm)) },
                onClick = onEnterEdit,
            )
        }
    }
}
