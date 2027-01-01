// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.annotation.SuppressLint
import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.session.MediaController
import android.media.session.MediaSessionManager
import android.media.session.PlaybackState
import android.os.SystemClock
import android.telecom.TelecomManager
import android.util.Log
import app.nectarlink.android.calls.PhoneCalls
import app.nectarlink.android.notifications.NotificationListener
import app.nectarlink.android.ui.Preferences
import java.util.concurrent.atomic.AtomicInteger

/**
 * Pauses the phone's own media when its sound stops playing on a PC (#1445),
 * like unplugging headphones does, so music or video doesn't suddenly play
 * aloud from the phone's speaker when Phone sound turns off or the link drops.
 *
 * Uses [MediaSessionManager] active controllers first (the same notification
 * access used for media controls), falling back to claiming and immediately
 * releasing [AudioManager.AUDIOFOCUS_GAIN] when notification access isn't
 * available or an app plays sound without a media session. Never pauses calls,
 * remote cast sessions, NectarLink's own sessions, or silent sessions.
 */
object PhoneSoundPause {
    private const val TAG = "PhoneSoundPause"

    /** How recently [SoundCapture] must have heard sound to count as playing right now. */
    internal const val RECENT_SOUND_MS = 2_000L

    /**
     * How long [MirrorService] waits before putting the phone's speaker volume
     * back after pausing media, so the player finishes pausing while still muted.
     */
    internal const val RESTORE_VOLUME_DELAY_MS = 250L

    internal data class SessionInfo(
        val packageName: String,
        val playbackState: Int?,
        val actions: Long,
        val isRemote: Boolean,
    )

    internal enum class PauseCommand {
        PAUSE,
        STOP,
    }

    internal enum class PauseAction {
        /** Nothing to pause. */
        NONE,

        /** Pause the active local playing media session controllers. */
        PAUSE_SESSIONS,

        /** Claim and release permanent media focus so players without a session pause. */
        REQUEST_AUDIO_FOCUS,
    }

    /**
     * Coordinates one-shot pause-on-stop checks across capture and main threads (#1445).
     * While the first caller's pause IPC is still in flight, a concurrent caller
     * receives `true` so speaker unmute waits for [RESTORE_VOLUME_DELAY_MS] instead
     * of restoring volume before the pause command lands.
     */
    internal class EndPauseGate {
        private val state = AtomicInteger(IDLE)

        val shouldDelayUnmute: Boolean
            get() {
                val current = state.get()
                return current == RUNNING || current == PAUSED
            }

        fun runOnce(pause: () -> Boolean): Boolean {
            if (state.compareAndSet(IDLE, RUNNING)) {
                val paused = try {
                    pause()
                } catch (t: Throwable) {
                    state.set(NOT_PAUSED)
                    throw t
                }
                state.set(if (paused) PAUSED else NOT_PAUSED)
                return paused
            }
            return shouldDelayUnmute
        }

        /** The sound goes on after a pause for its wait ([CableReturn]): its next end pauses again. */
        fun playsAgain() = state.set(IDLE)

        private companion object {
            const val IDLE = 0
            const val RUNNING = 1
            const val PAUSED = 2
            const val NOT_PAUSED = 3
        }
    }

    /**
     * Called when a PC sound capture session ends (turned off on the PC or
     * phone, or the link dropped). Returns true if a pause was issued.
     */
    fun onSoundStopped(
        context: Context,
        hadActiveSound: Boolean,
        lastSoundAtMs: Long,
        replaced: Boolean,
        pcSpeakerPlaying: Boolean,
        nowMs: Long = SystemClock.elapsedRealtime(),
    ): Boolean {
        val app = context.applicationContext ?: context
        val enabled = Preferences.isPauseMediaOnPcSoundStopEnabled(app)
        if (!enabled || !hadActiveSound || replaced) return false
        val inCall = isInCall(app)
        if (inCall) return false

        val ownPackage = app.packageName
        val controllers = activeControllers(app)
        val playingControllers = controllers.orEmpty().filter { controller ->
            shouldPauseSession(controller.toSessionInfo(), ownPackage)
        }
        val audio = app.getSystemService(AudioManager::class.java)
        val recentCapturedSound = hadRecentSound(lastSoundAtMs, nowMs)
        val isMusicActive = runCatching { audio?.isMusicActive == true }.getOrDefault(false)

        val action = decide(
            enabled = true,
            hadActiveSound = true,
            replaced = false,
            inCall = false,
            hasSessionAccess = controllers != null,
            hasPlayingSession = playingControllers.isNotEmpty(),
            recentCapturedSound = recentCapturedSound,
            isMusicActive = isMusicActive,
            pcSpeakerPlaying = pcSpeakerPlaying,
        )

        return when (action) {
            PauseAction.NONE -> false
            PauseAction.PAUSE_SESSIONS -> {
                var pausedAny = false
                for (controller in playingControllers) {
                    val cmd = commandFor(controller.playbackState?.actions ?: 0L)
                    val ok = runCatching {
                        when (cmd) {
                            PauseCommand.PAUSE -> controller.transportControls.pause()
                            PauseCommand.STOP -> controller.transportControls.stop()
                        }
                    }.onFailure {
                        Log.w(TAG, "couldn't pause media session", it)
                    }.isSuccess
                    if (ok) pausedAny = true
                }
                if (pausedAny) {
                    true
                } else if (recentCapturedSound && audio != null) {
                    requestFocusToPause(audio)
                } else {
                    false
                }
            }
            PauseAction.REQUEST_AUDIO_FOCUS -> audio != null && requestFocusToPause(audio)
        }
    }

    internal fun decide(
        enabled: Boolean,
        hadActiveSound: Boolean,
        replaced: Boolean,
        inCall: Boolean,
        hasSessionAccess: Boolean,
        hasPlayingSession: Boolean,
        recentCapturedSound: Boolean,
        isMusicActive: Boolean,
        pcSpeakerPlaying: Boolean,
    ): PauseAction = when {
        !enabled || !hadActiveSound || replaced || inCall -> PauseAction.NONE
        hasSessionAccess && hasPlayingSession -> PauseAction.PAUSE_SESSIONS
        recentCapturedSound -> PauseAction.REQUEST_AUDIO_FOCUS
        !hasSessionAccess && isMusicActive && !pcSpeakerPlaying -> PauseAction.REQUEST_AUDIO_FOCUS
        else -> PauseAction.NONE
    }

    internal fun shouldPauseSession(session: SessionInfo, ownPackage: String): Boolean =
        session.packageName != ownPackage &&
            !session.isRemote &&
            isPlayingState(session.playbackState)

    internal fun isPlayingState(state: Int?): Boolean =
        state == PlaybackState.STATE_PLAYING || state == PlaybackState.STATE_BUFFERING

    internal fun commandFor(actions: Long): PauseCommand {
        val supportsPause = (actions and (PlaybackState.ACTION_PAUSE or PlaybackState.ACTION_PLAY_PAUSE)) != 0L
        val supportsStop = (actions and PlaybackState.ACTION_STOP) != 0L
        return if (actions != 0L && !supportsPause && supportsStop) PauseCommand.STOP else PauseCommand.PAUSE
    }

    internal fun hadRecentSound(lastSoundAtMs: Long, nowMs: Long): Boolean =
        lastSoundAtMs > 0L && nowMs - lastSoundAtMs in 0L..RECENT_SOUND_MS

    /** Whether [mode] is any telephony, ringtone, or VoIP call audio mode. */
    @SuppressLint("InlinedApi") // AudioManager.MODE_* constants inline to ints cleanly across API 26+.
    internal fun isCallAudioMode(mode: Int): Boolean = when (mode) {
        AudioManager.MODE_RINGTONE,
        AudioManager.MODE_IN_CALL,
        AudioManager.MODE_IN_COMMUNICATION,
        AudioManager.MODE_CALL_SCREENING,
        AudioManager.MODE_CALL_REDIRECT,
        AudioManager.MODE_COMMUNICATION_REDIRECT,
        -> true
        else -> false
    }

    @SuppressLint("MissingPermission")
    internal fun isInCall(context: Context): Boolean {
        val audio = context.getSystemService(AudioManager::class.java)
        if (audio != null && isCallAudioMode(audio.mode)) return true
        if (!PhoneCalls.canFollow(context)) return false
        return runCatching { context.getSystemService(TelecomManager::class.java)?.isInCall == true }
            .getOrDefault(false)
    }

    /**
     * Claims permanent [AudioManager.AUDIOFOCUS_GAIN] and immediately abandons
     * it. Using permanent gain (rather than transient) delivers permanent
     * `AUDIOFOCUS_LOSS` so media players pause and do not auto-resume when
     * focus is released.
     */
    internal fun requestFocusToPause(audio: AudioManager): Boolean {
        val request = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                    .build(),
            )
            .setOnAudioFocusChangeListener {}
            .build()
        val granted = runCatching {
            audio.requestAudioFocus(request) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED
        }.onFailure {
            Log.w(TAG, "couldn't request audio focus to pause media", it)
        }.getOrDefault(false)
        if (granted) {
            runCatching { audio.abandonAudioFocusRequest(request) }
        }
        return granted
    }

    private fun activeControllers(context: Context): List<MediaController>? {
        val manager = context.getSystemService(MediaSessionManager::class.java) ?: return null
        val component = NotificationListener.component(context)
        return runCatching { manager.getActiveSessions(component) }.getOrNull()
    }

    private fun MediaController.toSessionInfo(): SessionInfo = SessionInfo(
        packageName = packageName,
        playbackState = playbackState?.state,
        actions = playbackState?.actions ?: 0L,
        isRemote = playbackInfo?.playbackType == MediaController.PlaybackInfo.PLAYBACK_TYPE_REMOTE,
    )
}
