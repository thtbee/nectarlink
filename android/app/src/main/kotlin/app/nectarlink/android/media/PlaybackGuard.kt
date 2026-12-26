// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.media

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat

/**
 * What a player on this phone owes the others while it plays: the phone's own music pauses
 * for it, and it stops ([onStop], on the main thread) when another app or a call takes the
 * sound, or when headphones are unplugged and it would go on aloud.
 */
internal class PlaybackGuard(context: Context, private val onStop: () -> Unit) {
    private val app = context.applicationContext
    private val audio = app.getSystemService(AudioManager::class.java)
    private var on = false
    private val unplugged = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (on && intent.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) onStop()
        }
    }
    private val focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
        .setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).build())
        .setOnAudioFocusChangeListener(::onFocus, Handler(Looper.getMainLooper()))
        .build()

    /** It plays. */
    fun begin() {
        if (on) return
        on = true
        ContextCompat.registerReceiver(
            app,
            unplugged,
            IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY),
            ContextCompat.RECEIVER_NOT_EXPORTED,
        )
        audio?.requestAudioFocus(focus)
    }

    /** It paused or ended. */
    fun end() {
        if (!on) return
        on = false
        runCatching { app.unregisterReceiver(unplugged) }
        audio?.abandonAudioFocusRequest(focus)
    }

    internal fun onFocus(change: Int) {
        // A short sound over it (AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK) only turns it down, by Android itself.
        val lost = change == AudioManager.AUDIOFOCUS_LOSS || change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT
        if (on && lost) onStop()
    }
}

/** A [PlaybackGuard] on for as long as [playing] is. */
@Composable
internal fun GuardPlayback(playing: Boolean, onStop: () -> Unit) {
    val context = LocalContext.current
    val stop by rememberUpdatedState(onStop)
    val guard = remember(context) { PlaybackGuard(context) { stop() } }
    DisposableEffect(guard, playing) {
        if (playing) guard.begin()
        onDispose { guard.end() }
    }
}
