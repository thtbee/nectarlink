// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.deck

import android.app.Activity
import android.content.Context
import android.content.res.Configuration
import android.view.HapticFeedbackConstants
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.AlertDialog
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.home.PcOutputsSheet
import app.nectarlink.android.ui.home.pcDefaultOutput
import app.nectarlink.android.ui.home.pcHardwareOutputs
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.OutlinedButton
import app.nectarlink.android.ui.kit.TextButton
import app.nectarlink.android.ui.kit.ToolTitle
import app.nectarlink.android.ui.kit.buttonShape
import app.nectarlink.android.ui.remote.ControlBlocked
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.core.DeckLayout
import app.nectarlink.core.DeckPage
import app.nectarlink.core.DeckState
import app.nectarlink.core.DeckTile
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@Composable
fun DeckScreen(
    device: Device,
    core: Core,
    /** Touchpad speed from Settings, for the touchpad a tile opens. */
    touchpadSensitivity: Float,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
    embeddedInDesk: Boolean = false,
    /** The system bar the last tiles scroll clear of. */
    bottomInset: Dp = 0.dp,
    onBusyChange: (Boolean) -> Unit = {},
    onSwipeLockChange: (Boolean) -> Unit = {},
) {
    val view = LocalView.current
    val context = LocalContext.current
    val configuration = LocalConfiguration.current
    val isLandscape = configuration.orientation == Configuration.ORIENTATION_LANDSCAPE
    val scope = rememberCoroutineScope()

    // Its own key: by position alone, a value another screen saved there could
    // come back here after Android restores the app, as another type (eccd0ad7cb0b).
    var fullScreen by rememberSaveable(key = "deck_full_screen") { mutableStateOf(false) }
    var access by remember(device.id) { mutableStateOf(Core.RemoteAccess.Allowed) }
    var commandsDenied by remember(device.id) { mutableStateOf(false) }
    // The touchpad over Deck (#1704). Kept when the phone is turned.
    var touchpadOpen by rememberSaveable(device.id, key = "deck_touchpad") { mutableStateOf(false) }
    fun pressTile(tile: DeckTile) {
        if (opensTouchpad(tile)) {
            touchpadOpen = true
            return
        }
        val runsCommands = tile.kind == "run_command" || tile.needsCommands
        scope.launch {
            when (core.deckPress(device.id, tile.id)) {
                Core.DeckPressResult.Ok -> {
                    access = Core.RemoteAccess.Allowed
                    if (runsCommands) commandsDenied = false
                }
                Core.DeckPressResult.Denied -> {
                    val chk = core.remoteCheck(device.id)
                    access = chk
                    if (chk == Core.RemoteAccess.Allowed && runsCommands) {
                        commandsDenied = true
                    }
                }
                Core.DeckPressResult.Offline -> {
                    access = Core.RemoteAccess.Offline
                }
                else -> {}
            }
        }
    }

    var confirmingPower by remember(device.id) { mutableStateOf(false) }
    var audioBarBusy by remember(device.id) { mutableStateOf(false) }
    var draggingVolume by remember(device.id) { mutableStateOf(false) }
    val deckBusy = confirmingPower || audioBarBusy || draggingVolume || touchpadOpen
    LaunchedEffect(deckBusy) { onBusyChange(deckBusy) }
    LaunchedEffect(deckBusy) { onSwipeLockChange(deckBusy) }
    DisposableEffect(Unit) {
        onDispose {
            onBusyChange(false)
            onSwipeLockChange(false)
        }
    }

    val onTilePress = rememberDeckTilePress(
        device.id,
        device.name,
        canPress = { device.online },
        onPress = ::pressTile,
        onConfirmingChange = { confirmingPower = it },
    )

    // The screen stays on while Deck is in use with its PC there: on a charger, or
    // for a while after each tap. Restore system bars on exit. Both are called
    // every time: a composable skipped by `&&` or `||` shifts the remembered
    // values after it, and one came back as another type (db2955fed729).
    // When embedded inside Desk clock (#1356), DeskScreen owns KeepScreenOn and system bars.
    if (!embeddedInDesk) {
        val charging = app.nectarlink.android.ui.rememberCharging()
        val touched = app.nectarlink.android.ui.rememberTouchedRecently()
        app.nectarlink.android.ui.KeepScreenOn(device.online && (charging || touched))
        DisposableEffect(view, device.id) {
            val window = (context as? Activity)?.window
            onDispose {
                if (window != null) {
                    WindowCompat.getInsetsController(window, view)
                        .show(WindowInsetsCompat.Type.systemBars())
                }
            }
        }

        LaunchedEffect(fullScreen, view) {
            val window = (context as? Activity)?.window ?: return@LaunchedEffect
            val controller = WindowCompat.getInsetsController(window, view)
            if (fullScreen) {
                controller.systemBarsBehavior =
                    WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                controller.hide(WindowInsetsCompat.Type.systemBars())
            } else {
                controller.show(WindowInsetsCompat.Type.systemBars())
            }
        }
    }

    // Check remote_input access on entry, as the touchpad opens, and when a press or the
    // touchpad is refused, and poll while denied (only while visible) so the banner clears
    // as soon as the user clicks Allow on the PC. "Unsupported" is asked about too: a PC that
    // takes the permission away no longer offers control, which looks the same to a press.
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val checkedOpen = remember(device.id) { booleanArrayOf(touchpadOpen) }
    LaunchedEffect(device.id, device.online, lifecycle, touchpadOpen, isBlocked(access)) {
        if (!device.online) {
            access = Core.RemoteAccess.Offline
            return@LaunchedEffect
        }
        val opened = checkedOpen[0] != touchpadOpen
        checkedOpen[0] = touchpadOpen
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            access = accessAfter(access, core.remoteCheck(device.id), opened)
            while (access == Core.RemoteAccess.Denied && device.online) {
                delay(1_500)
                access = core.remoteCheck(device.id)
            }
        }
    }

    val reducedMotion = LocalReducedMotion.current
    val layout = remember(device.deckLayout, context) {
        device.deckLayout?.let { localizedDefaults(it, context) } ?: fallbackDefaultLayout(context)
    }
    val liveState = device.deckState ?: DeckState(
        playing = false,
        volume = 50u,
        muted = false,
        micMuted = false,
        outputDevices = emptyList(),
        togglesOn = emptyList(),
        wifi = null,
        bluetooth = null,
        locked = null,
    )
    val pages = layout.pages.ifEmpty { fallbackDefaultLayout(context).pages }
    val pagerState = rememberPagerState(pageCount = { pages.size })
    val isFullScreen = !embeddedInDesk && fullScreen
    val edge = if (isFullScreen || isLandscape) 8.dp else 12.dp

    Box(modifier.fillMaxSize()) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                // Behind the touchpad, TalkBack has only the touchpad to read.
                .then(if (touchpadOpen) Modifier.clearAndSetSemantics {} else Modifier)
                .padding(start = 16.dp, top = edge, end = 16.dp),
            verticalArrangement = Arrangement.spacedBy(if (isLandscape) 8.dp else 12.dp),
        ) {
            // Header row: Back, PC name + status dot, Full-screen toggle (hidden when Desk owns full screen)
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = onBack) {
                    Icon(
                        painter = painterResource(NectarIcons.Back),
                        contentDescription = stringResource(R.string.action_back),
                    )
                }
                Spacer(Modifier.width(4.dp))
                Column(modifier = Modifier.weight(1f)) {
                    ToolTitle(tool = stringResource(R.string.action_deck_pc), deviceName = device.name, online = device.online)
                    if (!isFullScreen && !isLandscape) {
                        Text(
                            stringResource(R.string.deck_hint, device.name),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 4,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                if (!embeddedInDesk) {
                    OutlinedButton(
                        onClick = { fullScreen = !fullScreen },
                        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
                    ) {
                        Text(
                            stringResource(if (fullScreen) R.string.deck_exit_fullscreen else R.string.deck_fullscreen),
                            style = MaterialTheme.typography.labelMedium,
                        )
                    }
                }
            }

            if (device.online && access == Core.RemoteAccess.Denied) {
                ControlBlocked(
                    title = stringResource(R.string.remote_denied_title, device.name),
                    text = stringResource(R.string.remote_denied_text, device.name),
                    modifier = Modifier.weight(1f),
                )
                return@Column
            }

            // Compact PC audio header bar (volume, mute, and active output device), once the
            // PC said how it's set: until then there's no volume to show or change.
            if (!isFullScreen && device.online && device.deckState != null) {
                DeckAudioHeaderBar(
                    pcId = device.id,
                    pcName = device.name,
                    liveState = liveState,
                    onSetPcAudio = { vol, muted -> core.setPcAudio(device.id, vol, muted) },
                    onPickOutput = { output -> core.setPcAudioOutput(device.id, output) },
                    onSetRadio = { wifi, bluetooth -> core.setPcRadio(device.id, wifi, bluetooth) },
                    onDialogOpenChange = { audioBarBusy = it },
                    onDraggingVolumeChange = { draggingVolume = it },
                )
            }

            // Status / permission banners
            if (!device.online) {
                DeckBanner(
                    title = stringResource(R.string.remote_offline_text, device.name),
                    text = null,
                )
            } else if (commandsDenied) {
                DeckBanner(
                    title = stringResource(R.string.deck_commands_denied_title, device.name),
                    text = stringResource(R.string.deck_commands_denied_text, device.name),
                    onDismiss = { commandsDenied = false },
                )
            }

            // Page tabs when multiple pages exist
            if (pages.size > 1) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    pages.forEachIndexed { index, page ->
                        FilterChip(
                            selected = pagerState.currentPage == index,
                            onClick = {
                                scope.launch {
                                    if (reducedMotion) {
                                        pagerState.scrollToPage(index)
                                    } else {
                                        pagerState.animateScrollToPage(index)
                                    }
                                }
                            },
                            label = {
                                Text(
                                    page.name,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            },
                        )
                    }
                }
            }

            // Swipable pages of tactile Deck tiles
            HorizontalPager(
                state = pagerState,
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f),
            ) { pageIndex ->
                val page = pages.getOrNull(pageIndex) ?: pages.first()
                if (page.tiles.isEmpty()) {
                    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        Text(
                            stringResource(R.string.deck_empty_page, device.name),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialResource.onSurfaceVariant(),
                            textAlign = TextAlign.Center,
                            modifier = Modifier.padding(24.dp),
                        )
                    }
                } else {
                    // Three on a phone, more on a tablet or an open foldable, fewer with large text.
                    val fontScale = LocalConfiguration.current.fontScale.coerceIn(1f, 1.5f)
                    LazyVerticalGrid(
                        columns = GridCells.Adaptive(((if (isLandscape) 130 else 100) * fontScale).dp),
                        modifier = Modifier.fillMaxSize(),
                        contentPadding = PaddingValues(top = 4.dp, bottom = 4.dp + edge + bottomInset),
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        items(page.tiles, key = { it.id }) { tile ->
                            DeckTileButton(
                                tile = tile,
                                picture = rememberDeckPicture(core, device.id, tile.image, device.deckLayout),
                                liveState = liveState,
                                compact = isLandscape,
                                enabled = device.online,
                                onPress = { onTilePress(tile) },
                            )
                        }
                    }
                }
            }
        }
        DeckTouchpad(
            visible = touchpadOpen,
            device = device,
            core = core,
            sensitivity = touchpadSensitivity,
            access = access,
            onStatus = { access = it },
            onClose = { touchpadOpen = false },
            bottomInset = bottomInset,
        )
    }
}

private const val KIND_RESTART = "restart_pc"
private const val KIND_SHUT_DOWN = "shut_down_pc"

/** A Deck button asks first for restart and shut down, wherever the tile is shown. */
@Composable
internal fun rememberDeckTilePress(
    pcId: String,
    pcName: String,
    session: Any? = null,
    canPress: (DeckTile) -> Boolean,
    // Before `onPress`, so a trailing lambda at a call site stays `onPress`.
    onConfirmingChange: (Boolean) -> Unit = {},
    onPress: (DeckTile) -> Unit,
): (DeckTile) -> Unit {
    val view = LocalView.current
    var confirming by remember(pcId, session) { mutableStateOf<DeckTile?>(null) }
    LaunchedEffect(confirming != null) { onConfirmingChange(confirming != null) }
    DisposableEffect(Unit) { onDispose { onConfirmingChange(false) } }
    confirming?.let { tile ->
        val restart = tile.kind == KIND_RESTART
        val available = canPress(tile)
        LaunchedEffect(available) {
            if (!available) confirming = null
        }
        AlertDialog(
            onDismissRequest = { confirming = null },
            title = {
                Text(stringResource(
                    if (restart) R.string.deck_confirm_restart_title else R.string.deck_confirm_shut_down_title,
                    pcName,
                ))
            },
            text = { Text(stringResource(R.string.deck_confirm_power_text)) },
            confirmButton = {
                TextButton(enabled = available, onClick = {
                    confirming = null
                    if (canPress(tile)) onPress(tile)
                }) {
                    Text(stringResource(if (restart) R.string.deck_confirm_restart else R.string.deck_confirm_shut_down))
                }
            },
            dismissButton = {
                TextButton(onClick = { confirming = null }) { Text(stringResource(android.R.string.cancel)) }
            },
        )
    }

    return { tile ->
        if (canPress(tile)) {
            view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
            if (tile.kind == KIND_RESTART || tile.kind == KIND_SHUT_DOWN) {
                confirming = tile
            } else {
                onPress(tile)
            }
        }
    }
}

/** The shade at the bottom of a tile's picture, under its label. */
private val PICTURE_SHADE = Color.Black.copy(alpha = 0.7f)

private object MaterialResource {
    @Composable
    fun onSurfaceVariant(): Color = MaterialTheme.colorScheme.onSurfaceVariant
}

@Composable
private fun DeckAudioHeaderBar(
    pcId: String,
    pcName: String,
    liveState: DeckState,
    onSetPcAudio: (volume: Int?, muted: Boolean?) -> Unit,
    onPickOutput: (String) -> Unit,
    onSetRadio: (wifi: Boolean?, bluetooth: Boolean?) -> Unit,
    onDialogOpenChange: (Boolean) -> Unit = {},
    onDraggingVolumeChange: (Boolean) -> Unit = {},
) {
    var draggingVolume by remember { mutableStateOf<Float?>(null) }
    var lastSentVolume by remember { mutableStateOf(liveState.volume.toInt()) }
    if (draggingVolume == null) {
        lastSentVolume = liveState.volume.toInt()
    }
    var showOutputs by remember { mutableStateOf(false) }
    var radioDialogOpen by remember { mutableStateOf(false) }
    LaunchedEffect(draggingVolume != null) { onDraggingVolumeChange(draggingVolume != null) }
    LaunchedEffect(showOutputs || radioDialogOpen) { onDialogOpenChange(showOutputs || radioDialogOpen) }
    DisposableEffect(Unit) {
        onDispose {
            onDraggingVolumeChange(false)
            onDialogOpenChange(false)
        }
    }
    val shownVolume = draggingVolume?.roundToInt() ?: liveState.volume.toInt()
    val defaultOutput = pcDefaultOutput(liveState)
    val outputCount = pcHardwareOutputs(liveState).size
    val volumeLabel = stringResource(R.string.pc_audio_volume)

    Surface(
        shape = MaterialTheme.shapes.large,
        color = MaterialTheme.colorScheme.surfaceContainer,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                // An icon, as on Desk clock: in words it leaves the bar no room in some languages.
                IconButton(onClick = { onSetPcAudio(null, !liveState.muted) }) {
                    Icon(
                        painterResource(NectarIcons.forMute(liveState.muted)),
                        contentDescription = stringResource(
                            if (liveState.muted) R.string.pc_audio_unmute else R.string.pc_audio_mute,
                        ),
                        modifier = Modifier.size(NectarIconSize.Md),
                    )
                }
                Slider(
                    value = (draggingVolume ?: liveState.volume.toFloat()).coerceIn(0f, 100f),
                    onValueChange = { v ->
                        draggingVolume = v
                        val rounded = v.roundToInt()
                        if (rounded != lastSentVolume) {
                            lastSentVolume = rounded
                            onSetPcAudio(rounded, null)
                        }
                    },
                    onValueChangeFinished = { draggingVolume = null },
                    valueRange = 0f..100f,
                    modifier = Modifier
                        .weight(1f)
                        .semantics { contentDescription = volumeLabel },
                )
                Text(
                    text = if (liveState.muted) {
                        stringResource(R.string.pc_audio_muted)
                    } else {
                        stringResource(R.string.deck_volume_percent, shownVolume)
                    },
                    style = MaterialTheme.typography.labelMedium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.widthIn(max = 96.dp),
                )
            }
            if (defaultOutput != null) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = 48.dp)
                        // One output is nothing to pick from, and the slider above is its volume.
                        .then(
                            if (outputCount > 1) {
                                Modifier.clickable(role = Role.Button) { showOutputs = true }
                            } else {
                                Modifier
                            },
                        )
                        .padding(horizontal = 4.dp, vertical = 2.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(
                        text = stringResource(R.string.pc_audio_output, defaultOutput.name),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    if (outputCount > 1) {
                        Spacer(Modifier.width(8.dp))
                        Text(
                            text = "$outputCount",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.primary,
                        )
                    }
                }
            }
            // The PC's Wi-Fi and Bluetooth (#636).
            app.nectarlink.android.ui.home.PcRadioSwitches(
                pcName = pcName,
                state = liveState,
                onSet = onSetRadio,
                modifier = Modifier.padding(horizontal = 4.dp),
                onDialogOpenChange = { radioDialogOpen = it },
            )
        }
    }

    if (showOutputs && outputCount > 0) {
        PcOutputsSheet(
            pcId = pcId,
            pcName = pcName,
            deckState = liveState,
            onPick = onPickOutput,
            onDismiss = { showOutputs = false },
        )
    }
}

@Composable
private fun DeckBanner(
    title: String,
    text: String?,
    onDismiss: (() -> Unit)? = null,
) {
    Surface(
        shape = MaterialTheme.shapes.large,
        color = MaterialTheme.colorScheme.secondaryContainer,
        contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.titleSmall)
                if (text != null) {
                    Spacer(Modifier.height(2.dp))
                    Text(text, style = MaterialTheme.typography.bodySmall)
                }
            }
            if (onDismiss != null) {
                val dismissLabel = stringResource(R.string.action_dismiss)
                IconButton(onClick = onDismiss) {
                    Icon(
                        painter = painterResource(NectarIcons.Close),
                        contentDescription = dismissLabel,
                        modifier = Modifier.size(NectarIconSize.Md),
                    )
                }
            }
        }
    }
}

private data class TilePalette(
    val bg: Color,
    val border: Color,
    val accent: Color,
    val fg: Color,
    val iconWell: Color,
)

@Composable
private fun tilePalette(highlighted: Boolean): TilePalette {
    val scheme = MaterialTheme.colorScheme
    return if (highlighted) {
        TilePalette(
            bg = scheme.primaryContainer,
            border = scheme.primary,
            accent = scheme.primary,
            fg = scheme.onPrimaryContainer,
            iconWell = scheme.surfaceContainerHigh,
        )
    } else {
        TilePalette(
            bg = scheme.surfaceContainerHigh,
            border = scheme.outlineVariant,
            accent = scheme.primary,
            fg = scheme.onSurface,
            iconWell = scheme.secondaryContainer,
        )
    }
}

@Composable
internal fun liveBadgeText(tile: DeckTile, state: DeckState): String? = when (tile.kind) {
    // On and off in turn (#640).
    "toggle" -> stringResource(if (tile.id in state.togglesOn) R.string.deck_on else R.string.deck_off)
    "media_play_pause" -> stringResource(if (state.playing) R.string.deck_playing else R.string.deck_paused)
    "volume_mute" ->
        if (state.muted) stringResource(R.string.deck_muted)
        else if (state.volume > 0u) stringResource(R.string.deck_volume_percent, state.volume.toInt())
        else null
    "mic_mute" -> when (state.micMuted) {
        true -> stringResource(R.string.deck_muted)
        false -> stringResource(R.string.deck_live)
        null -> null
    }
    else -> null
}

internal fun isLiveHighlighted(tile: DeckTile, state: DeckState): Boolean = when (tile.kind) {
    "toggle" -> tile.id in state.togglesOn
    "media_play_pause" -> state.playing
    "volume_mute" -> state.muted
    "mic_mute" -> state.micMuted == true
    else -> false
}

private fun effectiveIcon(tile: DeckTile, state: DeckState): String = when {
    tile.kind == "media_play_pause" && state.playing -> "pause"
    tile.kind == "mic_mute" && state.micMuted == true -> "mic_off"
    tile.kind == "volume_mute" && state.muted -> "volume_off"
    tile.kind == "toggle" && tile.icon == "toggle" && tile.id in state.togglesOn -> "toggle_on"
    else -> tile.icon
}

internal fun deckTileIcon(tile: DeckTile, state: DeckState? = null): Int =
    NectarIcons.forDeckIcon(
        name = if (state == null) tile.icon else effectiveIcon(tile, state),
        highlighted = state != null && isLiveHighlighted(tile, state),
    )

/**
 * The picture `image` of a tile on PC `deviceId`'s Deck (#490), or null while
 * the phone doesn't have it or it doesn't decode. Looked for again on each
 * new `layout`, since the core sends the layout again once it has fetched one.
 */
@Composable
private fun rememberDeckPicture(core: Core, deviceId: String, image: String?, layout: DeckLayout?): ImageBitmap? {
    val picture by produceState(image?.let { deckPictures.cached(it) }, deviceId, image, layout) {
        if (image == null) {
            value = null
            return@produceState
        }
        val cached = deckPictures.cached(image)
        value = cached ?: withContext(Dispatchers.IO) {
            deckPictures.load(image) { core.deckImage(deviceId, image) }
        }
    }
    return picture
}

@Composable
private fun DeckTileButton(
    tile: DeckTile,
    picture: ImageBitmap?,
    liveState: DeckState,
    compact: Boolean,
    enabled: Boolean,
    onPress: () -> Unit,
) {
    val reducedMotion = LocalReducedMotion.current
    val badge = liveBadgeText(tile, liveState)
    val highlighted = isLiveHighlighted(tile, liveState)
    val palette = tilePalette(highlighted)
    val currentOnPress by rememberUpdatedState(onPress)

    val touches = remember { MutableInteractionSource() }
    val pressed by touches.collectIsPressedAsState()
    val scale by animateFloatAsState(
        targetValue = if (pressed && !reducedMotion) 0.96f else 1f,
        animationSpec = if (reducedMotion) snap() else spring(stiffness = Spring.StiffnessHigh),
        label = "tileScale",
    )

    val a11yDescription = if (badge != null) {
        stringResource(R.string.deck_tile_with_badge, tile.label, badge)
    } else {
        tile.label
    }
    val fontScale = LocalConfiguration.current.fontScale.coerceIn(1f, 1.35f)
    val tileHeight = ((if (compact) 98 else 118) * fontScale).dp

    Surface(
        shape = MaterialTheme.shapes.large,
        color = palette.bg.copy(alpha = if (enabled) 1f else 0.55f),
        contentColor = palette.fg,
        border = BorderStroke(
            width = if (highlighted) 2.dp else 1.dp,
            color = if (highlighted) palette.accent else palette.border,
        ),
        modifier = Modifier
            .fillMaxWidth()
            .height(tileHeight)
            .graphicsLayer {
                scaleX = scale
                scaleY = scale
            }
            .clip(MaterialTheme.shapes.large)
            .semantics(mergeDescendants = true) { contentDescription = a11yDescription }
            // A keyboard and a D-pad reach it too, and the ripple shows a press under Reduce motion.
            .clickable(
                interactionSource = touches,
                indication = LocalIndication.current,
                enabled = enabled,
                role = Role.Button,
                onClick = { currentOnPress() },
            ),
    ) {
        // The tile's picture fills it, under a shade that keeps the label
        // readable; the Surface clips it to the tile's rounded shape.
        if (picture != null) {
            Image(
                bitmap = picture,
                contentDescription = null,
                contentScale = ContentScale.Crop,
                alpha = if (enabled) 1f else 0.55f,
                modifier = Modifier.fillMaxSize(),
            )
            Box(
                Modifier
                    .fillMaxSize()
                    .background(Brush.verticalGradient(0.4f to Color.Transparent, 1f to PICTURE_SHADE)),
            )
        }
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(horizontal = 11.dp, vertical = 10.dp),
            verticalArrangement = Arrangement.SpaceBetween,
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = if (picture != null) Arrangement.End else Arrangement.SpaceBetween,
                verticalAlignment = Alignment.Top,
            ) {
                if (picture == null) {
                    Box(
                        modifier = Modifier
                            .size(if (compact) 34.dp else 36.dp)
                            .background(palette.iconWell, MaterialTheme.shapes.medium),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(
                            painter = painterResource(deckTileIcon(tile, liveState)),
                            contentDescription = null,
                            tint = palette.fg,
                            modifier = Modifier.size(if (compact) NectarIconSize.Sm else NectarIconSize.Md),
                        )
                    }
                }

                if (badge != null) {
                    Spacer(Modifier.width(6.dp))
                    Surface(
                        shape = buttonShape(),
                        color = if (highlighted) palette.accent else palette.iconWell,
                        contentColor = if (highlighted) MaterialTheme.colorScheme.onPrimary else palette.fg,
                    ) {
                        Text(
                            text = badge,
                            style = MaterialTheme.typography.labelSmall,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            softWrap = false,
                            overflow = TextOverflow.Ellipsis,
                            autoSize = TextAutoSize.StepBased(
                                minFontSize = 7.sp,
                                maxFontSize = MaterialTheme.typography.labelSmall.fontSize,
                                stepSize = 0.5.sp,
                            ),
                            modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp),
                        )
                    }
                }
            }

            Text(
                text = tile.label,
                style = if (compact) MaterialTheme.typography.labelLarge else MaterialTheme.typography.titleSmall,
                fontWeight = FontWeight.SemiBold,
                color = if (picture != null) Color.White else palette.fg,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

private fun fallbackDefaultLayout(context: Context): DeckLayout = DeckLayout(
    pages = listOf(
        DeckPage(
            id = "main",
            name = context.getString(R.string.deck_default_page_main),
            tiles = listOf(
                DeckTile("play_pause", context.getString(R.string.deck_default_play_pause), "play", "amber", "media_play_pause", image = null),
                DeckTile("prev_track", context.getString(R.string.deck_default_previous), "skip_previous", "slate", "media_previous", image = null),
                DeckTile("next_track", context.getString(R.string.deck_default_next), "skip_next", "slate", "media_next", image = null),
                DeckTile("vol_down", context.getString(R.string.deck_default_volume_down), "volume_down", "teal", "volume_down", image = null),
                DeckTile("vol_up", context.getString(R.string.deck_default_volume_up), "volume_up", "teal", "volume_up", image = null),
                DeckTile("vol_mute", context.getString(R.string.deck_default_volume_mute), "volume_off", "teal", "volume_mute", image = null),
                DeckTile("mic_mute", context.getString(R.string.deck_default_mic_mute), "mic", "coral", "mic_mute", image = null),
                DeckTile("show_desktop", context.getString(R.string.deck_default_show_desktop), "desktop", "blue", "show_desktop", image = null),
                DeckTile("switch_window", context.getString(R.string.deck_default_switch_window), "switch_window", "blue", "switch_window", image = null),
                DeckTile("screenshot", context.getString(R.string.deck_default_screenshot), "screenshot", "violet", "screenshot", image = null),
                DeckTile("lock_pc", context.getString(R.string.deck_default_lock_pc), "lock", "red", "lock_pc", image = null),
            ),
        ),
    ),
)

/**
 * The string for a label the PC's default Deck uses, or null for one the user
 * chose. The PC sends these in English, whatever language this phone is in.
 */
internal fun defaultDeckLabel(label: String): Int? = when (label) {
    "Play / pause" -> R.string.deck_default_play_pause
    "Previous" -> R.string.deck_default_previous
    "Next" -> R.string.deck_default_next
    "Volume down" -> R.string.deck_default_volume_down
    "Volume up" -> R.string.deck_default_volume_up
    "Mute audio" -> R.string.deck_default_volume_mute
    "Mic mute" -> R.string.deck_default_mic_mute
    "Show desktop" -> R.string.deck_default_show_desktop
    "Switch window" -> R.string.deck_default_switch_window
    "Screenshot" -> R.string.deck_default_screenshot
    "Lock PC" -> R.string.deck_default_lock_pc
    "Turn the screens off" -> R.string.deck_default_screen_off
    "Restart" -> R.string.deck_default_restart
    "Shut down" -> R.string.deck_default_shut_down
    "Macro" -> R.string.deck_default_macro
    "Zoom in" -> R.string.remote_zoom_in
    "Zoom out" -> R.string.remote_zoom_out
    "Magnifier off" -> R.string.remote_magnifier_off
    "Touchpad" -> R.string.remote_mode_touchpad
    else -> null
}

@Composable
internal fun deckTileLabel(tile: DeckTile): String =
    defaultDeckLabel(tile.label)?.let { stringResource(it) } ?: tile.label

private fun localizedDefaults(layout: DeckLayout, context: android.content.Context) = layout.copy(
    pages = layout.pages.map { page ->
        page.copy(
            name = if (page.id == "main" && page.name == "Main") {
                context.getString(R.string.deck_default_page_main)
            } else {
                page.name
            },
            tiles = page.tiles.map { tile ->
                defaultDeckLabel(tile.label)?.let { tile.copy(label = context.getString(it)) } ?: tile
            },
        )
    },
)
