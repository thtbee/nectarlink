// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.audio

import android.Manifest
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.os.Handler
import android.os.Looper
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import app.nectarlink.android.R
import app.nectarlink.android.media.PcMedia
import app.nectarlink.android.mirror.PhoneQuiet
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Unplugging headphones mutes the PC's sound on this phone: what played for one pair of ears
 * would go on aloud. It stays muted, also over a pause on the PC, until the user taps Play
 * aloud, headphones are back, or the user starts the sound anew: Phone as speaker, a player, or
 * the PC's screen with its sound. A stream that restarts by itself stays muted.
 */
internal object PcSoundMute {
    private const val TAG = "pc_sound_muted"
    private const val NOTIFICATION_ID = 1

    /** How long Android takes to route the sound after an output came or went. */
    private const val ROUTES_MS = 1_000L

    private val _muted = MutableStateFlow(false)

    /** Whether the PC's sound is held back since headphones were unplugged. */
    val muted: StateFlow<Boolean> = _muted.asStateFlow()

    private val main by lazy { Handler(Looper.getMainLooper()) }
    private var unplugged: BroadcastReceiver? = null
    private var outputs: AudioDeviceCallback? = null

    /** The PC's sound plays here, or stopped. */
    @Synchronized
    fun onPlaying(context: Context, playing: Boolean) {
        val app = context.applicationContext
        if (playing && unplugged == null) {
            val receiver = object : BroadcastReceiver() {
                override fun onReceive(context: Context, intent: Intent) {
                    if (intent.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) mute(app)
                }
            }
            unplugged = receiver
            ContextCompat.registerReceiver(
                app,
                receiver,
                IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY),
                ContextCompat.RECEIVER_NOT_EXPORTED,
            )
            // Swiped away meanwhile, or paused: say again why it's silent.
            if (_muted.value) tell(app)
        } else if (!playing) {
            unplugged?.let { runCatching { app.unregisterReceiver(it) } }
            unplugged = null
        }
    }

    @Synchronized
    private fun mute(app: Context) {
        if (_muted.value) return
        _muted.value = true
        tell(app)
        val audio = app.getSystemService(AudioManager::class.java) ?: return
        // Private again once headphones, or anything else but the phone's own speaker, are back.
        val look = Runnable { if (_muted.value && PhoneQuiet.hasExternalOutput(audio)) unmute(app) }
        val callback = object : AudioDeviceCallback() {
            override fun onAudioDevicesAdded(added: Array<out AudioDeviceInfo>) {
                main.removeCallbacks(look)
                main.postDelayed(look, ROUTES_MS)
            }
        }
        outputs = callback
        audio.registerAudioDeviceCallback(callback, main)
    }

    @Synchronized
    fun unmute(context: Context) {
        if (!_muted.value) return
        val app = context.applicationContext
        _muted.value = false
        outputs?.let { app.getSystemService(AudioManager::class.java)?.unregisterAudioDeviceCallback(it) }
        outputs = null
        runCatching { NotificationManagerCompat.from(app).cancel(TAG, NOTIFICATION_ID) }
    }

    private fun tell(app: Context) {
        if (ContextCompat.checkSelfPermission(app, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return
        }
        val aloud = PendingIntent.getBroadcast(
            app,
            0,
            Intent(app, PcSoundAloudReceiver::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        PcMedia.createChannel(app)
        val notification = NotificationCompat.Builder(app, PcMedia.CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(app.getString(R.string.pc_sound_muted_title))
            .setContentText(app.getString(R.string.pc_sound_muted_text))
            .setContentIntent(aloud)
            .addAction(0, app.getString(R.string.pc_sound_play_aloud), aloud)
            .setAutoCancel(true)
            .build()
        runCatching { NotificationManagerCompat.from(app).notify(TAG, NOTIFICATION_ID, notification) }
    }
}

/** Play aloud, in the notification that says the PC's sound is muted. */
class PcSoundAloudReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) = PcSoundMute.unmute(context)
}
