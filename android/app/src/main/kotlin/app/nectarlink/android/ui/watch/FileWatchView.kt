// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.watch

import android.media.AudioAttributes
import android.media.MediaPlayer
import android.util.Log
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import app.nectarlink.android.R
import app.nectarlink.android.media.GuardPlayback
import app.nectarlink.android.media.PcFileSource
import app.nectarlink.core.WatchFileOffer
import kotlin.concurrent.thread

/** A video file playing on the phone (Play on phone): whether it plays, and play or pause. */
@Stable
class LocalPlayback {
    var playing by mutableStateOf(false)
        internal set

    /** Whether the video is upright; null until it's known. */
    var portrait by mutableStateOf<Boolean?>(null)
        internal set

    internal var player: MediaPlayer? = null

    /** Where to go on from when the picture comes back (after the app was in the background). */
    internal var resumeAtMs: Long? = null

    /** Whether the PC's player was paused for this already. */
    internal var tookOver = false

    /** Paused by the user or for another sound, so it stays paused when the picture comes back. */
    internal var paused = false
        private set

    fun toggle() {
        val player = player ?: return
        val plays = runCatching { player.isPlaying }.getOrDefault(false)
        runCatching { if (plays) player.pause() else player.start() }
        paused = plays
        playing = runCatching { player.isPlaying }.getOrDefault(false)
    }

    fun pause() {
        if (playing) toggle()
    }

    /** As [toggle] on a playing video, without Android's player. */
    internal fun markPausedForTest() {
        paused = true
    }

    /** The player is ready: it goes on from [atMs], or shows that place and waits when it was [paused]. */
    internal fun begin(atMs: Long, seek: (Long) -> Unit, start: () -> Unit) {
        // Seeking draws the picture there, also at the very start.
        if (atMs > 0 || paused) seek(atMs)
        if (!paused) start()
        playing = !paused
    }

    /** Where it is, in milliseconds. */
    fun positionMs(): Long =
        player?.let { runCatching { it.currentPosition.toLong() }.getOrNull() } ?: resumeAtMs ?: 0

    /** How long it is, in milliseconds (0 until it's known). */
    fun durationMs(): Long =
        player?.let { runCatching { it.duration.toLong() }.getOrNull() }?.takeIf { it > 0 } ?: 0

    fun seekTo(positionMs: Long) {
        val player = player ?: return
        runCatching { player.seekTo(positionMs, MediaPlayer.SEEK_CLOSEST) }
    }
}

/**
 * Tracks a single [MediaPlayer] bound to one [Surface] so [detachSurface] can
 * synchronously detach the surface in [SurfaceHolder.Callback.surfaceDestroyed]
 * (including while preparing), while [dispose] performs source-first, single release.
 */
internal class WatchPlayerSession(
    private val surface: Any,
    private val readPositionMs: () -> Long?,
    private val pausePlayer: () -> Unit,
    private val clearSurface: () -> Unit,
    private val closeSource: () -> Unit,
    private val stopPlayer: () -> Unit,
    private val releasePlayer: () -> Unit,
    private val onDetachPrepared: (Long?) -> Unit,
    /** Runs the player's stop and release, which wait for its own threads: never on the main one. */
    private val inBackground: (() -> Unit) -> Unit = { it() },
) {
    var prepared: Boolean = false
        private set
    var detached: Boolean = false
        private set
    private var disposed: Boolean = false

    fun markPrepared(): Boolean {
        if (detached || disposed) return false
        prepared = true
        return true
    }

    fun detachSurface(destroyedSurface: Any?) {
        if (destroyedSurface != null && destroyedSurface !== surface) return
        if (detached) return
        detached = true
        if (prepared) {
            onDetachPrepared(readPositionMs())
            pausePlayer()
        }
        // Unblock any in-flight chunk read before detaching the surface so
        // surfaceDestroyed never stalls on a blocked network read.
        closeSource()
        clearSurface()
    }

    fun dispose() {
        if (disposed) return
        disposed = true
        if (!detached) {
            detached = true
            if (prepared) {
                onDetachPrepared(readPositionMs())
            }
            closeSource()
            clearSurface()
        } else {
            // Source close is idempotent; keep source-first release order explicit.
            closeSource()
        }
        val stop = prepared
        inBackground {
            if (stop) stopPlayer()
            releasePlayer()
        }
    }
}

private class WatchSessionSlot {
    var current: WatchPlayerSession? = null
}

/**
 * Plays [file], read from the PC with [read], full screen and letterboxed, from where the PC
 * had got to. [onStarted] runs once, when it first plays.
 */
@Composable
fun FileWatchView(
    file: WatchFileOffer,
    read: (offset: Long, length: Long) -> ByteArray,
    playback: LocalPlayback,
    onStarted: () -> Unit,
    onTap: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var surface by remember { mutableStateOf<Surface?>(null) }
    var surfaceGen by remember { mutableIntStateOf(0) }
    val activeSession = remember { WatchSessionSlot() }
    var videoSize by remember { mutableStateOf<IntSize?>(null) }
    var failed by remember { mutableStateOf(false) }
    val started by rememberUpdatedState(onStarted)
    val reader by rememberUpdatedState(read)

    // A player for as long as there is a picture to draw on.
    DisposableEffect(surface, surfaceGen) {
        val target = surface ?: return@DisposableEffect onDispose {}
        val source = PcFileSource(file.size.toLong()) { offset, length -> reader(offset, length) }
        val player = MediaPlayer()
        val session = WatchPlayerSession(
            surface = target,
            readPositionMs = { runCatching { player.currentPosition.toLong() }.getOrNull()?.takeIf { it > 0 } },
            pausePlayer = { runCatching { if (player.isPlaying) player.pause() } },
            clearSurface = { runCatching { player.setSurface(null) } },
            closeSource = { source.close() },
            stopPlayer = { runCatching { player.stop() } },
            releasePlayer = { runCatching { player.release() } },
            onDetachPrepared = { pos ->
                if (pos != null) playback.resumeAtMs = pos
                if (playback.player === player) playback.player = null
                playback.playing = false
            },
            inBackground = { release -> thread(name = "watch-release") { release() } },
        )
        activeSession.current = session
        player.setAudioAttributes(
            AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(AudioAttributes.CONTENT_TYPE_MOVIE)
                .build(),
        )
        player.setSurface(target)
        player.setOnVideoSizeChangedListener { _, width, height ->
            if (!session.detached && width > 0 && height > 0) {
                videoSize = IntSize(width, height)
                playback.portrait = height > width
            }
        }
        player.setOnErrorListener { _, what, extra ->
            if (session.detached) return@setOnErrorListener true
            Log.w(TAG, "can't play the PC's file: $what/$extra")
            failed = true
            playback.playing = false
            true
        }
        player.setOnCompletionListener {
            if (!session.detached) playback.playing = false
        }
        player.setOnPreparedListener { prepared ->
            if (!session.markPrepared()) return@setOnPreparedListener
            playback.player = prepared
            val at = playback.resumeAtMs ?: file.positionMs.toLong()
            playback.begin(at, { prepared.seekTo(it, MediaPlayer.SEEK_CLOSEST) }, { prepared.start() })
            if (!playback.tookOver) {
                playback.tookOver = true
                started()
            }
        }
        runCatching {
            player.setDataSource(source)
            player.prepareAsync()
        }.onFailure {
            if (!session.detached) {
                Log.w(TAG, "can't open the PC's file", it)
                failed = true
            }
        }
        onDispose {
            if (activeSession.current === session) {
                activeSession.current = null
            }
            playback.playing = false
            session.dispose()
        }
    }

    GuardPlayback(playback.playing) { playback.pause() }

    Box(modifier, contentAlignment = Alignment.Center) {
        val ratio = videoSize?.let { it.width.toFloat() / it.height }
        AndroidView(
            factory = { context ->
                SurfaceView(context).apply {
                    holder.addCallback(
                        object : SurfaceHolder.Callback {
                            override fun surfaceCreated(holder: SurfaceHolder) {
                                surface = holder.surface
                                surfaceGen++
                            }

                            override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {}

                            override fun surfaceDestroyed(holder: SurfaceHolder) {
                                activeSession.current?.detachSurface(holder.surface)
                                if (surface === holder.surface) {
                                    surface = null
                                }
                            }
                        },
                    )
                }
            },
            modifier = if (ratio != null) Modifier.aspectRatio(ratio) else Modifier.fillMaxSize(),
            // Awake while it plays; paused, finished or failed, the screen sleeps as usual.
            update = { view -> view.keepScreenOn = playback.playing },
        )
        // Taps over the picture show and hide the controls.
        Box(Modifier.fillMaxSize().pointerInput(Unit) { detectTapGestures { onTap() } })
        if (failed) {
            Text(
                text = stringResource(R.string.watch_file_failed),
                style = MaterialTheme.typography.bodyLarge,
                color = Color.White,
                textAlign = TextAlign.Center,
                modifier = Modifier.padding(24.dp),
            )
        }
    }
}

private const val TAG = "watch-file"
