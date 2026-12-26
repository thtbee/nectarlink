// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.desk

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.absolutePadding
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalLocale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.Device
import app.nectarlink.android.media.PcMedia
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.core.DeckState
import app.nectarlink.core.MediaAction
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** How long Lock PC is held before it locks. */
internal const val HOLD_TO_LOCK_MS = 700

/**
 * The one tray (#1219), rising from the bottom on a tap: the song, its
 * transport and the PC's volume; then Remote, Deck and Lock PC; then Night, Tasks,
 * Customize and Exit along the bottom edge. In landscape the song and its
 * controls take the left, the actions the right. With no player (media off,
 * PC asleep with no Wake) it's one column.
 */
@Composable
internal fun DeskTrayHost(
    visible: Boolean,
    device: Device,
    core: Core,
    summary: PcMedia.Summary?,
    deckState: DeckState?,
    showPlayer: Boolean,
    night: Boolean,
    landscape: Boolean,
    small: Boolean,
    insets: DeskInsets,
    onTouch: () -> Unit,
    onHolding: (Boolean) -> Unit,
    onHeight: (Int) -> Unit,
    onNight: () -> Unit,
    onTasks: () -> Unit,
    onCustomize: () -> Unit,
    onExit: () -> Unit,
    onRemote: () -> Unit,
    onDeck: () -> Unit,
    lockAction: DeskLockAction,
    onUnlock: () -> Unit,
    onLocked: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val reduced = LocalReducedMotion.current
    AnimatedVisibility(
        visible = visible,
        enter = if (reduced) {
            fadeIn(tween(120))
        } else {
            slideInVertically(spring(dampingRatio = 0.77f, stiffness = 380f)) { it + it / 4 } + fadeIn(tween(300))
        },
        exit = if (reduced) {
            fadeOut(tween(120))
        } else {
            slideOutVertically(tween(400)) { it + it / 4 } + fadeOut(tween(300))
        },
        modifier = modifier,
    ) {
        val look = LocalDeskLook.current
        val colors = MaterialTheme.colorScheme
        val shape: Shape = if (look.graphite) RoundedCornerShape(4.dp) else RoundedCornerShape(28.dp)
        val player = playerKind(device, summary, deckState, showPlayer)
        val two = landscape && player != PlayerKind.None
        val side = if (landscape) Modifier.absolutePadding(left = insets.left, right = insets.right) else Modifier.padding(horizontal = 10.dp)
        Box(
            contentAlignment = Alignment.BottomCenter,
            modifier = Modifier.fillMaxWidth().then(side).padding(bottom = 10.dp),
        ) {
            Column(
                verticalArrangement = Arrangement.spacedBy(10.dp),
                modifier = Modifier
                    .then(if (landscape && !two) Modifier.widthIn(max = 520.dp) else Modifier)
                    .fillMaxWidth()
                    .onSizeChanged { onHeight(it.height) }
                    .clip(shape)
                    .background(colors.surfaceContainerHigh)
                    .then(if (look.graphite) Modifier.border(1.dp, colors.outlineVariant, shape) else Modifier)
                    // Any touch in the tray keeps it up; a tap on its empty parts doesn't reach the clock behind.
                    .pointerInput(Unit) {
                        awaitEachGesture {
                            awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                            onTouch()
                            do {
                                val event = awaitPointerEvent(PointerEventPass.Initial)
                            } while (event.changes.any { it.pressed })
                            onTouch()
                        }
                    }
                    .pointerInput(Unit) { detectTapGestures { onTouch() } }
                    .padding(horizontal = 14.dp, vertical = 12.dp),
            ) {
                val playerBlock: @Composable ColumnScope.() -> Unit = {
                    Player(
                        kind = player,
                        device = device,
                        core = core,
                        summary = summary,
                        deckState = deckState,
                        landscape = landscape,
                        small = small,
                        onHolding = onHolding,
                        onTouch = onTouch,
                    )
                }
                val actions: @Composable ColumnScope.() -> Unit = {
                    if (device.online) {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                            ActionTile(NectarIcons.Desktop, stringResource(R.string.desk_remote), onRemote)
                            ActionTile(NectarIcons.Dashboard, stringResource(R.string.action_deck_pc), onDeck)
                            when (lockAction) {
                                DeskLockAction.Lock -> HoldToLock(
                                    onLock = {
                                        core.pcPower(device.id, sleep = false)
                                    },
                                    onLocked = onLocked,
                                    onHolding = onHolding,
                                )
                                DeskLockAction.Unlock -> UnlockTile(
                                    onUnlock = {
                                        onTouch()
                                        onUnlock()
                                    },
                                )
                                DeskLockAction.Hidden -> Unit
                            }
                        }
                    }
                    val dim: @Composable RowScope.() -> Unit = {
                        UtilityButton(NectarIcons.DarkMode, stringResource(R.string.desk_night), onNight, on = night)
                    }
                    val tasks: @Composable RowScope.() -> Unit = {
                        UtilityButton(NectarIcons.Checklist, stringResource(R.string.desk_tasks), onTasks)
                    }
                    val customize: @Composable RowScope.() -> Unit = {
                        UtilityButton(NectarIcons.Tune, stringResource(R.string.desk_customize), onCustomize)
                    }
                    val exit: @Composable RowScope.() -> Unit = {
                        UtilityButton(NectarIcons.Close, stringResource(R.string.desk_leave), onExit)
                    }
                    val buttons = listOf(dim, tasks, customize, exit)
                    // Four across; large text gets two rows, so the names stay readable.
                    buttons.chunked(if (LocalDensity.current.fontScale > LARGE_TEXT) 2 else 4).forEach { row ->
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                            row.forEach { button -> button() }
                        }
                    }
                }
                if (two) {
                    Row(horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.CenterVertically) {
                        Column(
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                            modifier = Modifier.weight(1.1f),
                            content = playerBlock,
                        )
                        Column(
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                            modifier = Modifier.weight(1f),
                            content = actions,
                        )
                    }
                } else {
                    if (player != PlayerKind.None) {
                        Column(verticalArrangement = Arrangement.spacedBy(2.dp), content = playerBlock)
                        HorizontalDivider(
                            color = colors.outlineVariant.copy(alpha = 0.7f),
                            modifier = Modifier.padding(horizontal = 4.dp, vertical = 2.dp),
                        )
                    }
                    actions()
                }
            }
        }
    }
}

private enum class PlayerKind { None, Wake, Player }

private fun playerKind(device: Device, summary: PcMedia.Summary?, deckState: DeckState?, showPlayer: Boolean): PlayerKind =
    when {
        !device.online -> if (device.canWake) PlayerKind.Wake else PlayerKind.None
        showPlayer && (summary != null || deckState != null) -> PlayerKind.Player
        else -> PlayerKind.None
    }

/** The song on its own row, transport under it, then the PC's volume; or Wake while the PC sleeps. */
@Composable
private fun ColumnScope.Player(
    kind: PlayerKind,
    device: Device,
    core: Core,
    summary: PcMedia.Summary?,
    deckState: DeckState?,
    landscape: Boolean,
    small: Boolean,
    onHolding: (Boolean) -> Unit,
    onTouch: () -> Unit,
) {
    val look = LocalDeskLook.current
    val colors = MaterialTheme.colorScheme
    val locale = LocalLocale.current.platformLocale
    val scope = rememberCoroutineScope()
    when (kind) {
        PlayerKind.None -> Unit
        PlayerKind.Wake -> {
            val label = stringResource(R.string.desk_wake, device.name)
            val shape = if (look.graphite) RoundedCornerShape(3.dp) else RoundedCornerShape(26.dp)
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier
                    .fillMaxWidth()
                    .height(52.dp)
                    .clip(shape)
                    .background(if (look.graphite) colors.onSurface else colors.primaryContainer)
                    .clickable(role = Role.Button) { core.wake(device.id) },
            ) {
                val ink = if (look.graphite) colors.surface else colors.onPrimaryContainer
                Icon(painterResource(NectarIcons.Power), contentDescription = null, tint = ink, modifier = Modifier.size(20.dp))
                Text(look.caps(label, locale), style = look.label(15.sp).copy(color = ink), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        PlayerKind.Player -> {
            val playing = summary?.playing ?: (deckState?.playing == true)
            val output = deckState?.outputDevices?.firstOrNull { it.isDefault }?.name
                ?: deckState?.outputDevices?.firstOrNull()?.name
                ?: device.name
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                modifier = Modifier.fillMaxWidth().padding(start = 2.dp, end = 2.dp, top = 2.dp),
            ) {
                if (summary != null) DeskArt(summary.artwork, 44.dp)
                Column(Modifier.weight(1f)) {
                    Text(
                        summary?.title?.takeIf { it.isNotBlank() } ?: stringResource(R.string.desk_nothing_playing),
                        style = look.label(15.sp).copy(
                            fontWeight = if (summary != null) FontWeight.SemiBold else FontWeight.Medium,
                            fontFamily = look.fonts.sans,
                            fontSize = 15.sp,
                            letterSpacing = 0.sp,
                        ),
                        color = if (summary != null) colors.onSurface else colors.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    val artist = summary?.subtitle?.trim().orEmpty()
                    Text(
                        if (artist.isNotEmpty() && !artist.contains(output, ignoreCase = true)) "$artist · $output" else artist.ifEmpty { output },
                        style = look.label(13.sp, FontWeight.Normal).copy(fontFamily = look.fonts.sans, fontSize = 13.sp, letterSpacing = 0.sp),
                        color = colors.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            val transport: @Composable () -> Unit = {
                Transport(
                    playing = playing,
                    gap = if (landscape && !small) 0.dp else 22.dp,
                    graphite = look.graphite,
                    onPrevious = {
                        if (summary != null) {
                            core.pcMedia.command(device.id, summary.playerId, MediaAction.PREVIOUS)
                        } else {
                            scope.launch { core.deckPress(device.id, "media_previous") }
                        }
                    },
                    onPlay = {
                        if (summary != null) {
                            core.pcMedia.command(device.id, summary.playerId, if (playing) MediaAction.PAUSE else MediaAction.PLAY)
                        } else {
                            scope.launch { core.deckPress(device.id, "media_play_pause") }
                        }
                    },
                    onNext = {
                        if (summary != null) {
                            core.pcMedia.command(device.id, summary.playerId, MediaAction.NEXT)
                        } else {
                            scope.launch { core.deckPress(device.id, "media_next") }
                        }
                    },
                )
            }
            val volume: @Composable (Modifier) -> Unit = { m ->
                if (deckState != null) Volume(device, core, deckState, onHolding, onTouch, m)
            }
            if (landscape && !small) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    transport()
                    volume(Modifier.weight(1f))
                }
            } else {
                Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) { transport() }
                volume(Modifier.fillMaxWidth())
            }
        }
    }
}

@Composable
internal fun Transport(
    playing: Boolean,
    gap: Dp,
    graphite: Boolean,
    onPrevious: () -> Unit,
    onPlay: () -> Unit,
    onNext: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    // Media transport buttons follow playback time (left-to-right), never reading direction (#1600).
    CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(gap)) {
            RoundIcon(NectarIcons.SkipPrevious, stringResource(R.string.media_previous), 48.dp, 24.dp, null, colors.onSurface, onPrevious)
            RoundIcon(
                icon = NectarIcons.forPlayback(playing),
                description = stringResource(R.string.deck_default_play_pause),
                size = 56.dp,
                iconSize = 32.dp,
                fill = if (graphite) colors.onSurface else colors.primaryContainer,
                tint = if (graphite) colors.surface else colors.onPrimaryContainer,
                onClick = onPlay,
                square = graphite,
            )
            RoundIcon(NectarIcons.SkipNext, stringResource(R.string.media_next), 48.dp, 24.dp, null, colors.onSurface, onNext)
        }
    }
}

@Composable
private fun RoundIcon(
    icon: Int,
    description: String,
    size: Dp,
    iconSize: Dp,
    fill: Color?,
    tint: Color,
    onClick: () -> Unit,
    square: Boolean = false,
) {
    val shape = if (square) RoundedCornerShape(4.dp) else CircleShape
    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .size(size)
            .clip(shape)
            .then(if (fill != null) Modifier.background(fill) else Modifier)
            .clickable(role = Role.Button, onClickLabel = description, onClick = onClick)
            .clearAndSetSemantics {
                contentDescription = description
                role = Role.Button
                onClick {
                    onClick()
                    true
                }
            },
    ) {
        Icon(painterResource(icon), contentDescription = null, tint = tint, modifier = Modifier.size(iconSize))
    }
}

/**
 * Reports a hold to [onHolding], and its end also when the control leaves the screen with
 * the finger still on it: the tray stays up, and the pages stay put, only while it's true.
 */
@Composable
internal fun rememberHoldReport(onHolding: (Boolean) -> Unit): (Boolean) -> Unit {
    val report by rememberUpdatedState(onHolding)
    val held = remember { booleanArrayOf(false) }
    DisposableEffect(Unit) {
        onDispose { if (held[0]) report(false) }
    }
    return remember {
        { on ->
            held[0] = on
            report(on)
        }
    }
}

/** Mute, the PC's volume, and its level; the tray stays up while the slider is dragged. */
@Composable
private fun Volume(
    device: Device,
    core: Core,
    deck: DeckState,
    onHolding: (Boolean) -> Unit,
    onTouch: () -> Unit,
    modifier: Modifier,
) {
    val look = LocalDeskLook.current
    val colors = MaterialTheme.colorScheme
    var dragging by remember { mutableStateOf<Float?>(null) }
    var lastSent by remember { mutableIntStateOf(-1) }
    val shown = (dragging ?: deck.volume.toFloat()).coerceIn(0f, 100f)
    val hold = rememberHoldReport(onHolding)
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp), modifier = modifier) {
        RoundIcon(
            icon = NectarIcons.forMute(deck.muted),
            description = stringResource(if (deck.muted) R.string.pc_audio_unmute else R.string.pc_audio_mute),
            size = 48.dp,
            iconSize = 24.dp,
            fill = null,
            tint = colors.onSurface,
            onClick = { core.setPcAudio(device.id, null, !deck.muted) },
        )
        val volumeLabel = stringResource(R.string.desk_volume)
        Slider(
            value = shown,
            onValueChange = { v ->
                if (dragging == null) hold(true)
                dragging = v
                val rounded = v.roundToInt()
                if (rounded != lastSent) {
                    lastSent = rounded
                    core.setPcAudio(device.id, rounded, null)
                }
            },
            onValueChangeFinished = {
                dragging = null
                lastSent = -1
                hold(false)
                onTouch()
            },
            valueRange = 0f..100f,
            colors = SliderDefaults.colors(
                thumbColor = if (look.graphite) colors.onSurface else colors.primary,
                activeTrackColor = if (look.graphite) colors.onSurface else colors.primary,
                inactiveTrackColor = colors.surfaceContainerHighest,
            ),
            modifier = Modifier
                .weight(1f)
                .semantics { contentDescription = volumeLabel },
        )
        Text(
            if (deck.muted) stringResource(R.string.pc_audio_muted) else stringResource(R.string.desk_level, shown.roundToInt()),
            style = look.label(13.sp).copy(fontFeatureSettings = "tnum"),
            color = colors.onSurfaceVariant,
            // Beside the edge, whichever way its words read.
            textAlign = if (LocalLayoutDirection.current == LayoutDirection.Rtl) TextAlign.Left else TextAlign.Right,
            maxLines = 1,
            modifier = Modifier.width(46.dp),
        )
    }
}

/** Remote, Deck: a tile with its icon over its name. */
@Composable
private fun RowScope.ActionTile(icon: Int, label: String, onClick: () -> Unit) {
    val look = LocalDeskLook.current
    val colors = MaterialTheme.colorScheme
    val locale = LocalLocale.current.platformLocale
    val shape = if (look.graphite) RoundedCornerShape(3.dp) else RoundedCornerShape(18.dp)
    Column(
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterVertically),
        modifier = Modifier
            .weight(1f)
            .heightIn(min = 56.dp)
            .clip(shape)
            .background(if (look.graphite) Color.Transparent else colors.surfaceContainerHighest)
            .then(if (look.graphite) Modifier.border(1.dp, colors.outlineVariant, shape) else Modifier)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 4.dp, vertical = 6.dp),
    ) {
        Icon(painterResource(icon), contentDescription = null, tint = colors.onSurface, modifier = Modifier.size(24.dp))
        Text(look.caps(label, locale), style = look.label(12.5.sp).copy(color = colors.onSurface), maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/**
 * Lock PC, held to lock: it fills over [HOLD_TO_LOCK_MS], then locks. A tap only says
 * "Hold to lock", so a stray touch on a bedside clock never locks the PC. With TalkBack,
 * its action locks at once (a double tap is never a stray touch).
 */
@Composable
internal fun RowScope.HoldToLock(onLock: () -> Unit, onLocked: () -> Unit, onHolding: (Boolean) -> Unit) {
    val look = LocalDeskLook.current
    val colors = MaterialTheme.colorScheme
    val locale = LocalLocale.current.platformLocale
    val shape = if (look.graphite) RoundedCornerShape(3.dp) else RoundedCornerShape(18.dp)
    val fill = remember { Animatable(0f) }
    val scope = rememberCoroutineScope()
    var hint by remember { mutableStateOf(false) }
    var locked by remember { mutableStateOf(false) }
    val fillColor = if (look.graphite) colors.onSurface else colors.primaryContainer
    val ink = when {
        locked || fill.value > 0.5f -> if (look.graphite) colors.surface else colors.onPrimaryContainer
        else -> colors.onSurface
    }
    LaunchedEffect(hint) {
        if (hint) {
            delay(1_500)
            hint = false
        }
    }
    LaunchedEffect(locked) {
        if (locked) {
            delay(900)
            onLocked()
            locked = false
            fill.snapTo(0f)
        }
    }
    val lockLabel = stringResource(R.string.action_lock_pc)
    val label = when {
        locked -> stringResource(R.string.desk_locked)
        hint -> stringResource(R.string.desk_hold_to_lock)
        else -> lockLabel
    }
    val currentOnLock by rememberUpdatedState(onLock)
    val hold = rememberHoldReport(onHolding)
    val lock = {
        currentOnLock()
        locked = true
    }
    Column(
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterVertically),
        modifier = Modifier
            .weight(1f)
            .heightIn(min = 56.dp)
            .clip(shape)
            .background(if (look.graphite) Color.Transparent else colors.surfaceContainerHighest)
            .then(if (look.graphite) Modifier.border(1.dp, colors.outlineVariant, shape) else Modifier)
            .drawBehind {
                val progress = if (locked) 1f else fill.value
                if (progress > 0f) {
                    val fillWidth = size.width * progress
                    val x = DeskDirection.holdFillStartX(size.width, fillWidth, layoutDirection == LayoutDirection.Rtl)
                    drawRect(fillColor, topLeft = Offset(x, 0f), size = Size(fillWidth, size.height))
                }
            }
            .pointerInput(Unit) {
                detectTapGestures(
                    onPress = press@{
                        if (locked) return@press
                        hold(true)
                        try {
                            val run = scope.launch {
                                fill.animateTo(1f, tween(HOLD_TO_LOCK_MS, easing = LinearEasing))
                                lock()
                            }
                            val released = tryAwaitRelease()
                            if (run.isActive) {
                                run.cancel()
                                scope.launch { fill.animateTo(0f, tween(150)) }
                                if (released) hint = true
                            }
                        } finally {
                            hold(false)
                        }
                    },
                )
            }
            .clearAndSetSemantics {
                contentDescription = lockLabel
                role = Role.Button
                stateDescription = label.takeIf { it != lockLabel }.orEmpty()
                onClick(label = lockLabel) {
                    lock()
                    true
                }
            }
            .padding(horizontal = 4.dp, vertical = 6.dp),
    ) {
        Icon(painterResource(NectarIcons.Lock), contentDescription = null, tint = ink, modifier = Modifier.size(24.dp))
        Text(look.caps(label, locale), style = look.label(12.5.sp).copy(color = ink), maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/**
 * Unlock PC (#1341): shown in place of Lock PC while the PC's session is locked
 * and unlocking with this phone is ready. A tap asks the PC to start its normal
 * fingerprint prompt.
 */
@Composable
private fun RowScope.UnlockTile(onUnlock: () -> Unit) {
    val look = LocalDeskLook.current
    val colors = MaterialTheme.colorScheme
    val locale = LocalLocale.current.platformLocale
    val shape = if (look.graphite) RoundedCornerShape(3.dp) else RoundedCornerShape(18.dp)
    var unlocking by remember { mutableStateOf(false) }
    LaunchedEffect(unlocking) {
        if (unlocking) {
            delay(1_500)
            unlocking = false
        }
    }
    val label = stringResource(if (unlocking) R.string.desk_unlocking else R.string.action_unlock_pc)
    val bg = when {
        unlocking && look.graphite -> colors.onSurface
        unlocking -> colors.primaryContainer
        look.graphite -> Color.Transparent
        else -> colors.surfaceContainerHighest
    }
    val ink = when {
        unlocking && look.graphite -> colors.surface
        unlocking -> colors.onPrimaryContainer
        else -> colors.onSurface
    }
    Column(
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterVertically),
        modifier = Modifier
            .weight(1f)
            .heightIn(min = 56.dp)
            .clip(shape)
            .background(bg)
            .then(if (look.graphite) Modifier.border(1.dp, colors.outlineVariant, shape) else Modifier)
            .clickable(role = Role.Button) {
                if (!unlocking) {
                    unlocking = true
                    onUnlock()
                }
            }
            .padding(horizontal = 4.dp, vertical = 6.dp),
    ) {
        Icon(painterResource(NectarIcons.LockOpen), contentDescription = null, tint = ink, modifier = Modifier.size(24.dp))
        Text(look.caps(label, locale), style = look.label(12.5.sp).copy(color = ink), maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** From this font scale on, four names don't fit side by side. */
internal const val LARGE_TEXT = 1.3f

/** Night, Tasks, Customize, Exit: along the bottom edge, the icon over its name, quiet until on. */
@Composable
private fun RowScope.UtilityButton(
    icon: Int,
    label: String,
    onClick: () -> Unit,
    on: Boolean? = null,
) {
    val look = LocalDeskLook.current
    val colors = MaterialTheme.colorScheme
    val locale = LocalLocale.current.platformLocale
    val shape = if (look.graphite) RoundedCornerShape(3.dp) else RoundedCornerShape(24.dp)
    val lit = on == true
    val ink = when {
        lit && look.graphite -> colors.surface
        lit -> colors.onPrimaryContainer
        else -> colors.onSurface
    }
    val tap = if (on != null) {
        Modifier.toggleable(value = on, role = Role.Switch, onValueChange = { onClick() })
    } else {
        Modifier.clickable(role = Role.Button, onClick = onClick)
    }
    Column(
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterVertically),
        modifier = Modifier
            .weight(1f)
            .heightIn(min = 48.dp)
            .clip(shape)
            .background(if (lit) (if (look.graphite) colors.onSurface else colors.primaryContainer) else Color.Transparent)
            .then(tap)
            .padding(horizontal = 4.dp, vertical = 4.dp),
    ) {
        Icon(painterResource(icon), contentDescription = null, tint = ink, modifier = Modifier.size(20.dp))
        Text(look.caps(label, locale), style = look.label(11.5.sp).copy(color = ink), maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
