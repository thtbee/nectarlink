// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.annotation.SuppressLint
import android.content.Context
import android.media.AudioAttributes
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Log
import androidx.core.content.edit

/**
 * Keeps the phone quiet while its sound plays on the PC (#94, #732).
 *
 * Android's playback capture runs at full volume whatever the media volume is
 * (a loopback mix is fixed volume, `SwAudioOutputDescriptor::isFixedVolume`),
 * so turning the media volume to 0 silences the speaker and not the PC.
 * Muting the stream instead would silence both. Elevated captures through the
 * remote submix, which takes the sound off the speaker by itself, so it
 * doesn't need this.
 *
 * The volume to give back is kept on disk, so it comes back even if the app
 * stopped while the phone was quiet ([end] at startup). Android keeps a volume
 * for each output, so it's noted for the one it was turned down on: with
 * headphones plugged in since, the speaker's comes back once they're out.
 */
object PhoneQuiet {
    private const val TAG = "PhoneQuiet"
    private const val PREFS = "phone_quiet"

    /** The phone's own speaker's volume. */
    private const val KEY_SPEAKER = "volume"

    /** That of whatever else played then. */
    private const val KEY_OTHER = "volume_other"

    /** How long Android takes to route the sound after an output came or went. */
    private const val ROUTES_MS = 500L

    /** Quiet now, between [start] and [end]. */
    @Volatile private var quieting = false

    /** Waits for the output a volume still belongs to; null when none does. */
    private var outputs: AudioDeviceCallback? = null

    @SuppressLint("InlinedApi") // Device type constants inline to ints cleanly across API 26–32.
    private val EXTERNAL_MEDIA_OUTPUTS = setOf(
        AudioDeviceInfo.TYPE_WIRED_HEADSET,
        AudioDeviceInfo.TYPE_WIRED_HEADPHONES,
        AudioDeviceInfo.TYPE_USB_DEVICE,
        AudioDeviceInfo.TYPE_USB_ACCESSORY,
        AudioDeviceInfo.TYPE_USB_HEADSET,
        AudioDeviceInfo.TYPE_BLUETOOTH_A2DP,
        AudioDeviceInfo.TYPE_HEARING_AID,
        AudioDeviceInfo.TYPE_BLE_HEADSET,
        AudioDeviceInfo.TYPE_BLE_SPEAKER,
    )

    /** Turns the media volume to 0, remembering what it was. */
    @Synchronized
    fun start(context: Context) {
        val audio = context.getSystemService(AudioManager::class.java) ?: return
        if (audio.isVolumeFixed) return
        quieting = true
        val prefs = prefs(context)
        val key = if (isSpeakerMediaOutput(context)) KEY_SPEAKER else KEY_OTHER
        if (prefs.contains(key)) return
        // Kept even at 0: the phone counts as quiet, so turning it up later
        // is caught and put back (PcSoundVolume) instead of playing aloud
        // beside the PC (#1043).
        val volume = audio.getStreamVolume(AudioManager.STREAM_MUSIC)
        prefs.edit(commit = true) { putInt(key, volume) }
        runCatching { audio.setStreamVolume(AudioManager.STREAM_MUSIC, 0, 0) }.onFailure {
            Log.w(TAG, "can't turn the media volume down", it)
            prefs.edit(commit = true) { remove(key) }
        }
    }

    /**
     * Quiet again after the media volume was turned up. Headphones plugged in since [start]
     * have a volume of their own, so that one is noted first, to give back too.
     */
    fun again(context: Context) {
        start(context)
        val audio = context.getSystemService(AudioManager::class.java) ?: return
        runCatching { audio.setStreamVolume(AudioManager.STREAM_MUSIC, 0, 0) }
    }

    /**
     * Gives the media volume back, unless the user turned it up meanwhile
     * (then theirs stays). Nothing to do if [start] didn't turn it down.
     */
    @Synchronized
    fun end(context: Context) {
        quieting = false
        val app = context.applicationContext ?: context
        val prefs = prefs(app)
        // Every start of the app comes by here, on the main thread and also while the phone boots,
        // when Android's sound service may not answer yet: ask it only with a volume to give back.
        if (outputs == null && !prefs.contains(KEY_SPEAKER) && !prefs.contains(KEY_OTHER)) return
        val audio = app.getSystemService(AudioManager::class.java) ?: return
        val now = if (isSpeakerMediaOutput(app)) KEY_SPEAKER else KEY_OTHER
        val volume = prefs.getInt(now, -1)
        if (volume >= 0) {
            val done = giveBack(audio.getStreamVolume(AudioManager.STREAM_MUSIC)) {
                audio.setStreamVolume(AudioManager.STREAM_MUSIC, volume, 0)
            }
            // Kept when it couldn't go back, so the next end (or app start) tries again.
            if (done) prefs.edit(commit = true) { remove(now) }
        }
        // The other output's own volume can't be reached while this one plays.
        waitForOutput(app, audio, prefs.contains(if (now == KEY_SPEAKER) KEY_OTHER else KEY_SPEAKER))
    }

    private fun waitForOutput(app: Context, audio: AudioManager, wait: Boolean) {
        val waiting = outputs
        if (wait == (waiting != null)) return
        if (waiting != null) {
            outputs = null
            audio.unregisterAudioDeviceCallback(waiting)
            return
        }
        val main = Handler(Looper.getMainLooper())
        val look = Runnable { synchronized(this) { if (!quieting && outputs != null) end(app) } }
        val callback = object : AudioDeviceCallback() {
            override fun onAudioDevicesAdded(added: Array<out AudioDeviceInfo>) = lookSoon()

            override fun onAudioDevicesRemoved(removed: Array<out AudioDeviceInfo>) = lookSoon()

            private fun lookSoon() {
                main.removeCallbacks(look)
                main.postDelayed(look, ROUTES_MS)
            }
        }
        outputs = callback
        audio.registerAudioDeviceCallback(callback, main)
    }

    /**
     * Puts the saved volume back with [setVolume] when the media volume is
     * still 0 ([current]); the user's own stays otherwise. Whether the saved
     * volume can be forgotten: not while putting it back failed.
     */
    internal fun giveBack(current: Int, setVolume: () -> Unit): Boolean {
        if (current != 0) return true
        return runCatching(setVolume)
            .onFailure { Log.w(TAG, "can't give the media volume back", it) }
            .isSuccess
    }

    /** Whether [start] turned the media volume down and it's still to give back. */
    fun quiet(context: Context): Boolean =
        quieting && prefs(context).let { it.contains(KEY_SPEAKER) || it.contains(KEY_OTHER) }

    /**
     * Whether media audio is currently routed to the phone's own built-in speaker.
     *
     * Android 13 (API 33) and newer report the exact routed devices via
     * [AudioManager.getAudioDevicesForAttributes]. Older builds (Android 12 and
     * below) inspect connected output devices and treat wired headsets, USB
     * audio, Bluetooth A2DP, hearing aids, and LE Audio as external outputs.
     */
    fun isSpeakerMediaOutput(context: Context): Boolean {
        val audio = context.getSystemService(AudioManager::class.java) ?: return false
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val routed = runCatching {
                val attrs = AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_MEDIA)
                    .build()
                audio.getAudioDevicesForAttributes(attrs).map { it.type }
            }.getOrNull()
            if (routed != null) return isSpeakerFromRoutedTypes(routed)
        }
        val outputs = runCatching {
            audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS).map { it.type }
        }.getOrDefault(emptyList())
        return isSpeakerFromOutputTypes(outputs)
    }

    /** Whether headphones, or any output but the phone's own speaker, are connected. */
    internal fun hasExternalOutput(audio: AudioManager): Boolean = runCatching {
        audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS).any { it.type in EXTERNAL_MEDIA_OUTPUTS }
    }.getOrDefault(false)

    /** API 33+ routing decision from `getAudioDevicesForAttributes(USAGE_MEDIA)`. */
    internal fun isSpeakerFromRoutedTypes(deviceTypes: List<Int>): Boolean =
        deviceTypes.isNotEmpty() && deviceTypes.all { it == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER }

    /** API 26–32 fallback decision from `getDevices(GET_DEVICES_OUTPUTS)`. */
    internal fun isSpeakerFromOutputTypes(deviceTypes: List<Int>): Boolean =
        deviceTypes.any { it == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER } &&
            deviceTypes.none { it in EXTERNAL_MEDIA_OUTPUTS }

    private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
}
