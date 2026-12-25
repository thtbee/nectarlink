// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.annotation.SuppressLint
import android.media.AudioAttributes
import android.os.IBinder
import android.util.Log
import java.net.Socket

/**
 * Which apps are in a voice chat now, in the shell process: those playing
 * `USAGE_VOICE_COMMUNICATION`. Answers `VOICECHATS` with `OK` and their uids on
 * one line, or `ERR reason`. An app's own process sees other apps' playback
 * without their uids, so only the helper can ask.
 */
@SuppressLint("PrivateApi", "DiscouragedPrivateApi", "BlockedPrivateApi", "SoonBlockedPrivateApi")
internal object VoiceChats {
    private const val TAG = "VoiceChats"

    /** AudioPlaybackConfiguration's PLAYER_STATE_STARTED, hidden from apps. */
    private const val STARTED = 2

    /** Below this a uid is Android's own, not an app's. */
    private const val FIRST_APP_UID = 10_000

    fun serve(client: Socket) {
        client.use {
            val answer = try {
                "OK " + playing().joinToString(" ")
            } catch (e: Exception) {
                Log.w(TAG, "can't list voice chats", e)
                "ERR can't see what's playing"
            }
            runCatching {
                it.getOutputStream().apply {
                    write("$answer\n".toByteArray())
                    flush()
                }
            }
        }
    }

    /** The uids of the apps playing voice chat now; throws when Android won't say. */
    fun playing(): List<Int> {
        val binder = Class.forName("android.os.ServiceManager")
            .getMethod("getService", String::class.java)
            .invoke(null, "audio") as IBinder
        val audio = Class.forName("android.media.IAudioService\$Stub")
            .getMethod("asInterface", IBinder::class.java)
            .invoke(null, binder)!!
        val configs = Class.forName("android.media.IAudioService")
            .getMethod("getActivePlaybackConfigurations")
            .invoke(audio) as List<*>
        val type = Class.forName("android.media.AudioPlaybackConfiguration")
        val uidOf = type.getMethod("getClientUid")
        val stateOf = type.getMethod("getPlayerState")
        val attributesOf = type.getMethod("getAudioAttributes")
        return configs.filterNotNull()
            .filter { config ->
                stateOf.invoke(config) as Int == STARTED &&
                    (attributesOf.invoke(config) as AudioAttributes).usage == AudioAttributes.USAGE_VOICE_COMMUNICATION
            }
            .map { uidOf.invoke(it) as Int }
            // Another user's apps have the same range above their user's offset.
            .filter { it % 100_000 >= FIRST_APP_UID }
            .distinct()
    }
}
