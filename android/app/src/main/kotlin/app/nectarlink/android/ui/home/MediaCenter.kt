// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.BitmapFactory
import android.media.AudioManager
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.collapse
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.expand
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.media.ACTION_STREAM_DEVICES_CHANGED
import app.nectarlink.android.media.ACTION_VOLUME_CHANGED
import app.nectarlink.android.media.EXTRA_VOLUME_STREAM_TYPE
import app.nectarlink.android.media.PcMedia
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.media.PhoneMedia
import app.nectarlink.core.DeckState
import app.nectarlink.core.MediaAction
import app.nectarlink.core.MediaPlayer
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

/**
 * One place for everything that plays (#536): every PC's players and this
 * phone's own, a page each to swipe through, with play and pause, the
 * previous and next track, the position, and the volume and output of
 * where it plays.
 */
internal sealed interface MediaEntry {
    val player: MediaPlayer
    val atElapsedMs: Long

    /** The pager's key, unique among the entries shown; commands use [player]'s id. */
    val key: String

    data class OnPc(val pc: PcMedia.Player, val deckState: DeckState?, override val key: String) : MediaEntry {
        override val player get() = pc.player
        override val atElapsedMs get() = pc.atElapsedMs
    }

    data class OnPhone(override val player: MediaPlayer, override val atElapsedMs: Long, override val key: String) : MediaEntry
}

/**
 * What the media center shows, playing players first, the phone's after a
 * PC's at the same. A 0.1.6 Windows PC gives every window of one player the
 * same id, and a repeated pager key crashes the app (#907, #918), so repeats
 * get #2, #3 on the key. Keys are given before sorting so each stays with
 * its player when play and pause reorder them.
 */
internal fun mediaEntries(
    pc: List<PcMedia.Player>,
    phone: PhoneMedia.Players,
    deckStates: Map<String, DeckState?>,
): List<MediaEntry> {
    val used = HashSet<String>()
    fun unique(base: String): String {
        var key = base
        var n = 1
        while (!used.add(key)) key = "$base#${++n}"
        return key
    }
    return (
        pc.map { MediaEntry.OnPc(it, deckStates[it.pc], unique("pc/${it.pc}/${it.player.id}")) } +
            phone.players.map { MediaEntry.OnPhone(it, phone.atElapsedMs, unique("phone/${it.id}")) }
        ).sortedByDescending { it.player.playing }
}

@Composable
internal fun NowPlayingCardContent(
    size: CardSize,
    entries: List<MediaEntry>,
    pcs: List<PcSound>,
    soundOnPcId: String?,
    soundOnPcName: String?,
    onPcCommand: (pc: String, player: String, action: MediaAction, position: ULong?) -> Unit,
    onPhoneCommand: (player: String, action: MediaAction, position: ULong?) -> Unit,
    onSetPcAudio: (pc: String, volume: Int?, muted: Boolean?) -> Unit,
    onPickPcOutput: (pc: String, output: String) -> Unit,
    onPhoneSoundOnPc: (pc: String) -> Unit,
    onStopSound: () -> Unit,
    modifier: Modifier = Modifier,
) {
    if (entries.isEmpty()) {
        Text(
            text = stringResource(R.string.home_now_playing_idle),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = modifier.fillMaxWidth().padding(vertical = 4.dp),
        )
        return
    }
    val pager = rememberPagerState(pageCount = { entries.size })
    Column(modifier = modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        HorizontalPager(state = pager, key = { entries[it].key }, pageSpacing = 12.dp) { page ->
            val entry = entries[page]
            MediaPage(
                entry = entry,
                size = size,
                pcs = pcs,
                soundOnPcId = soundOnPcId,
                soundOnPcName = soundOnPcName,
                onCommand = { action, position ->
                    when (entry) {
                        is MediaEntry.OnPc -> onPcCommand(entry.pc.pc, entry.player.id, action, position)
                        is MediaEntry.OnPhone -> onPhoneCommand(entry.player.id, action, position)
                    }
                },
                onSetPcAudio = onSetPcAudio,
                onPickPcOutput = onPickPcOutput,
                onPhoneSoundOnPc = onPhoneSoundOnPc,
                onStopSound = onStopSound,
            )
        }
        if (entries.size > 1) {
            val pageText = stringResource(R.string.media_center_page, pager.currentPage + 1, entries.size)
            Row(
                horizontalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterHorizontally),
                modifier = Modifier.fillMaxWidth().semantics { contentDescription = pageText },
            ) {
                repeat(entries.size) { i ->
                    Box(
                        Modifier
                            .size(if (i == pager.currentPage) 8.dp else 6.dp)
                            .clip(CircleShape)
                            .background(
                                if (i == pager.currentPage) {
                                    MaterialTheme.colorScheme.primary
                                } else {
                                    MaterialTheme.colorScheme.outlineVariant
                                },
                            ),
                    )
                }
            }
        }
    }
}

@Composable
internal fun MediaCenterCard(
    entries: List<MediaEntry>,
    pcs: List<PcSound>,
    soundOnPcId: String?,
    soundOnPcName: String?,
    onPcCommand: (pc: String, player: String, action: MediaAction, position: ULong?) -> Unit,
    onPhoneCommand: (player: String, action: MediaAction, position: ULong?) -> Unit,
    onSetPcAudio: (pc: String, volume: Int?, muted: Boolean?) -> Unit,
    onPickPcOutput: (pc: String, output: String) -> Unit,
    onPhoneSoundOnPc: (pc: String) -> Unit,
    onStopSound: () -> Unit,
    modifier: Modifier = Modifier,
) {
    if (entries.isEmpty()) return
    var expanded by rememberSaveable { mutableStateOf(true) }
    val title = stringResource(R.string.media_center_title)
    val pager = rememberPagerState(pageCount = { entries.size })
    Surface(
        shape = MaterialTheme.shapes.extraLarge,
        color = MaterialTheme.colorScheme.surfaceContainer,
        modifier = modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(bottom = if (expanded) 14.dp else 0.dp)) {
            Row(
                Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    title,
                    style = MaterialTheme.typography.titleMedium,
                    modifier = Modifier.weight(1f),
                )
                if (expanded && entries.size > 1) {
                    val pageText = stringResource(R.string.media_center_page, pager.currentPage + 1, entries.size)
                    Row(
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                        modifier = Modifier.semantics { contentDescription = pageText },
                    ) {
                        repeat(entries.size) { i ->
                            Box(
                                Modifier
                                    .size(if (i == pager.currentPage) 8.dp else 6.dp)
                                    .clip(CircleShape)
                                    .background(
                                        if (i == pager.currentPage) {
                                            MaterialTheme.colorScheme.primary
                                        } else {
                                            MaterialTheme.colorScheme.outlineVariant
                                        },
                                    ),
                            )
                        }
                    }
                }
                IconButton(
                    onClick = { expanded = !expanded },
                    modifier = Modifier.semantics {
                        if (expanded) {
                            collapse {
                                expanded = false
                                true
                            }
                        } else {
                            expand {
                                expanded = true
                                true
                            }
                        }
                    },
                ) {
                    Icon(
                        painter = painterResource(NectarIcons.ExpandMore),
                        contentDescription = title,
                        modifier = Modifier.size(NectarIconSize.Xs).graphicsLayer {
                            rotationZ = if (expanded) 0f else -90f
                        },
                    )
                }
            }
            if (expanded) {
                HorizontalPager(state = pager, key = { entries[it].key }, pageSpacing = 12.dp) { page ->
                    val entry = entries[page]
                    MediaPage(
                        entry = entry,
                        pcs = pcs,
                        soundOnPcId = soundOnPcId,
                        soundOnPcName = soundOnPcName,
                        onCommand = { action, position ->
                            when (entry) {
                                is MediaEntry.OnPc -> onPcCommand(entry.pc.pc, entry.player.id, action, position)
                                is MediaEntry.OnPhone -> onPhoneCommand(entry.player.id, action, position)
                            }
                        },
                        onSetPcAudio = onSetPcAudio,
                        onPickPcOutput = onPickPcOutput,
                        onPhoneSoundOnPc = onPhoneSoundOnPc,
                        onStopSound = onStopSound,
                        modifier = Modifier.padding(horizontal = 16.dp),
                    )
                }
            }
        }
    }
}

@Composable
private fun MediaPage(
    entry: MediaEntry,
    pcs: List<PcSound>,
    soundOnPcId: String?,
    soundOnPcName: String?,
    onCommand: (MediaAction, ULong?) -> Unit,
    onSetPcAudio: (pc: String, volume: Int?, muted: Boolean?) -> Unit,
    onPickPcOutput: (pc: String, output: String) -> Unit,
    onPhoneSoundOnPc: (pc: String) -> Unit,
    onStopSound: () -> Unit,
    modifier: Modifier = Modifier,
    size: CardSize = CardSize.M,
) {
    val player = entry.player
    val artwork: ImageBitmap? = when (entry) {
        is MediaEntry.OnPc -> remember(entry.pc.artwork) { entry.pc.artwork?.asImageBitmap() }
        is MediaEntry.OnPhone -> {
            val decoded by produceState<ImageBitmap?>(initialValue = null, player.artKey, player.art != null) {
                val bytes = player.art
                value = if (bytes == null) {
                    null
                } else {
                    withContext(Dispatchers.Default) {
                        runCatching { BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap() }.getOrNull()
                    }
                }
            }
            decoded
        }
    }
    val where = when (entry) {
        is MediaEntry.OnPc -> entry.pc.pcName
        is MediaEntry.OnPhone -> stringResource(R.string.media_center_on_phone)
    }
    if (size == CardSize.S) {
        Row(
            modifier = modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Box(
                Modifier
                    .size(44.dp)
                    .clip(RoundedCornerShape(10.dp))
                    .background(MaterialTheme.colorScheme.surfaceContainerHighest),
                contentAlignment = Alignment.Center,
            ) {
                if (artwork != null) {
                    Image(
                        artwork,
                        contentDescription = null,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.size(44.dp),
                    )
                } else {
                    Icon(
                        painterResource(NectarIcons.Music),
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.size(NectarIconSize.Md),
                    )
                }
            }
            Column(Modifier.weight(1f)) {
                Text(
                    player.title ?: player.app,
                    style = MaterialTheme.typography.titleSmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                val sub = listOfNotNull(player.artist?.takeIf { it.isNotBlank() }, stringResource(R.string.media_on, player.app, where))
                    .joinToString(" · ")
                Text(
                    sub,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            val playing = player.playing
            FilledTonalIconButton(
                onClick = { onCommand(if (playing) MediaAction.PAUSE else MediaAction.PLAY, null) },
                enabled = (if (playing) MediaAction.PAUSE else MediaAction.PLAY) in player.actions,
                modifier = Modifier.size(44.dp),
            ) {
                Icon(
                    painterResource(NectarIcons.forPlayback(playing)),
                    stringResource(if (playing) R.string.media_pause else R.string.media_play),
                )
            }
            IconButton(
                onClick = { onCommand(MediaAction.NEXT, null) },
                enabled = MediaAction.NEXT in player.actions,
                modifier = Modifier.size(36.dp),
            ) {
                Icon(painterResource(NectarIcons.SkipNext), stringResource(R.string.media_next))
            }
        }
        return
    }
    Column(modifier, verticalArrangement = Arrangement.spacedBy(10.dp)) {
        if (size == CardSize.L) {
            Box(
                Modifier
                    .fillMaxWidth()
                    .padding(top = 2.dp),
                contentAlignment = Alignment.Center,
            ) {
                Box(
                    Modifier
                        .size(144.dp)
                        .clip(RoundedCornerShape(20.dp))
                        .background(MaterialTheme.colorScheme.surfaceContainerHighest),
                    contentAlignment = Alignment.Center,
                ) {
                    if (artwork != null) {
                        Image(
                            artwork,
                            contentDescription = null,
                            contentScale = ContentScale.Crop,
                            modifier = Modifier.size(144.dp),
                        )
                    } else {
                        Icon(
                            painterResource(NectarIcons.Music),
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.size(44.dp),
                        )
                    }
                }
            }
            Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
                Text(
                    player.title ?: player.app,
                    style = MaterialTheme.typography.titleMedium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                player.artist?.let {
                    Text(
                        it,
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Text(
                    stringResource(R.string.media_on, player.app, where),
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.primary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        } else {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Box(
                    Modifier
                        .size(64.dp)
                        .clip(RoundedCornerShape(14.dp))
                        .background(MaterialTheme.colorScheme.surfaceContainerHighest),
                    contentAlignment = Alignment.Center,
                ) {
                    if (artwork != null) {
                        Image(
                            artwork,
                            contentDescription = null,
                            contentScale = ContentScale.Crop,
                            modifier = Modifier.size(64.dp),
                        )
                    } else {
                        Icon(
                            painterResource(NectarIcons.Music),
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                Column(Modifier.weight(1f)) {
                    Text(player.title ?: player.app, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    player.artist?.let {
                        Text(
                            it,
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    Text(
                        stringResource(R.string.media_on, player.app, where),
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.primary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
        Position(player, entry.atElapsedMs, onSeek = { onCommand(MediaAction.SEEK, it.toULong()) })
        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.Center,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(
                onClick = { onCommand(MediaAction.PREVIOUS, null) },
                enabled = MediaAction.PREVIOUS in player.actions,
            ) {
                Icon(painterResource(NectarIcons.SkipPrevious), stringResource(R.string.media_previous))
            }
            val playing = player.playing
            FilledTonalIconButton(
                onClick = { onCommand(if (playing) MediaAction.PAUSE else MediaAction.PLAY, null) },
                enabled = (if (playing) MediaAction.PAUSE else MediaAction.PLAY) in player.actions,
                modifier = Modifier.size(52.dp),
            ) {
                Icon(
                    painterResource(NectarIcons.forPlayback(playing)),
                    stringResource(if (playing) R.string.media_pause else R.string.media_play),
                )
            }
            IconButton(
                onClick = { onCommand(MediaAction.NEXT, null) },
                enabled = MediaAction.NEXT in player.actions,
            ) {
                Icon(painterResource(NectarIcons.SkipNext), stringResource(R.string.media_next))
            }
        }
        when (entry) {
            is MediaEntry.OnPc -> PcVolume(entry, onSetPcAudio, onPickPcOutput)
            is MediaEntry.OnPhone -> PhoneVolume(
                appPackage = playerPackage(entry.player.id),
                pcs = pcs,
                soundOnPcId = soundOnPcId,
                soundOnPcName = soundOnPcName,
                onPhoneSoundOnPc = onPhoneSoundOnPc,
                onStopSound = onStopSound,
            )
        }
    }
}

/** Where it is in the track, moving while it plays, and a seek bar where the player takes it. */
@Composable
private fun Position(player: MediaPlayer, atElapsedMs: Long, onSeek: (Long) -> Unit) {
    val duration = player.duration?.toLong()?.takeIf { it > 0 } ?: return
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var now by remember { mutableLongStateOf(SystemClock.elapsedRealtime()) }
    LaunchedEffect(player.playing, atElapsedMs, lifecycle) {
        now = SystemClock.elapsedRealtime()
        if (!player.playing) return@LaunchedEffect
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (player.playing) {
                now = SystemClock.elapsedRealtime()
                delay(500)
            }
        }
    }
    val base = player.position?.toLong() ?: 0L
    val position = (base + if (player.playing) (now - atElapsedMs).coerceAtLeast(0) else 0).coerceIn(0, duration)
    var dragging by remember { mutableStateOf<Float?>(null) }
    val label = stringResource(R.string.media_seek)
    Column {
        Slider(
            value = dragging ?: (position.toFloat() / duration),
            onValueChange = { dragging = it },
            onValueChangeFinished = {
                dragging?.let { onSeek((it * duration).toLong()) }
                dragging = null
            },
            enabled = MediaAction.SEEK in player.actions,
            modifier = Modifier.fillMaxWidth().semantics { contentDescription = label },
        )
        Row(Modifier.fillMaxWidth()) {
            Text(
                clock(dragging?.let { (it * duration).toLong() } ?: position),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.weight(1f),
            )
            Text(clock(duration), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

private fun clock(ms: Long): String {
    val s = ms / 1000
    return if (s >= 3600) "%d:%02d:%02d".format(s / 3600, s % 3600 / 60, s % 60) else "%d:%02d".format(s / 60, s % 60)
}

/** The PC's volume and where it plays (#838). */
@Composable
private fun PcVolume(
    entry: MediaEntry.OnPc,
    onSetPcAudio: (pc: String, volume: Int?, muted: Boolean?) -> Unit,
    onPickPcOutput: (pc: String, output: String) -> Unit,
) {
    val state = entry.deckState ?: return
    var dragging by remember { mutableStateOf<Float?>(null) }
    var showWhere by remember { mutableStateOf(false) }
    val label = stringResource(R.string.pc_audio_volume)
    Slider(
        value = dragging ?: state.volume.toFloat(),
        onValueChange = { dragging = it },
        onValueChangeFinished = {
            dragging?.let { onSetPcAudio(entry.pc.pc, it.toInt(), null) }
            dragging = null
        },
        valueRange = 0f..100f,
        modifier = Modifier.fillMaxWidth().semantics { contentDescription = label },
    )
    val thisPhoneInline = stringResource(R.string.media_center_on_phone)
    val playsOn = pcPlaysOnName(state, entry.pc.pcName, thisPhoneInline)
    PlaysOnRow(where = playsOn, onClick = { showWhere = true })
    if (showWhere) {
        val targets = pcTargets(
            deck = state,
            thisPhoneTitle = stringResource(R.string.media_where_this_phone),
            thisPhoneSubtitle = stringResource(R.string.media_where_stream_pc_here, entry.pc.pcName),
        )
        WhereItPlaysSheet(
            targets = targets,
            note = stringResource(R.string.media_where_note_pc, entry.pc.pcName),
            onSelect = { target ->
                pcTargetActions(state, target).forEach { action ->
                    when (action) {
                        PcOutputAction.StopPhoneSpeaker -> onSetPcAudio(entry.pc.pc, 200, null)
                        PcOutputAction.StartPhoneSpeaker -> onSetPcAudio(entry.pc.pc, 201, null)
                        is PcOutputAction.SetOutput -> onPickPcOutput(entry.pc.pc, action.outputId)
                    }
                }
            },
            onDismiss = { showWhere = false },
        )
    }
}

/** This phone's media volume and where it plays (#838). */
@Composable
private fun PhoneVolume(
    appPackage: String,
    pcs: List<PcSound>,
    soundOnPcId: String?,
    soundOnPcName: String?,
    onPhoneSoundOnPc: (pc: String) -> Unit,
    onStopSound: () -> Unit,
) {
    val context = LocalContext.current
    val resources = LocalResources.current
    val audio = remember(context) { context.getSystemService(AudioManager::class.java) }
    val max = remember(audio) { audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC).coerceAtLeast(1) }
    var volume by remember(audio) { mutableFloatStateOf(audio.getStreamVolume(AudioManager.STREAM_MUSIC).toFloat()) }
    // Picks up the volume keys and other apps without polling.
    DisposableEffect(context, audio) {
        volume = audio.getStreamVolume(AudioManager.STREAM_MUSIC).toFloat()
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(ctx: Context, intent: Intent) {
                val stream = intent.getIntExtra(EXTRA_VOLUME_STREAM_TYPE, -1)
                if (isMusicVolumeOrDeviceChange(intent.action, stream)) {
                    volume = audio.getStreamVolume(AudioManager.STREAM_MUSIC).toFloat()
                }
            }
        }
        val filter = IntentFilter().apply {
            addAction(ACTION_VOLUME_CHANGED)
            addAction(ACTION_STREAM_DEVICES_CHANGED)
        }
        val registered = runCatching {
            ContextCompat.registerReceiver(
                context,
                receiver,
                filter,
                ContextCompat.RECEIVER_NOT_EXPORTED,
            )
        }.isSuccess
        onDispose {
            if (registered) runCatching { context.unregisterReceiver(receiver) }
        }
    }
    val label = stringResource(R.string.media_center_phone_volume)
    Slider(
        value = volume,
        onValueChange = {
            volume = it
            runCatching { audio.setStreamVolume(AudioManager.STREAM_MUSIC, it.toInt(), 0) }
        },
        valueRange = 0f..max.toFloat(),
        steps = (max - 1).coerceAtLeast(0),
        modifier = Modifier.fillMaxWidth().semantics { contentDescription = label },
    )
    val canPick = canPickOutput()
    var showWhere by remember { mutableStateOf(false) }
    var pendingPcId by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(soundOnPcId, showWhere) {
        if (!showWhere || (pendingPcId != null && soundOnPcId == pendingPcId)) {
            pendingPcId = null
        }
    }
    LaunchedEffect(pendingPcId) {
        if (pendingPcId != null) {
            delay(20_000)
            pendingPcId = null
        }
    }
    if (canShowPhoneWhereItPlays(pcs, soundOnPcId, canPick)) {
        val thisPhoneInline = stringResource(R.string.media_center_on_phone)
        val playsOn = phonePlaysOnName(pcs, soundOnPcId, soundOnPcName, thisPhoneInline)
        PlaysOnRow(where = playsOn, onClick = { showWhere = true })
    }
    if (showWhere) {
        val targets = phoneTargets(
            pcs = pcs,
            soundOnPc = soundOnPcId,
            canPickOutput = canPick,
            pendingPcId = pendingPcId,
            thisPhoneTitle = stringResource(R.string.media_where_this_phone),
            thisPhoneSubtitle = stringResource(R.string.media_where_phone_speaker),
            otherOutputsTitle = stringResource(R.string.media_where_other_outputs),
            pcSubtitle = stringResource(R.string.media_where_phone_on_pc),
            waitingSubtitle = { name -> resources.getString(R.string.media_where_waiting, name) },
            disabledSubtitle = { name -> resources.getString(R.string.phone_sound_on_pc_off, name) },
        )
        WhereItPlaysSheet(
            targets = targets,
            note = stringResource(R.string.media_where_note_phone),
            onSelect = { target ->
                phoneTargetActions(soundOnPcId, target).forEach { action ->
                    when (action) {
                        PhoneOutputAction.StopPhoneSound -> {
                            pendingPcId = null
                            onStopSound()
                        }
                        is PhoneOutputAction.StartPhoneSoundOnPc -> {
                            pendingPcId = action.pcId
                            onPhoneSoundOnPc(action.pcId)
                        }
                        PhoneOutputAction.OpenAndroidOutputPicker -> {
                            pendingPcId = null
                            showWhere = false
                            pickOutput(context, appPackage)
                        }
                    }
                }
            },
            onDismiss = { showWhere = false },
        )
    }
}

private fun canPickOutput(): Boolean = Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q

/** The package of a phone player, from its ID (the package, with "#2" and so on for a second session). */
internal fun playerPackage(playerId: String): String = playerId.substringBefore('#')

/**
 * Android's own output switcher for [appPackage], the app that plays. Not
 * MediaRouter2's showSystemOutputSwitcher: that one is for NectarLink's own
 * sound, so picking a device there moved nothing and its slider did nothing.
 * Settings' media output panel takes the package; the volume panel, which has
 * the switcher too, is the fallback.
 */
internal fun pickOutput(context: Context, appPackage: String) {
    val output = Intent(ACTION_MEDIA_OUTPUT)
        .putExtra(EXTRA_PANEL_PACKAGE, appPackage)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    if (runCatching { context.startActivity(output) }.isSuccess) return
    runCatching {
        context.startActivity(Intent(Settings.Panel.ACTION_VOLUME).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }
}

/** Settings' media output panel (Settings.Panel.ACTION_MEDIA_OUTPUT, hidden) and its package extra. */
private const val ACTION_MEDIA_OUTPUT = "com.android.settings.panel.action.MEDIA_OUTPUT"
private const val EXTRA_PANEL_PACKAGE = "com.android.settings.panel.extra.PACKAGE_NAME"

internal fun isMusicVolumeOrDeviceChange(action: String?, streamType: Int): Boolean =
    (action == ACTION_VOLUME_CHANGED || action == ACTION_STREAM_DEVICES_CHANGED) &&
        (streamType == -1 || streamType == AudioManager.STREAM_MUSIC)
