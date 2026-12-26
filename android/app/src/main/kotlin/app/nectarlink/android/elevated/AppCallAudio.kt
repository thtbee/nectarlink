// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.annotation.SuppressLint
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioRecord
import android.media.AudioTrack
import android.media.MediaRecorder
import android.os.Looper
import android.util.Log
import app.nectarlink.android.calls.VoiceChatRules
import java.io.IOException
import java.io.OutputStream
import java.net.Socket
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.thread

/**
 * An app call's sound for a PC (a voice chat in another app), in the shell
 * process. The connection speaks as [CallAudio]'s does: `OK` or `ERR reason`
 * after the `CALLAPP <uid>` line, then the other side's voices out and the
 * PC's microphone in, both 16 kHz mono 16-bit PCM.
 *
 * Telephony's interception devices don't carry these calls, so this registers
 * two loopback audio policy mixes for the app's uid: its voice-communication
 * playback is recorded, and what the PC sends is what its voice-communication
 * recording hears. Android drops the policy when this process goes.
 */
@SuppressLint("PrivateApi", "DiscouragedPrivateApi", "BlockedPrivateApi", "SoonBlockedPrivateApi", "WrongConstant", "MissingPermission")
internal object AppCallAudio {
    // AudioMixingRule's and AudioMix's values, hidden from apps.
    private const val RULE_MATCH_ATTRIBUTE_USAGE = 0x1
    private const val RULE_MATCH_ATTRIBUTE_CAPTURE_PRESET = 0x2
    private const val RULE_MATCH_UID = 0x4
    private const val MIX_ROLE_PLAYERS = 0
    private const val MIX_ROLE_INJECTOR = 1
    private const val ROUTE_FLAG_LOOP_BACK = 0x2
    private const val POLICY = "android.media.audiopolicy."
    private const val TAG = "AppCallAudio"
    private const val IDLE_WAIT_MS = 5L
    /** Reads in a row with nothing (2 s) before the sound counts as gone. */
    private const val MAX_IDLE_READS = 400

    fun serve(client: Socket, uid: Int?) {
        client.use {
            val out = it.getOutputStream()
            if (uid == null) return refuse(out, "no app to take the call from")
            // Checked here too, so the mixes never rest on the app's check alone.
            val playing = runCatching { VoiceChats.playing() }.getOrNull()
            if (!VoiceChatRules.mayTake(uid, playing)) return refuse(out, "the app isn't in a voice chat")
            val call = try {
                open(uid)
            } catch (e: Exception) {
                var cause: Throwable = e
                while (true) cause = cause.cause ?: break
                return refuse(out, "can't reach the app's call sound: $cause")
            }
            try {
                out.write("OK\n".toByteArray())
                out.flush()
                carry(it, call)
            } catch (_: IOException) {
                // The app closed the connection.
            } finally {
                call.close()
            }
        }
    }

    private class Open(val record: AudioRecord, val track: AudioTrack, val unregister: () -> Unit) {
        fun close() {
            runCatching { record.stop() }
            runCatching { record.release() }
            // The microphone thread may be writing: the same lock as there.
            synchronized(track) {
                runCatching { track.stop() }
                runCatching { track.release() }
            }
            unregister()
        }
    }

    private fun carry(client: Socket, call: Open) {
        // Why the sound ended, said once to the app as CallAudio does, so the
        // phone logs the reason instead of "the helper didn't say why".
        val ended = AtomicBoolean(false)
        fun end(why: String) {
            if (ended.compareAndSet(false, true)) {
                Log.w(TAG, "the app's call sound ends: $why")
                InputServer.tellApp(CallAudio.appLine(CallAudio.ENDED, why))
            }
        }
        thread(isDaemon = true, name = "app-call-uplink") {
            val chunk = ByteArray(CallAudio.CHUNK_BYTES)
            runCatching {
                val input = client.getInputStream()
                // A read can end between the two bytes of a sample: the odd byte waits.
                var kept = 0
                while (true) {
                    val n = input.read(chunk, kept, chunk.size - kept)
                    if (n <= 0) break
                    val total = kept + n
                    val whole = total - total % 2
                    val written = synchronized(call.track) {
                        if (call.track.state == AudioTrack.STATE_INITIALIZED && whole > 0) {
                            // Never waits, so the PC's voice stays near live.
                            call.track.write(chunk, 0, whole, AudioTrack.WRITE_NON_BLOCKING)
                        } else {
                            0
                        }
                    }
                    // The app can no longer hear the PC: end it, so the phone takes over.
                    if (written < 0) {
                        end("can't play into the app's call: write error $written")
                        break
                    }
                    kept = total - whole
                    if (kept > 0) chunk[0] = chunk[whole]
                }
            }
            // Nothing more from the PC: the loop below ends with the connection.
            runCatching { client.shutdownOutput() }
            // Wakes a read waiting on a stalled record, so the loop below sees the end.
            runCatching { call.record.stop() }
        }
        val out = client.getOutputStream()
        val chunk = ByteArray(CallAudio.CHUNK_BYTES)
        var idle = 0
        // Also stops here when the record has nothing to send and the other way ended.
        while (!client.isOutputShutdown) {
            val n = call.record.read(chunk, 0, chunk.size)
            if (n < 0) {
                if (!client.isOutputShutdown) end("can't record the app's call: read error $n")
                return
            }
            if (n == 0) {
                if (++idle >= MAX_IDLE_READS) {
                    if (!client.isOutputShutdown) end("nothing from the app's call for 2 s")
                    return
                }
                Thread.sleep(IDLE_WAIT_MS)
                continue
            }
            idle = 0
            out.write(chunk, 0, n)
            out.flush()
        }
    }

    @Suppress("DEPRECATION") // prepareMainLooper: this process has no Android app around it.
    private fun open(uid: Int): Open {
        // AudioPolicy wants a main looper; nothing is ever posted to it here.
        synchronized(this) {
            if (Looper.getMainLooper() == null) Looper.prepareMainLooper()
        }
        val mixClass = Class.forName(POLICY + "AudioMix")
        val policyClass = Class.forName(POLICY + "AudioPolicy")
        val builderClass = Class.forName(POLICY + "AudioPolicy\$Builder")

        val downlink = mix(uid, downlink = true)
        val uplink = mix(uid, downlink = false)
        val builder = builderClass.getConstructor(android.content.Context::class.java).newInstance(null as Any?)
        val addMix = builderClass.getMethod("addMix", mixClass)
        addMix.invoke(builder, downlink)
        addMix.invoke(builder, uplink)
        val policy = builderClass.getMethod("build").invoke(builder)

        val result = manager("registerAudioPolicyStatic", policyClass, policy) as Int
        check(result == 0) { "Android refused the audio policy ($result)" }
        val unregister: () -> Unit = {
            runCatching { manager("unregisterAudioPolicyAsyncStatic", policyClass, policy) }
        }
        var record: AudioRecord? = null
        var track: AudioTrack? = null
        try {
            record = policyClass.getMethod("createAudioRecordSink", mixClass).invoke(policy, downlink) as AudioRecord
            track = policyClass.getMethod("createAudioTrackSource", mixClass).invoke(policy, uplink) as AudioTrack
            check(record.state == AudioRecord.STATE_INITIALIZED) { "the app's call sound can't be recorded" }
            check(track.state == AudioTrack.STATE_INITIALIZED) { "the app's call microphone can't be fed" }
            record.startRecording()
            track.play()
            check(record.recordingState == AudioRecord.RECORDSTATE_RECORDING) { "the app's call sound didn't start" }
            check(track.playState == AudioTrack.PLAYSTATE_PLAYING) { "the app's call microphone didn't start" }
            return Open(record, track, unregister)
        } catch (e: Exception) {
            // Each on its own, so one that throws can't keep the policy registered.
            runCatching { record?.release() }
            runCatching { track?.release() }
            unregister()
            throw e
        }
    }

    /** One loopback mix: the app's call playback (downlink) or its call microphone. */
    private fun mix(uid: Int, downlink: Boolean): Any {
        val ruleClass = Class.forName(POLICY + "AudioMixingRule")
        val rulesClass = Class.forName(POLICY + "AudioMixingRule\$Builder")
        val rules = rulesClass.getConstructor().newInstance()
        val attributes = AudioAttributes.Builder()
        val match = if (downlink) {
            attributes.setUsage(AudioAttributes.USAGE_VOICE_COMMUNICATION)
            rulesClass.getMethod("voiceCommunicationCaptureAllowed", Boolean::class.javaPrimitiveType)
                .invoke(rules, true)
            RULE_MATCH_ATTRIBUTE_USAGE
        } else {
            AudioAttributes.Builder::class.java.getMethod("setCapturePreset", Int::class.javaPrimitiveType)
                .invoke(attributes, MediaRecorder.AudioSource.VOICE_COMMUNICATION)
            RULE_MATCH_ATTRIBUTE_CAPTURE_PRESET
        }
        rulesClass.getMethod("addRule", AudioAttributes::class.java, Int::class.javaPrimitiveType)
            .invoke(rules, attributes.build(), match)
        rulesClass.getMethod("addMixRule", Int::class.javaPrimitiveType, Any::class.java)
            .invoke(rules, RULE_MATCH_UID, uid)
        rulesClass.getMethod("setTargetMixRole", Int::class.javaPrimitiveType)
            .invoke(rules, if (downlink) MIX_ROLE_PLAYERS else MIX_ROLE_INJECTOR)
        val rule = rulesClass.getMethod("build").invoke(rules)

        val format = AudioFormat.Builder()
            .setSampleRate(CallAudio.RATE)
            .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
            .setChannelMask(AudioFormat.CHANNEL_OUT_MONO)
            .build()
        val mixesClass = Class.forName(POLICY + "AudioMix\$Builder")
        val mixes = mixesClass.getConstructor(ruleClass).newInstance(rule)
        mixesClass.getMethod("setFormat", AudioFormat::class.java).invoke(mixes, format)
        mixesClass.getMethod("setRouteFlags", Int::class.javaPrimitiveType).invoke(mixes, ROUTE_FLAG_LOOP_BACK)
        return mixesClass.getMethod("build").invoke(mixes)!!
    }

    private fun manager(name: String, type: Class<*>, argument: Any?): Any? =
        AudioManager::class.java.getDeclaredMethod(name, type).apply { isAccessible = true }.invoke(null, argument)

    private fun refuse(out: OutputStream, why: String) {
        runCatching {
            out.write("ERR $why\n".toByteArray())
            out.flush()
        }
    }
}
