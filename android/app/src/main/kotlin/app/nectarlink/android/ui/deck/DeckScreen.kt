// SPDX-License-Identifier: GPL-3.0-or-later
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
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.home.PcAudioOutputsDialog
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
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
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
    // A restart or shut down tile waiting for "are you sure" (#490).
    var confirming by remember(device.id) { mutableStateOf<DeckTile?>(null) }

    fun pressTile(tile: DeckTile) {
        // A macro with a command step is held back by the same switch as a command tile.
        val runsCommands = tile.kind == "run_command" || tile.kind == KIND_MACRO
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

    confirming?.let { tile ->
        val restart = tile.kind == KIND_RESTART
        AlertDialog(
            onDismissRequest = { confirming = null },
            title = {
                Text(
                    stringResource(
                        if (restart) R.string.deck_confirm_restart_title else R.string.deck_confirm_shut_down_title,
                        device.name,
                    ),
                )
            },
            text = { Text(stringResource(R.string.deck_confirm_power_text)) },
            confirmButton = {
                TextButton(onClick = {
                    confirming = null
                    pressTile(tile)
                }) {
                    Text(stringResource(if (restart) R.string.deck_confirm_restart else R.string.deck_confirm_shut_down))
                }
            },
            dismissButton = {
                TextButton(onClick = { confirming = null }) { Text(stringResource(android.R.string.cancel)) }
            },
        )
    }

    // The screen stays on while Deck is in use with its PC there: on a charger, or
    // for a while after each tap. Restore system bars on exit. Both are called
    // every time: a composable skipped by `&&` or `||` shifts the remembered
    // values after it, and one came back as another type (db2955fed729).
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

    // Check remote_input access on entry and poll while denied (only while visible)
    // so the banner clears as soon as the user clicks Allow on the PC.
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(device.id, device.online, lifecycle) {
        if (!device.online) {
            access = Core.RemoteAccess.Offline
            return@LaunchedEffect
        }
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            access = core.remoteCheck(device.id)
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
    )
    val pages = layout.pages.ifEmpty { fallbackDefaultLayout(context).pages }
    val pagerState = rememberPagerState(pageCount = { pages.size })

    Column(
        modifier = modifier
            .fillMaxSize()
            .padding(
                horizontal = 16.dp,
                vertical = if (fullScreen || isLandscape) 8.dp else 12.dp,
            ),
        verticalArrangement = Arrangement.spacedBy(if (isLandscape) 8.dp else 12.dp),
    ) {
        // Header row: Back, PC name + status dot, Full-screen toggle
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = onBack) {
                Icon(
                    painter = painterResource(R.drawable.ic_back),
                    contentDescription = stringResource(R.string.action_back),
                )
            }
            Spacer(Modifier.width(4.dp))
            Column(modifier = Modifier.weight(1f)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        device.name,
                        style = if (isLandscape) MaterialTheme.typography.titleMedium else MaterialTheme.typography.titleLarge,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Spacer(Modifier.width(8.dp))
                    Surface(
                        shape = CircleShape,
                        color = if (device.online) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outline,
                        modifier = Modifier.size(8.dp),
                    ) {}
                }
                if (!fullScreen && !isLandscape) {
                    Text(
                        stringResource(R.string.deck_hint, device.name),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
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

        // Compact PC audio header bar (volume, mute, and active output device)
        if (!fullScreen && device.online) {
            DeckAudioHeaderBar(
                pcName = device.name,
                liveState = liveState,
                onSetPcAudio = { vol, muted -> core.setPcAudio(device.id, vol, muted) },
                onPickOutput = { output -> core.setPcAudioOutput(device.id, output) },
                onSetRadio = { wifi, bluetooth -> core.setPcRadio(device.id, wifi, bluetooth) },
            )
        }

        // Status / permission banners
        if (!device.online) {
            DeckBanner(
                title = stringResource(R.string.remote_offline_text, device.name),
                text = null,
            )
        } else if (access == Core.RemoteAccess.Denied) {
            DeckBanner(
                title = stringResource(R.string.remote_denied_title, device.name),
                text = stringResource(R.string.remote_denied_text, device.name),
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
                val largeFont = LocalConfiguration.current.fontScale >= 1.2f
                val columns = when {
                    isLandscape -> if (largeFont) 3 else 4
                    largeFont -> 2
                    else -> 3
                }
                LazyVerticalGrid(
                    columns = GridCells.Fixed(columns),
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(vertical = 4.dp),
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
                            onPress = {
                                view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                                // Restart and shut down end what's running on the PC: asked first (#490).
                                if (tile.kind == KIND_RESTART || tile.kind == KIND_SHUT_DOWN) {
                                    confirming = tile
                                } else {
                                    pressTile(tile)
                                }
                            },
                        )
                    }
                }
            }
        }
    }
}

private const val KIND_RESTART = "restart_pc"
private const val KIND_SHUT_DOWN = "shut_down_pc"
private const val KIND_MACRO = "macro"

/** The shade at the bottom of a tile's picture, under its label. */
private val PICTURE_SHADE = Color.Black.copy(alpha = 0.7f)

private object MaterialResource {
    @Composable
    fun onSurfaceVariant(): Color = MaterialTheme.colorScheme.onSurfaceVariant
}

@Composable
private fun DeckAudioHeaderBar(
    pcName: String,
    liveState: DeckState,
    onSetPcAudio: (volume: Int?, muted: Boolean?) -> Unit,
    onPickOutput: (String) -> Unit,
    onSetRadio: (wifi: Boolean?, bluetooth: Boolean?) -> Unit,
) {
    var draggingVolume by remember { mutableStateOf<Float?>(null) }
    var lastSentVolume by remember { mutableStateOf(liveState.volume.toInt()) }
    if (draggingVolume == null) {
        lastSentVolume = liveState.volume.toInt()
    }
    var showOutputs by remember { mutableStateOf(false) }
    val shownVolume = draggingVolume?.roundToInt() ?: liveState.volume.toInt()
    val defaultOutput = liveState.outputDevices.firstOrNull { it.isDefault } ?: liveState.outputDevices.firstOrNull()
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
                FilledTonalButton(
                    onClick = { onSetPcAudio(null, !liveState.muted) },
                    contentPadding = PaddingValues(horizontal = 10.dp, vertical = 4.dp),
                ) {
                    Text(
                        stringResource(if (liveState.muted) R.string.pc_audio_unmute else R.string.pc_audio_mute),
                        style = MaterialTheme.typography.labelMedium,
                        maxLines = 1,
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
                )
            }
            if (defaultOutput != null) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clickable(role = Role.Button) { showOutputs = true }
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
                    if (liveState.outputDevices.size > 1) {
                        Spacer(Modifier.width(8.dp))
                        Text(
                            text = "${liveState.outputDevices.size}",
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
            )
        }
    }

    if (showOutputs && liveState.outputDevices.isNotEmpty()) {
        PcAudioOutputsDialog(
            pcName = pcName,
            devices = liveState.outputDevices.filterNot { it.id == "nectarlink:phone_speaker" },
            onPick = { output ->
                onPickOutput(output)
                showOutputs = false
            },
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
                TextButton(
                    onClick = onDismiss,
                    modifier = Modifier.semantics { contentDescription = dismissLabel },
                ) {
                    Text("×", style = MaterialTheme.typography.titleMedium)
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
private fun tilePalette(
    @Suppress("UNUSED_PARAMETER") colorName: String,
    highlighted: Boolean,
): TilePalette {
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
private fun liveBadgeText(tile: DeckTile, state: DeckState): String? = when (tile.kind) {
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

private fun isLiveHighlighted(tile: DeckTile, state: DeckState): Boolean = when (tile.kind) {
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
    val palette = tilePalette(tile.color, highlighted)
    val iconName = effectiveIcon(tile, liveState)

    var pressed by remember { mutableStateOf(false) }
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
            .semantics(mergeDescendants = true) {
                role = Role.Button
                contentDescription = a11yDescription
                if (enabled) {
                    onClick(label = a11yDescription) {
                        onPress()
                        true
                    }
                }
            }
            .pointerInput(enabled, tile.id) {
                if (!enabled) return@pointerInput
                detectTapGestures(
                    onPress = {
                        pressed = true
                        try {
                            if (tryAwaitRelease()) {
                                onPress()
                            }
                        } finally {
                            pressed = false
                        }
                    },
                )
            },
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
                        DeckIcon(
                            name = iconName,
                            tint = palette.fg,
                            modifier = Modifier.size(if (compact) 18.dp else 20.dp),
                        )
                    }
                }

                if (badge != null) {
                    Spacer(Modifier.width(6.dp))
                    Surface(
                        shape = CircleShape,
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

@Composable
private fun DeckIcon(
    name: String,
    tint: Color,
    modifier: Modifier = Modifier,
) {
    val scratchPath = remember { Path() }
    Canvas(modifier = modifier) {
        drawDeckIcon(name, tint, scratchPath)
    }
}

private fun DrawScope.drawDeckIcon(name: String, color: Color, scratchPath: Path) {
    val w = size.width
    val h = size.height
    val stroke = Stroke(
        width = w * 0.095f,
        cap = StrokeCap.Round,
        join = StrokeJoin.Round,
    )
    fun sx(x: Float) = x / 24f * w
    fun sy(y: Float) = y / 24f * h
    fun pt(x: Float, y: Float) = Offset(sx(x), sy(y))

    when (name) {
        "play", "play_pause" -> {
            scratchPath.rewind()
            scratchPath.moveTo(sx(6f), sy(4.5f))
            scratchPath.lineTo(sx(19f), sy(12f))
            scratchPath.lineTo(sx(6f), sy(19.5f))
            scratchPath.close()
            drawPath(scratchPath, color = color, style = stroke)
        }
        "pause" -> {
            drawLine(color, pt(8f, 5f), pt(8f, 19f), strokeWidth = stroke.width * 1.15f, cap = StrokeCap.Round)
            drawLine(color, pt(16f, 5f), pt(16f, 19f), strokeWidth = stroke.width * 1.15f, cap = StrokeCap.Round)
        }
        "skip_next" -> {
            scratchPath.rewind()
            scratchPath.moveTo(sx(5f), sy(5f))
            scratchPath.lineTo(sx(15f), sy(12f))
            scratchPath.lineTo(sx(5f), sy(19f))
            scratchPath.close()
            drawPath(scratchPath, color = color, style = stroke)
            drawLine(color, pt(19f, 5f), pt(19f, 19f), strokeWidth = stroke.width, cap = StrokeCap.Round)
        }
        "skip_previous" -> {
            scratchPath.rewind()
            scratchPath.moveTo(sx(19f), sy(5f))
            scratchPath.lineTo(sx(9f), sy(12f))
            scratchPath.lineTo(sx(19f), sy(19f))
            scratchPath.close()
            drawPath(scratchPath, color = color, style = stroke)
            drawLine(color, pt(5f, 5f), pt(5f, 19f), strokeWidth = stroke.width, cap = StrokeCap.Round)
        }
        "volume_up" -> {
            drawSpeakerCone(color, stroke, scratchPath, ::sx, ::sy)
            drawArc(
                color = color,
                startAngle = -45f,
                sweepAngle = 90f,
                useCenter = false,
                topLeft = pt(12f, 8f),
                size = Size(sx(5f), sy(8f)),
                style = stroke,
            )
            drawArc(
                color = color,
                startAngle = -45f,
                sweepAngle = 90f,
                useCenter = false,
                topLeft = pt(14f, 5f),
                size = Size(sx(7f), sy(14f)),
                style = stroke,
            )
        }
        "volume_down" -> {
            drawSpeakerCone(color, stroke, scratchPath, ::sx, ::sy)
            drawArc(
                color = color,
                startAngle = -45f,
                sweepAngle = 90f,
                useCenter = false,
                topLeft = pt(12.5f, 8f),
                size = Size(sx(5f), sy(8f)),
                style = stroke,
            )
        }
        "volume_off" -> {
            drawSpeakerCone(color, stroke, scratchPath, ::sx, ::sy)
            drawLine(color, pt(16f, 9f), pt(21f, 15f), strokeWidth = stroke.width, cap = StrokeCap.Round)
            drawLine(color, pt(21f, 9f), pt(16f, 15f), strokeWidth = stroke.width, cap = StrokeCap.Round)
        }
        "mic", "mic_off" -> {
            drawRoundRect(
                color = color,
                topLeft = pt(9f, 3f),
                size = Size(sx(6f), sy(10f)),
                cornerRadius = CornerRadius(sx(3f), sy(3f)),
                style = stroke,
            )
            drawArc(
                color = color,
                startAngle = 0f,
                sweepAngle = 180f,
                useCenter = false,
                topLeft = pt(5f, 6f),
                size = Size(sx(14f), sy(11f)),
                style = stroke,
            )
            drawLine(color, pt(12f, 17f), pt(12f, 21f), strokeWidth = stroke.width, cap = StrokeCap.Round)
            drawLine(color, pt(8f, 21f), pt(16f, 21f), strokeWidth = stroke.width, cap = StrokeCap.Round)
            if (name == "mic_off") {
                drawLine(color, pt(4f, 4f), pt(20f, 20f), strokeWidth = stroke.width, cap = StrokeCap.Round)
            }
        }
        "lock" -> {
            drawRoundRect(
                color = color,
                topLeft = pt(5f, 11f),
                size = Size(sx(14f), sy(10f)),
                cornerRadius = CornerRadius(sx(2f), sy(2f)),
                style = stroke,
            )
            drawArc(
                color = color,
                startAngle = 180f,
                sweepAngle = 180f,
                useCenter = false,
                topLeft = pt(8f, 4f),
                size = Size(sx(8f), sy(8f)),
                style = stroke,
            )
            drawLine(color, pt(8f, 8f), pt(8f, 11f), strokeWidth = stroke.width, cap = StrokeCap.Round)
            drawLine(color, pt(16f, 8f), pt(16f, 11f), strokeWidth = stroke.width, cap = StrokeCap.Round)
        }
        "desktop" -> {
            drawRoundRect(
                color = color,
                topLeft = pt(3f, 4f),
                size = Size(sx(18f), sy(12f)),
                cornerRadius = CornerRadius(sx(2f), sy(2f)),
                style = stroke,
            )
            drawLine(color, pt(8f, 20f), pt(16f, 20f), strokeWidth = stroke.width, cap = StrokeCap.Round)
            drawLine(color, pt(12f, 16f), pt(12f, 20f), strokeWidth = stroke.width, cap = StrokeCap.Round)
        }
        "switch_window", "windows" -> {
            drawRoundRect(
                color = color,
                topLeft = pt(3f, 7f),
                size = Size(sx(13f), sy(12f)),
                cornerRadius = CornerRadius(sx(2f), sy(2f)),
                style = stroke,
            )
            scratchPath.rewind()
            scratchPath.moveTo(sx(8f), sy(7f))
            scratchPath.lineTo(sx(8f), sy(5f))
            scratchPath.lineTo(sx(21f), sy(5f))
            scratchPath.lineTo(sx(21f), sy(15f))
            scratchPath.lineTo(sx(16f), sy(15f))
            drawPath(scratchPath, color = color, style = stroke)
        }
        "screenshot", "camera" -> {
            drawRoundRect(
                color = color,
                topLeft = pt(3f, 7f),
                size = Size(sx(18f), sy(12f)),
                cornerRadius = CornerRadius(sx(2f), sy(2f)),
                style = stroke,
            )
            drawCircle(color = color, radius = sx(3.2f), center = pt(12f, 13f), style = stroke)
            drawLine(color, pt(9f, 4.5f), pt(15f, 4.5f), strokeWidth = stroke.width, cap = StrokeCap.Round)
        }
        "keyboard" -> {
            drawRoundRect(
                color = color,
                topLeft = pt(2f, 5f),
                size = Size(sx(20f), sy(14f)),
                cornerRadius = CornerRadius(sx(2f), sy(2f)),
                style = stroke,
            )
            drawLine(color, pt(8f, 15f), pt(16f, 15f), strokeWidth = stroke.width, cap = StrokeCap.Round)
            val r = sx(1f)
            drawCircle(color = color, radius = r, center = pt(6f, 10f))
            drawCircle(color = color, radius = r, center = pt(10f, 10f))
            drawCircle(color = color, radius = r, center = pt(14f, 10f))
            drawCircle(color = color, radius = r, center = pt(18f, 10f))
        }
        "globe" -> {
            drawCircle(color = color, radius = sx(9f), center = pt(12f, 12f), style = stroke)
            drawLine(color, pt(3f, 12f), pt(21f, 12f), strokeWidth = stroke.width, cap = StrokeCap.Round)
            drawOval(
                color = color,
                topLeft = pt(8f, 3f),
                size = Size(sx(8f), sy(18f)),
                style = stroke,
            )
        }
        "text" -> {
            drawLine(color, pt(4f, 6f), pt(20f, 6f), strokeWidth = stroke.width, cap = StrokeCap.Round)
            drawLine(color, pt(12f, 6f), pt(12f, 19f), strokeWidth = stroke.width, cap = StrokeCap.Round)
            drawLine(color, pt(9f, 19f), pt(15f, 19f), strokeWidth = stroke.width, cap = StrokeCap.Round)
        }
        "app", "rocket" -> {
            val cellSize = Size(sx(7f), sy(7f))
            val cr = CornerRadius(sx(1.5f), sy(1.5f))
            drawRoundRect(color = color, topLeft = pt(4f, 4f), size = cellSize, cornerRadius = cr, style = stroke)
            drawRoundRect(color = color, topLeft = pt(13f, 4f), size = cellSize, cornerRadius = cr, style = stroke)
            drawRoundRect(color = color, topLeft = pt(4f, 13f), size = cellSize, cornerRadius = cr, style = stroke)
            drawRoundRect(color = color, topLeft = pt(13f, 13f), size = cellSize, cornerRadius = cr, style = stroke)
        }
        "terminal" -> {
            scratchPath.rewind()
            scratchPath.moveTo(sx(4f), sy(7f))
            scratchPath.lineTo(sx(10f), sy(12f))
            scratchPath.lineTo(sx(4f), sy(17f))
            drawPath(scratchPath, color = color, style = stroke)
            drawLine(color, pt(12f, 17f), pt(20f, 17f), strokeWidth = stroke.width, cap = StrokeCap.Round)
        }
        "restart" -> {
            drawArc(
                color = color,
                startAngle = -60f,
                sweepAngle = 300f,
                useCenter = false,
                topLeft = pt(4f, 4f),
                size = Size(sx(16f), sy(16f)),
                style = stroke,
            )
            scratchPath.rewind()
            scratchPath.moveTo(sx(14.5f), sy(2.5f))
            scratchPath.lineTo(sx(16.5f), sy(5.2f))
            scratchPath.lineTo(sx(13.4f), sy(6.6f))
            drawPath(scratchPath, color = color, style = stroke)
        }
        // A switch, its knob filled on the right when on (#640).
        "toggle", "toggle_on" -> {
            drawRoundRect(
                color = color,
                topLeft = pt(2f, 7f),
                size = Size(sx(20f), sy(10f)),
                cornerRadius = CornerRadius(sx(5f), sy(5f)),
                style = stroke,
            )
            if (name == "toggle_on") {
                drawCircle(color = color, radius = sx(3f), center = pt(17f, 12f))
            } else {
                drawCircle(color = color, radius = sx(3f), center = pt(7f, 12f), style = stroke)
            }
        }
        "spark", "bolt" -> {
            scratchPath.rewind()
            scratchPath.moveTo(sx(13f), sy(2f))
            scratchPath.lineTo(sx(4f), sy(14f))
            scratchPath.lineTo(sx(11f), sy(14f))
            scratchPath.lineTo(sx(10f), sy(22f))
            scratchPath.lineTo(sx(20f), sy(10f))
            scratchPath.lineTo(sx(13f), sy(10f))
            scratchPath.close()
            drawPath(scratchPath, color = color, style = stroke)
        }
        "music" -> {
            scratchPath.rewind()
            scratchPath.moveTo(sx(9f), sy(18f))
            scratchPath.lineTo(sx(9f), sy(6f))
            scratchPath.lineTo(sx(19f), sy(4f))
            scratchPath.lineTo(sx(19f), sy(16f))
            drawPath(scratchPath, color = color, style = stroke)
            drawCircle(color = color, radius = sx(2.5f), center = pt(6.5f, 18f), style = stroke)
            drawCircle(color = color, radius = sx(2.5f), center = pt(16.5f, 16f), style = stroke)
        }
        "video" -> {
            drawRoundRect(
                color = color,
                topLeft = pt(3f, 6f),
                size = Size(sx(12f), sy(12f)),
                cornerRadius = CornerRadius(sx(2f), sy(2f)),
                style = stroke,
            )
            scratchPath.rewind()
            scratchPath.moveTo(sx(15f), sy(10f))
            scratchPath.lineTo(sx(21f), sy(7f))
            scratchPath.lineTo(sx(21f), sy(17f))
            scratchPath.lineTo(sx(15f), sy(14f))
            scratchPath.close()
            drawPath(scratchPath, color = color, style = stroke)
        }
        "folder" -> {
            scratchPath.rewind()
            scratchPath.moveTo(sx(3f), sy(6f))
            scratchPath.lineTo(sx(9f), sy(6f))
            scratchPath.lineTo(sx(11f), sy(8f))
            scratchPath.lineTo(sx(21f), sy(8f))
            scratchPath.lineTo(sx(21f), sy(19f))
            scratchPath.lineTo(sx(3f), sy(19f))
            scratchPath.close()
            drawPath(scratchPath, color = color, style = stroke)
        }
        "star" -> {
            scratchPath.rewind()
            scratchPath.moveTo(sx(12f), sy(3f))
            scratchPath.lineTo(sx(14.8f), sy(8.8f))
            scratchPath.lineTo(sx(21f), sy(9.7f))
            scratchPath.lineTo(sx(16.5f), sy(14.1f))
            scratchPath.lineTo(sx(17.6f), sy(20.3f))
            scratchPath.lineTo(sx(12f), sy(17.4f))
            scratchPath.lineTo(sx(6.4f), sy(20.3f))
            scratchPath.lineTo(sx(7.5f), sy(14.1f))
            scratchPath.lineTo(sx(3f), sy(9.7f))
            scratchPath.lineTo(sx(9.2f), sy(8.8f))
            scratchPath.close()
            drawPath(scratchPath, color = color, style = stroke)
        }
        "bell" -> {
            scratchPath.rewind()
            scratchPath.moveTo(sx(6f), sy(16f))
            scratchPath.lineTo(sx(6f), sy(10f))
            scratchPath.cubicTo(sx(6f), sy(6.5f), sx(18f), sy(6.5f), sx(18f), sy(10f))
            scratchPath.lineTo(sx(18f), sy(16f))
            scratchPath.lineTo(sx(4f), sy(16f))
            scratchPath.lineTo(sx(20f), sy(16f))
            drawPath(scratchPath, color = color, style = stroke)
            drawLine(color, pt(10f, 19.5f), pt(14f, 19.5f), strokeWidth = stroke.width, cap = StrokeCap.Round)
        }
        else -> {
            // "power" or fallback
            drawLine(color, pt(12f, 3f), pt(12f, 11f), strokeWidth = stroke.width, cap = StrokeCap.Round)
            drawArc(
                color = color,
                startAngle = -55f,
                sweepAngle = 290f,
                useCenter = false,
                topLeft = pt(5f, 5f),
                size = Size(sx(14f), sy(14f)),
                style = stroke,
            )
        }
    }
}

private fun DrawScope.drawSpeakerCone(
    color: Color,
    stroke: Stroke,
    scratchPath: Path,
    sx: (Float) -> Float,
    sy: (Float) -> Float,
) {
    scratchPath.rewind()
    scratchPath.moveTo(sx(11f), sy(5f))
    scratchPath.lineTo(sx(6f), sy(9f))
    scratchPath.lineTo(sx(3f), sy(9f))
    scratchPath.lineTo(sx(3f), sy(15f))
    scratchPath.lineTo(sx(6f), sy(15f))
    scratchPath.lineTo(sx(11f), sy(19f))
    scratchPath.close()
    drawPath(scratchPath, color = color, style = stroke)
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
    "Restart" -> R.string.deck_default_restart
    "Shut down" -> R.string.deck_default_shut_down
    "Macro" -> R.string.deck_default_macro
    else -> null
}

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
