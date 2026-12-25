// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.calls

import android.media.AudioAttributes
import android.media.AudioManager
import android.media.AudioPlaybackConfiguration
import android.os.Handler
import android.util.Log

/**
 * Tells when this phone's ringtone stopped while its call still rings: the user
 * pressed a volume key (or the power key, as some phones set it) to silence it.
 * Android says which players are playing and what for, with no permission
 * ([AudioManager.registerAudioPlaybackCallback]); the ringtone is the one playing
 * for [AudioAttributes.USAGE_NOTIFICATION_RINGTONE]. A phone set to vibrate or
 * silent plays none, so there's nothing to tell there; the calling companion
 * ([CallCompanion.onSilenceRinger]) still hears that from Telecom when it's bound.
 */
internal class RingSilence(
    private val audio: AudioManager,
    private val main: Handler,
    private val stillRinging: () -> Boolean,
    private val onSilenced: () -> Unit,
) {
    private val ring = RingTracker()
    private var watching = false

    private val callback = object : AudioManager.AudioPlaybackCallback() {
        override fun onPlaybackConfigChanged(configs: MutableList<AudioPlaybackConfiguration>) = look(configs)
    }

    /**
     * The ringtone can stop because the call was answered or turned down, a moment
     * before Android says so: the call counts as silenced only if it still rings
     * a little later.
     */
    private val confirm = Runnable { if (watching && stillRinging()) onSilenced() }

    /** Starts watching for a call that started ringing (on the main thread). */
    fun start() {
        if (watching) return
        watching = true
        ring.reset()
        runCatching {
            audio.registerAudioPlaybackCallback(callback, main)
            look(audio.activePlaybackConfigurations)
        }.onFailure { Log.w(TAG, "can't follow the ringtone", it) }
    }

    /** Stops watching: the call was answered or ended (on the main thread). */
    fun stop() {
        if (!watching) return
        watching = false
        main.removeCallbacks(confirm)
        runCatching { audio.unregisterAudioPlaybackCallback(callback) }
        ring.reset()
    }

    private fun look(configs: List<AudioPlaybackConfiguration>) {
        if (!watching) return
        val playing = configs.any { it.audioAttributes.usage == AudioAttributes.USAGE_NOTIFICATION_RINGTONE }
        if (ring.look(ringtonePlaying = playing, callRinging = stillRinging())) {
            main.removeCallbacks(confirm)
            main.postDelayed(confirm, CONFIRM_MS)
        } else if (playing) {
            // It plays again (some phones restart it): not silenced after all.
            main.removeCallbacks(confirm)
        }
    }

    private companion object {
        const val TAG = "RingSilence"
        /** Longer than Android takes to say a call was answered or turned down. */
        const val CONFIRM_MS = 700L
    }
}

/** When a ringtone that was heard stops while the call rings (unit-tested, apart from Android). */
internal class RingTracker {
    /** The ringtone was heard playing for the ringing call. */
    private var heard = false

    fun reset() {
        heard = false
    }

    /** A look at the players: true once, when the ringtone heard before stopped while the call rings. */
    fun look(ringtonePlaying: Boolean, callRinging: Boolean): Boolean {
        if (!callRinging) {
            heard = false
            return false
        }
        if (ringtonePlaying) {
            heard = true
            return false
        }
        val stopped = heard
        heard = false
        return stopped
    }
}
