// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioManager
import android.media.VolumeProvider
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Handler
import android.os.Looper
import android.util.Log
import androidx.core.content.ContextCompat
import androidx.core.content.edit
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.media.ACTION_VOLUME_CHANGED
import app.nectarlink.android.media.EXTRA_VOLUME_STREAM_TYPE
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlin.math.roundToInt

/**
 * The phone's volume keys while its sound plays on a PC on its own (#577).
 *
 * A remote-playback media session, the way a cast app does it: while it's the
 * active one, Android sends the volume keys and its volume panel to it, and
 * each step sets how loud the PC plays the phone's sound (`mirror.volume`).
 * The PC's slider moves it back ([fromPc]).
 *
 * Another app's session can take the keys back (one that starts playing after
 * this). When the phone's players are seen (notification access), a player
 * that starts or resumes makes this session take them back ([phonePlaying]).
 * Without that, they turn the phone's own media volume up from the 0 that
 * [PhoneQuiet] set: that counts as a step up on the PC, the phone goes quiet
 * again and this session takes the keys back.
 */
object PcSoundVolume {
    private const val TAG = "PcSoundVolume"
    private const val PREFS = "pc_sound_volume"
    /** Steps in the phone's volume panel, 5% each. */
    private const val STEPS = 20

    private const val EXTRA_VALUE = "android.media.EXTRA_VOLUME_STREAM_VALUE"

    data class Level(val pcId: String, val percent: Int)

    private val _level = MutableStateFlow<Level?>(null)
    val level = _level.asStateFlow()

    private val main = Handler(Looper.getMainLooper())
    private var session: MediaSession? = null
    private var provider: VolumeProvider? = null
    private var receiver: BroadcastReceiver? = null
    private var context: Context? = null
    /** The phone's players playing at the last [phonePlaying], kept while this is off too. */
    private var playingPlayers: Set<String> = emptySet()

    /** The phone's sound started playing on [pc]: its volume keys go there. */
    fun start(context: Context, pc: String) {
        val app = context.applicationContext
        main.post { startNow(app, pc) }
    }

    /** Its sound is back on the phone. */
    fun stop() {
        main.post { stopNow() }
    }

    /** [pc] set how loud it plays the phone's sound (its slider). */
    fun fromPc(context: Context, pc: String, level: Int) {
        val app = context.applicationContext
        main.post {
            val clamped = level.coerceIn(0, 100)
            prefs(app).edit { putInt(pc, clamped) }
            if (_level.value?.pcId == pc) showLevel(pc, clamped)
        }
    }

    /** How loud the PC [old] plays it is [new]'s, unless that one has its own. */
    fun move(context: Context, old: String, new: String) {
        val prefs = prefs(context)
        if (!prefs.contains(old)) return
        prefs.edit {
            if (!prefs.contains(new)) putInt(new, prefs.getInt(old, 100))
            remove(old)
        }
    }

    /** [pc] isn't paired any more. */
    fun forget(context: Context, pc: String) = prefs(context).edit { remove(pc) }

    /** The sound-sharing banner sets the same PC playback level as the cast controls. */
    fun setLevel(pc: String, level: Int) {
        main.post {
            if (_level.value?.pcId == pc) sendLevel(level)
        }
    }

    /**
     * The phone's players that are playing now (ids from [app.nectarlink.android.media.PhoneMedia]).
     * One that just started or resumed got the volume keys from Android, so
     * while the phone's sound plays on a PC they're taken back (#1043).
     */
    fun phonePlaying(players: Set<String>) {
        main.post {
            val started = startedPlaying(playingPlayers, players)
            playingPlayers = players
            if (started) session?.let { takeKeysBack(it) }
        }
    }

    private fun startNow(app: Context, pc: String) {
        stopNow()
        context = app
        val initialLevel = prefs(app).getInt(pc, 100).coerceIn(0, 100)
        val volume = object : VolumeProvider(VOLUME_CONTROL_ABSOLUTE, STEPS, toSteps(initialLevel)) {
            override fun onSetVolumeTo(volume: Int) {
                main.post { if (provider === this) set(volume) }
            }

            override fun onAdjustVolume(direction: Int) {
                main.post {
                    if (provider !== this) return@post
                    when (direction) {
                        AudioManager.ADJUST_RAISE, AudioManager.ADJUST_LOWER -> set(currentVolume + direction)
                        AudioManager.ADJUST_MUTE -> set(0)
                    }
                }
            }
        }
        provider = volume
        _level.value = Level(pc, initialLevel)
        session = runCatching {
            MediaSession(app, TAG).apply {
                setPlaybackToRemote(volume)
                playing(this)
                isActive = true
            }
        }.onFailure { Log.w(TAG, "no volume session", it) }.getOrNull()

        val keysWentLocal = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                if (intent.getIntExtra(EXTRA_VOLUME_STREAM_TYPE, -1) != AudioManager.STREAM_MUSIC) return
                if (intent.getIntExtra(EXTRA_VALUE, 0) <= 0 || !PhoneQuiet.quiet(context)) return
                PhoneQuiet.again(context)
                provider?.let { set(it.currentVolume + 1) }
                session?.let { takeKeysBack(it) }
            }
        }
        receiver = keysWentLocal
        ContextCompat.registerReceiver(app, keysWentLocal, IntentFilter(ACTION_VOLUME_CHANGED), ContextCompat.RECEIVER_NOT_EXPORTED)
    }

    private fun stopNow() {
        receiver?.let { r -> context?.let { runCatching { it.unregisterReceiver(r) } } }
        receiver = null
        session?.let { runCatching { it.release() } }
        session = null
        provider = null
        _level.value = null
        context = null
    }

    private fun set(steps: Int) {
        sendLevel(steps.coerceIn(0, STEPS) * 100 / STEPS)
    }

    private fun sendLevel(level: Int) {
        val pc = _level.value?.pcId ?: return
        val app = context ?: return
        val clamped = level.coerceIn(0, 100)
        showLevel(pc, clamped)
        prefs(app).edit { putInt(pc, clamped) }
        (app as NectarlinkApplication).core.mirrorVolume(pc, clamped)
    }

    private fun showLevel(pc: String, level: Int) {
        provider?.currentVolume = toSteps(level)
        _level.value = Level(pc, level)
    }

    private fun playing(session: MediaSession) {
        session.setPlaybackState(
            PlaybackState.Builder()
                .setState(PlaybackState.STATE_PLAYING, PlaybackState.PLAYBACK_POSITION_UNKNOWN, 1f)
                .build(),
        )
    }

    /** Playing again, so this is the most recent session and gets the keys. */
    private fun takeKeysBack(session: MediaSession) {
        session.setPlaybackState(
            PlaybackState.Builder()
                .setState(PlaybackState.STATE_PAUSED, PlaybackState.PLAYBACK_POSITION_UNKNOWN, 0f)
                .build(),
        )
        playing(session)
    }

    private fun toSteps(level: Int): Int = (level.coerceIn(0, 100) * STEPS / 100f).roundToInt()

    private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
}

/** Whether a player in [now] wasn't playing in [before] (outside the object, so JVM tests reach it). */
internal fun startedPlaying(before: Set<String>, now: Set<String>): Boolean = now.any { it !in before }
