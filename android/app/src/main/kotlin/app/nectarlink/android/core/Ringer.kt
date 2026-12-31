// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.app.NotificationManager
import android.content.Context
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.MediaPlayer
import android.media.Ringtone
import android.media.RingtoneManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.util.Log
import androidx.core.content.edit
import androidx.core.net.toUri
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Rings and vibrates for up to a minute, temporarily raising the alarm volume.
 * Restores the original volume once on stop, timeout or failure, or next launch
 * after a crash. Android's Do Not Disturb policy stays in charge. Plays the
 * sound picked in Settings, or the default alarm sound ([RingSound]). Where Android
 * mutes the app, the ringing notification's channel plays it instead ([SystemRing]).
 */
class Ringer(context: Context) {
    private val context = context.applicationContext
    private val main = Handler(Looper.getMainLooper())
    private var player: MediaPlayer? = null
    /** A picked sound Android plays for the app, when the app can't open it itself. */
    private var ringtone: Ringtone? = null
    private val timeout = Runnable { stopRingingNow() }
    /** The sounds still to try while ringing, when the one playing fails later. */
    private var fallback: RingSound.Fallback? = null
    private val checkRingtone = Runnable { checkRingtoneNow() }
    private val tracker = RingPolicy.OverrideTracker()

    /** Who makes the sound of a ring: this app, or Android with the notification on [channel]. */
    data class Source(val channel: String?)

    private val _source = MutableStateFlow<Source?>(null)

    /** Who makes the sound now, or null while nothing rings. */
    val source: StateFlow<Source?> = _source.asStateFlow()

    private val audio: AudioManager? get() = context.getSystemService(AudioManager::class.java)
    private val notifications: NotificationManager?
        get() = context.getSystemService(NotificationManager::class.java)

    init {
        restoreStaleOverride()
    }

    fun startRinging() {
        main.post { startRingingNow() }
    }

    fun stopRinging() {
        main.post { stopRingingNow() }
    }

    private fun startRingingNow() {
        main.removeCallbacks(timeout)
        if (player != null || ringtone != null || _source.value?.channel != null) {
            // Overlapping ring request: keep the original saved
            // volume and the player, just extend the bound.
            main.postDelayed(timeout, MAX_RING_MS)
            return
        }
        beginOverride()
        // Never both: once Android rings, it does until the end, also when the app opens meanwhile.
        val channel = audio?.takeIf { SystemRing.isMuted(it, AudioManager.STREAM_ALARM) }
            ?.let { SystemRing.channel(context, ringSound(context)) }
        _source.value = Source(channel)
        if (channel != null) {
            Log.i(TAG, "Android mutes the app in the background; the notification rings")
            startVibrating()
            main.postDelayed(timeout, MAX_RING_MS)
            return
        }
        val default = (
            RingtoneManager.getDefaultUri(RingtoneManager.TYPE_ALARM)
                ?: RingtoneManager.getDefaultUri(RingtoneManager.TYPE_RINGTONE)
            )?.toString()
        val systemCanLoop = Build.VERSION.SDK_INT >= Build.VERSION_CODES.P
        fallback = RingSound.Fallback(RingSound.attempts(ringSound(context), default, systemCanLoop))
        startNextSound()
        startVibrating()
        // Vibration must also stop on the bound when the audio player fails.
        main.postDelayed(timeout, MAX_RING_MS)
        if (player == null && ringtone == null) {
            // Nothing is sounding: never leave the volume raised.
            Log.w(TAG, "no alarm player could start; restoring the alarm volume")
            restoreOverride()
        }
    }

    private fun startVibrating() {
        runCatching { vibrator()?.vibrate(VibrationEffect.createWaveform(longArrayOf(0, 600, 400), 0)) }
    }

    /** Starts the next sound that will start; false when none is left. */
    private fun startNextSound(): Boolean =
        fallback?.startNext { if (it.throughSystem) startSystemRingtone(it.uri) else startPlayer(it.uri) } != null

    /** The sound that was playing stopped working: the next one plays, or the volume goes back. */
    private fun soundFailed() {
        if (!startNextSound()) {
            Log.w(TAG, "no alarm player could keep playing; restoring the alarm volume")
            restoreOverride()
        }
    }

    /**
     * Android's ringtone player plays in another process and says nothing
     * when it can't (a picked sound that's been deleted): if it isn't playing
     * by now, the next sound takes over.
     */
    private fun checkRingtoneNow() {
        val current = ringtone ?: return
        if (runCatching { current.isPlaying }.getOrDefault(false)) return
        Log.w(TAG, "ringtone player isn't playing; trying the next sound")
        runCatching { current.stop() }
        ringtone = null
        soundFailed()
    }

    /** Loops [uri] in the app's own player on the alarm stream. False when it can't. */
    private fun startPlayer(uri: String): Boolean {
        player = runCatching { MediaPlayer() }.getOrNull()?.let { candidate ->
            runCatching {
                candidate.apply {
                    setAudioAttributes(alarmAttributes())
                    setDataSource(context, uri.toUri())
                    isLooping = true
                    // Called on this (main) thread, for a file that breaks once playing.
                    setOnErrorListener { failed, what, extra ->
                        if (player === failed) {
                            Log.w(TAG, "alarm player failed while playing ($what, $extra)")
                            runCatching { failed.release() }
                            player = null
                            soundFailed()
                        }
                        true
                    }
                    prepare()
                    start()
                }
            }.onFailure {
                Log.w(TAG, "alarm player failed to start", it)
                runCatching { candidate.release() }
            }.getOrNull()
        }
        return player != null
    }

    /**
     * Loops [uri] through Android's ringtone player, which can play a
     * ringtone the app isn't allowed to open, on the alarm stream.
     */
    private fun startSystemRingtone(uri: String): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.P) return false
        ringtone = runCatching {
            RingtoneManager.getRingtone(context, uri.toUri())?.apply {
                audioAttributes = alarmAttributes()
                isLooping = true
                play()
            }
        }.onFailure { Log.w(TAG, "ringtone player failed to start", it) }.getOrNull()
        if (ringtone != null) main.postDelayed(checkRingtone, RINGTONE_CHECK_MS)
        return ringtone != null
    }

    private fun alarmAttributes(): AudioAttributes =
        AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_ALARM)
            .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
            .build()

    private fun stopRingingNow() {
        main.removeCallbacks(timeout)
        main.removeCallbacks(checkRingtone)
        fallback = null
        player?.let { current ->
            runCatching { current.stop() }
            runCatching { current.release() }
        }
        player = null
        ringtone?.let { current -> runCatching { current.stop() } }
        ringtone = null
        _source.value = null
        runCatching { vibrator()?.cancel() }
        restoreOverride()
    }

    /** Saves the original volume before raising it, including any unfinished restore. */
    private fun beginOverride() {
        val filter = runCatching { notifications?.currentInterruptionFilter }.getOrNull()
        if (filter == NotificationManager.INTERRUPTION_FILTER_NONE) {
            Log.w(TAG, "Do Not Disturb total silence suppresses alarm audio; ringing by vibration only")
        }
        val am = audio ?: return
        val current = runCatching { am.getStreamVolume(AudioManager.STREAM_ALARM) }.getOrNull() ?: return
        val original = readPersisted() ?: current
        if (tracker.begin(original) && !persistSaved(original)) {
            tracker.consumeRestore()
            Log.w(TAG, "can't persist the original alarm volume; not raising it")
            return
        }
        val max = runCatching { am.getStreamMaxVolume(AudioManager.STREAM_ALARM) }.getOrDefault(current)
        runCatching {
            am.setStreamVolume(AudioManager.STREAM_ALARM, if (max > 0) max else current.coerceAtLeast(0), 0)
        }.onFailure { Log.w(TAG, "can't raise the alarm volume", it) }
    }

    /** Restores the captured alarm volume, exactly once. */
    private fun restoreOverride() {
        val saved = tracker.consumeRestore() ?: return
        if (setAlarmVolume(saved)) {
            clearPersisted()
        }
        // If setting it failed, the persisted copy stays, so the next
        // launch's stale-override restore retries instead of losing it.
    }

    /** True only when an AudioManager exists and accepted [volume]. */
    private fun setAlarmVolume(volume: Int): Boolean {
        val am = audio ?: return false
        return runCatching { am.setStreamVolume(AudioManager.STREAM_ALARM, volume, 0) }
            .onFailure { Log.w(TAG, "can't restore the alarm volume", it) }
            .isSuccess
    }

    /**
     * If a previous process died while a ring had the volume raised,
     * its persisted saved volume is restored now and forgotten. This
     * never runs while this instance has an active override.
     */
    private fun restoreStaleOverride() {
        if (tracker.active) return
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        if (!prefs.contains(KEY_SAVED_ALARM_VOLUME)) return
        val saved = readPersisted()
        if (saved == null) {
            clearPersisted()
        } else if (setAlarmVolume(saved)) {
            clearPersisted()
        }
    }

    private fun readPersisted(): Int? =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getInt(KEY_SAVED_ALARM_VOLUME, -1)
            .takeIf { it >= 0 }

    /** Synchronous, so the saved volume is on disk before any raise. */
    private fun persistSaved(volume: Int): Boolean =
        runCatching {
            context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                .edit().putInt(KEY_SAVED_ALARM_VOLUME, volume).commit()
        }.getOrDefault(false)

    private fun clearPersisted() {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit().remove(KEY_SAVED_ALARM_VOLUME).apply()
    }

    private fun vibrator(): Vibrator? =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            context.getSystemService(VibratorManager::class.java)?.defaultVibrator
        } else {
            @Suppress("DEPRECATION")
            context.getSystemService(Vibrator::class.java)
        }

    companion object {
        private const val TAG = "Ringer"
        private const val MAX_RING_MS = 60_000L
        /** Long enough for Android's ringtone player to be playing a sound it can open. */
        private const val RINGTONE_CHECK_MS = 1_500L
        private const val PREFS = "ringer"
        private const val KEY_SAVED_ALARM_VOLUME = "saved_alarm_volume"
        private const val KEY_RING_SOUND = "ring_sound"

        /** The sound picked for ringing, or `null` for the default alarm sound. */
        fun ringSound(context: Context): String? =
            context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                .getString(KEY_RING_SOUND, null)

        fun setRingSound(context: Context, uri: String?) {
            context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit {
                if (uri == null) remove(KEY_RING_SOUND) else putString(KEY_RING_SOUND, uri)
            }
        }
    }
}
