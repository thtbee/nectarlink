// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.annotation.SuppressLint
import android.content.Context
import android.media.AudioAttributes
import android.media.AudioDeviceInfo
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioRecord
import android.media.AudioTrack
import android.os.Build
import java.io.IOException
import java.net.Socket
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread

/**
 * A call's sound for a PC (`call.audio`, docs/protocol/calls.md §2.6), in the
 * shell process: only it holds `CALL_AUDIO_INTERCEPTION` (Android 13+). On the
 * connection, after the `CALL` line, the helper answers `OK` or `ERR reason`,
 * then writes the other party's voice and plays what it reads into the call,
 * both 16 kHz mono 16-bit PCM. It ends when the call does or the connection
 * closes.
 *
 * It first tries what `AudioManager.getCallDownlinkExtractionAudioRecord` and
 * `getCallUplinkInjectionAudioTrack` build (`VOICE_DOWNLINK` and
 * `USAGE_CALL_ASSISTANT` in call redirection mode), without the `Context` this
 * process doesn't have; the phone's audio HAL must have the telephony Rx/Tx
 * devices, which [interceptable] checks. Some phones refuse or drop those once
 * a real call runs (#1183), so it falls back to the plain capture sources and
 * to the call assistant usage without redirection ([Downlink], [Uplink]),
 * also when one stops in the middle of the call. The helper never ends the
 * call's sound by its own look at the call: on a TECNO Spark 30 Pro (HiOS)
 * Telecom asked as the shell, and the audio mode, say no call once the sound
 * is redirected, while the call goes on (#1290, #1343). It ends when nothing
 * is left to hear with or the connection closes: the app, which asks Telecom
 * with its own permission, closes it when the call ends.
 *
 * What happens to the call's sound also goes to the app on the helper's
 * control connection ([SAYS], and [ENDED] with the reason when the helper
 * ends it by itself), which logs it at info: the helper's stderr doesn't
 * reach the phone's log when a PC started it over USB, and phones that hide
 * debug lines drop it otherwise (#1428, #1429).
 */
internal object CallAudio {
    const val RATE = 16_000

    /** 20 ms of 16-bit mono. */
    const val CHUNK_BYTES = RATE / 50 * 2

    // AudioManager's modes.
    private const val MODE_IN_CALL = 2
    private const val MODE_IN_COMMUNICATION = 3
    private const val MODE_CALL_SCREENING = 4
    private const val MODE_CALL_REDIRECT = 5
    private const val MODE_COMMUNICATION_REDIRECT = 6
    private const val CALL_REDIRECT_PSTN = 1
    private const val USAGE_CALL_ASSISTANT = 17

    // MediaRecorder.AudioSource's.
    private const val SOURCE_VOICE_DOWNLINK = 3
    private const val SOURCE_VOICE_CALL = 4

    private const val SHELL_PACKAGE = "com.android.shell"

    /** How often the audio mode is looked at, for the log. */
    private const val MODE_LOG_NS = 1_000_000_000L

    /** How long a read that brought nothing waits before the next. */
    private const val IDLE_WAIT_MS = 20L

    /** Reads in a row that may bring nothing (about 2 s) before the source counts as stopped. */
    const val MAX_IDLE_READS = 100

    /** Chunks of exact silence (3 s) a fallback source may bring before it counts as unfed. */
    const val MAX_SILENT_CHUNKS = 150

    /** Starts a line to the app about a call's sound, for its log. */
    const val SAYS = "CS\t"

    /** Starts the line telling the app why the helper ended the call's sound by itself. */
    const val ENDED = "CE\t"

    /** The longest text of a line to the app about a call's sound. */
    const val MAX_LINE_CHARS = 600

    // AudioRecord's and AudioTrack's errors.
    private const val ERROR = -1
    private const val ERROR_BAD_VALUE = -2
    private const val ERROR_INVALID_OPERATION = -3
    private const val ERROR_DEAD_OBJECT = -6

    /**
     * Ways to hear the other party, in the order they're tried: what Android
     * offers call companions (redirected `VOICE_DOWNLINK`), then the plain
     * `VOICE_DOWNLINK` source, then `VOICE_CALL` (both sides of the call,
     * where a phone gives nothing else), then `VOICE_DOWNLINK` and `VOICE_CALL`
     * pinned to the `TYPE_TELEPHONY` input (`AUDIO_DEVICE_IN_TELEPHONY_RX`) via
     * `setPreferredDevice` with the shell's context.
     */
    enum class Downlink { REDIRECTED, DOWNLINK, CALL, DOWNLINK_TELEPHONY, CALL_TELEPHONY }

    /**
     * Ways to play into the call, in order: `USAGE_CALL_ASSISTANT` in call
     * redirection mode, then the same usage without it, then the same usage
     * pinned to the `TYPE_TELEPHONY` output (`AUDIO_DEVICE_OUT_TELEPHONY_TX`)
     * via `setPreferredDevice`, then `USAGE_MEDIA` pinned to `TYPE_TELEPHONY`
     * (which triggers Android's `AUDIO_OUTPUT_FLAG_INCALL_MUSIC` path on the
     * `incall_music_uplink` mix port, #1492).
     */
    enum class Uplink { REDIRECTED, ASSISTANT, ASSISTANT_TELEPHONY, INCALL_MUSIC }

    /** What the helper does with what a read of the call's sound returned. */
    enum class Read {
        /** Sound came: send it on. */
        SEND,

        /** Nothing yet: wait a moment and read again. */
        WAIT,

        /** The source stopped (an error, or nothing for too long): try another one. */
        SWITCH,
    }

    /**
     * What to do with [n], what `AudioRecord.read` returned, after [idleReads]
     * reads in a row brought nothing. A negative [n] is an error, not the call
     * ending: the helper checks the call itself and moves to another source.
     */
    fun afterRead(n: Int, idleReads: Int): Read = when {
        n > 0 -> Read.SEND
        n == 0 && idleReads + 1 < MAX_IDLE_READS -> Read.WAIT
        else -> Read.SWITCH
    }

    /**
     * Whether the helper ends the call's sound after a read with [outcome],
     * with [next] the way to hear with after the one that stopped (null when
     * none is left): only once nothing is left. A source that stops while the
     * call goes on moves to the next way, whatever the helper's own look at
     * the call says: on HiOS that look says no call while there is one, and
     * ended the sound a moment after a source stopped (#1343). When the call
     * really ends, the app closes the connection.
     */
    fun ends(outcome: Read, next: Downlink?): Boolean = outcome == Read.SWITCH && next == null

    /**
     * Whether [way] counts as unfed: a fallback source that has brought only
     * exact silence ([silentChunks] chunks, nothing [heard]) since it opened.
     * Some phones open the plain sources but never feed them, and a PC playing
     * silence would look like the call working. A call's real downlink carries
     * at least comfort noise; the redirected one is what Android offers for
     * this and is never judged this way.
     */
    fun unfed(way: Downlink, silentChunks: Int, heard: Boolean): Boolean =
        way != Downlink.REDIRECTED && !heard && silentChunks >= MAX_SILENT_CHUNKS

    /**
     * Whether a downlink way that stopped mid-call should be tried once more
     * before moving on: a stream that died or went idle may recover when
     * rebuilt, whereas a fallback that returned only exact silence since
     * opening moves straight to the next way.
     */
    fun retryAfterStop(unfed: Boolean): Boolean = !unfed

    /**
     * Buffer size in bytes for a call track or recorder: at least 4 chunks
     * (80 ms), or [minBytes] when the hardware requires a larger minimum.
     */
    fun bufferBytes(minBytes: Int): Int = maxOf(minBytes, CHUNK_BYTES * 4)

    /**
     * Why the helper ended the call's sound by itself: keeps the first cause
     * across the downlink and uplink threads and reports it to the app once,
     * before the socket shuts down or closes.
     */
    internal class EndReason {
        private val cause = AtomicReference<String?>()
        private val reported = AtomicBoolean(false)

        fun record(why: String) {
            cause.compareAndSet(null, why)
        }

        fun reportOnce(deliver: (String) -> Unit) {
            val why = cause.get() ?: return
            if (reported.compareAndSet(false, true)) deliver(why)
        }
    }

    /** [code], an error `AudioRecord.read` or `AudioTrack.write` returned, with its name where it has one. */
    fun audioError(code: Int): String {
        val name = when (code) {
            ERROR -> "ERROR"
            ERROR_BAD_VALUE -> "BAD_VALUE"
            ERROR_INVALID_OPERATION -> "INVALID_OPERATION"
            ERROR_DEAD_OBJECT -> "DEAD_OBJECT"
            else -> null
        }
        return if (name == null) "$code" else "$code $name"
    }

    /**
     * Why a source counts as stopped after a read that returned [n]: it
     * brought only silence ([unfed]), an error, or nothing for too long.
     */
    fun stopped(n: Int, unfed: Boolean): String = when {
        unfed -> "only silence for 3 s"
        n < 0 -> "read error ${audioError(n)}"
        else -> "nothing for 2 s"
    }

    /**
     * [text] as one line to the app after [prefix] ([SAYS] or [ENDED]): cut to
     * [MAX_LINE_CHARS], with no line break or tab left to split it.
     */
    fun appLine(prefix: String, text: String): String =
        prefix + text.take(MAX_LINE_CHARS).map { if (it.isISOControl()) ' ' else it }.joinToString("")

    /**
     * Picks the way to try after one fails (#1183). In the middle of a call
     * (`retry`), the same way once more first (a stream that died with the
     * audio server works again when rebuilt), then each later way in [order];
     * when starting, straight to the next. Never back to a way that already
     * failed twice, or to an earlier one, so it always ends.
     */
    class Fallback<T>(private val order: List<T>) {
        private val failures = HashMap<T, Int>()
        private val why = LinkedHashMap<T, String>()

        @Synchronized fun next(failed: T, retry: Boolean): T? {
            val count = (failures[failed] ?: 0) + if (retry) 1 else 2
            failures[failed] = count
            if (count < 2) return failed
            val at = order.indexOf(failed)
            return order.drop(at + 1).firstOrNull { (failures[it] ?: 0) < 2 }
        }

        /** Keeps why [way] failed, after why it failed before, for the log and the refusal. */
        @Synchronized fun failed(way: T, reason: String) {
            why[way] = why[way]?.let { "$it, then $reason" } ?: reason
        }

        /** Why each way failed, as one line. */
        @Synchronized fun reasons(): String = why.entries.joinToString("; ") { (way, reason) -> "$way: $reason" }
    }

    fun serve(client: Socket) {
        val out = client.getOutputStream()
        var record: AudioRecord? = null
        val speaking = Speaking<AudioTrack>(::release)
        // Why the helper ended the call's sound by itself, the first cause only: the app
        // passes it on to the PC, so a report says which way failed and how (#1429).
        val ending = EndReason()
        try {
            val audio = audioService()
            val mode = { audio.javaClass.getMethod("getMode").invoke(audio) as Int }
            val telecom = telecomService()
            val first = mode()
            val canIntercept = interceptable(audio)
            val outputs = deviceTypes(outputDevices(), AudioDeviceInfo::getType)
            val inputs = deviceTypes(inputDevices(), AudioDeviceInfo::getType)
            say("call sound: start mode=$first interceptable=$canIntercept outputs=[$outputs] inputs=[$inputs]")
            if (!callStarted(first)) return refuse(out, "no call in progress (audio mode $first)")
            if (!canIntercept) {
                return refuse(out, "this phone doesn't let apps reach a call's sound (mode $first, outputs=[$outputs], inputs=[$inputs])")
            }

            val uplinks = Fallback(Uplink.entries)
            val (track, playingKind) = openFirst("uplink", Uplink.entries.first(), uplinks, ::uplinkTrack)
                ?: return refuse(out, "can't play into the call: ${uplinks.reasons()}")
            speaking.swap(track, playingKind)
            val downlinks = Fallback(Downlink.entries)
            val (opened, openedKind) = openFirst("downlink", Downlink.entries.first(), downlinks, ::downlinkRecord)
                ?: return refuse(out, "can't hear the call: ${downlinks.reasons()}")
            record = opened
            var hearing: AudioRecord = opened
            var hearingKind = openedKind
            say(
                "call sound: hearing via $hearingKind (routed=${routedType(hearing)}), " +
                    "playing via $playingKind (routed=${routedType(track)})",
            )
            out.write("OK\n".toByteArray())
            out.flush()

            thread(isDaemon = true, name = "call-uplink") {
                // Report before the output shuts, so the app already has the reason when
                // it sees EOF even if releasing the audio streams takes a moment.
                speak(client, speaking, uplinks)?.let {
                    ending.record(it)
                    reportEnded(ending)
                }
                // The PC stopped, or nothing plays into the call any more: the
                // downlink below ends with the connection.
                runCatching { client.shutdownOutput() }
            }

            var last = first
            // The audio mode, logging each change once, so a phone that moves the
            // mode once the sound is redirected shows it.
            val modeNow = {
                val now = mode()
                if (now != last) {
                    say("call sound: audio mode $last -> $now")
                    last = now
                }
                now
            }
            // What the helper sees of the call, for the log only: on some phones
            // it says no call while there is one (#1290, #1343).
            val seen = { "Telecom as the shell says ${inCall(telecom)}, audio mode ${modeNow()}" }
            val chunk = ByteArray(CHUNK_BYTES)
            var idle = 0
            var silent = 0
            var heard = false
            var sentChunks = 0L
            var checkedAt = System.nanoTime()
            while (true) {
                val n = hearing.read(chunk, 0, chunk.size)
                var outcome = afterRead(n, idle)
                var silence = false
                if (outcome == Read.SEND && !heard) {
                    heard = (0 until n).any { chunk[it] != 0.toByte() }
                    if (!heard) silent++
                    if (unfed(hearingKind, silent, heard)) {
                        silence = true
                        outcome = Read.SWITCH
                    }
                }
                when (outcome) {
                    Read.SEND -> {
                        idle = 0
                        sentChunks++
                        out.write(chunk, 0, n)
                        out.flush()
                    }
                    Read.WAIT -> {
                        idle++
                        Thread.sleep(IDLE_WAIT_MS)
                    }
                    Read.SWITCH -> {
                        val why = stopped(n, silence)
                        val routed = routedType(hearing)
                        downlinks.failed(hearingKind, why)
                        say("call sound: hearing via $hearingKind stopped: $why (chunks=$sentChunks heard=$heard routed=$routed; ${seen()})")
                        release(hearing)
                        record = null
                        // A source stopping isn't the call ending: the next way is tried, and
                        // when the call did end, the app closes the connection meanwhile.
                        val next = downlinks.next(hearingKind, retry = retryAfterStop(silence))
                        val reopened = if (ends(outcome, next)) {
                            null
                        } else {
                            next?.let { openFirst("downlink", it, downlinks, ::downlinkRecord) }
                        }
                        if (reopened == null) {
                            ending.record("nothing left to hear the call with: ${downlinks.reasons()}")
                            break
                        }
                        hearing = reopened.first
                        hearingKind = reopened.second
                        record = hearing
                        idle = 0
                        silent = 0
                        heard = false
                        sentChunks = 0
                        checkedAt = System.nanoTime()
                        say("call sound: hearing via $hearingKind (routed=${routedType(hearing)}) now")
                        continue
                    }
                }
                val now = System.nanoTime()
                if (now - checkedAt < MODE_LOG_NS) continue
                checkedAt = now
                modeNow()
            }
            say("call sound ended: audio mode $last")
        } catch (_: IOException) {
            // The app closed the connection, or the uplink gave up and shut it ([ending]).
        } catch (e: Exception) {
            ending.record("failed: $e")
        } finally {
            // Before releasing streams and closing the socket, so the app has the reason
            // before it sees EOF even if AudioFlinger stalls during stop/release.
            reportEnded(ending)
            record?.let { release(it) }
            speaking.close()
            runCatching { client.close() }
        }
    }

    private fun reportEnded(ending: EndReason) {
        ending.reportOnce {
            System.err.println("call sound: the helper ends it: $it")
            InputServer.tellApp(appLine(ENDED, it))
        }
    }

    /**
     * Says [line] in the helper's log and to the app, which logs it at info
     * whichever way the helper was started.
     */
    private fun say(line: String) {
        System.err.println(line)
        InputServer.tellApp(appLine(SAYS, line))
    }

    /**
     * Plays what the app sends into the call until the connection closes, on
     * the next way of playing ([uplinks]) when one stops. Why it gave up when
     * no way is left to play with, or null when the connection closed.
     */
    private fun speak(client: Socket, speaking: Speaking<AudioTrack>, uplinks: Fallback<Uplink>): String? {
        val chunk = ByteArray(CHUNK_BYTES)
        try {
            val input = client.getInputStream()
            // A read can end between the two bytes of a sample: the odd byte waits
            // at the front of the next read, or every sample after it would be off by one.
            var kept = 0
            var writesOk = 0L
            while (true) {
                val n = input.read(chunk, kept, chunk.size - kept)
                if (n <= 0) return null
                val total = kept + n
                val whole = total - total % 2
                // Never waits: what the call can't take now is dropped, so the PC's
                // voice stays within the track's buffer (about 80 ms) of live, even
                // when the PC's microphone runs a little fast or is switched.
                if (whole > 0) {
                    var written = 0
                    var routed: Int? = null
                    val kind = speaking.withCurrent { track, way ->
                        written = track.write(chunk, 0, whole, AudioTrack.WRITE_NON_BLOCKING)
                        if (written < 0) routed = routedType(track)
                        way
                    } ?: return null
                    if (written >= 0) {
                        writesOk++
                    } else {
                        val why = "write error ${audioError(written)}"
                        uplinks.failed(kind, why)
                        say("call sound: playing via $kind stopped: $why (writes=$writesOk routed=$routed)")
                        val reopened = uplinks.next(kind, retry = true)?.let { openFirst("uplink", it, uplinks, ::uplinkTrack) }
                            ?: return "nothing left to play into the call with: ${uplinks.reasons()}"
                        if (!speaking.swap(reopened.first, reopened.second)) return null
                        writesOk = 0
                        say("call sound: playing via ${reopened.second} (routed=${routedType(reopened.first)}) now")
                    }
                }
                kept = total - whole
                if (kept > 0) chunk[0] = chunk[whole]
            }
        } catch (_: Exception) {
            // The connection closed under it.
            return null
        }
    }

    /**
     * Opens [start] with [open], or the ways after it in [ways] as each fails:
     * what started and its way, or null when none did.
     */
    private fun <T, R> openFirst(direction: String, start: T, ways: Fallback<T>, open: (T) -> R): Pair<R, T>? {
        var way: T? = start
        while (way != null) {
            val tried: T = way
            val opened = runCatching { open(tried) }
            opened.getOrNull()?.let { return it to tried }
            val why = opened.exceptionOrNull().toString()
            ways.failed(tried, why)
            say("call sound: $direction $tried failed: $why")
            way = ways.next(tried, retry = false)
        }
        return null
    }

    /**
     * The track playing into the call: swapped by the uplink thread when one
     * stops, released by [close] once the call's sound ends, whichever thread
     * gets there last.
     */
    internal class Speaking<T : Any>(private val release: (T) -> Unit) {
        private var track: T? = null
        private var kind: Uplink? = null
        private var closed = false

        internal inline fun <R> withCurrent(write: (T, Uplink) -> R): R? = synchronized(this) {
            if (closed) return null
            write(track ?: return null, kind ?: return null)
        }

        /** Puts [next] in place of the track there; false, with [next] released, once closed. */
        @Synchronized fun swap(next: T, nextKind: Uplink): Boolean {
            if (closed) {
                release(next)
                return false
            }
            track?.let(release)
            track = next
            kind = nextKind
            return true
        }

        @Synchronized fun close() {
            closed = true
            track?.let(release)
            track = null
        }
    }

    /**
     * Answers whether this phone lets the helper reach a call's sound (`OK` or
     * `ERR reason`), without a call: the app offers `call.audio` only then.
     */
    fun check(client: Socket) {
        client.use {
            val out = it.getOutputStream()
            val ok = runCatching { interceptable(audioService()) }.getOrDefault(false)
            if (ok) {
                out.write("OK\n".toByteArray())
                out.flush()
            } else {
                refuse(out, "this phone doesn't let apps reach a call's sound")
            }
        }
    }

    /**
     * Whether [mode] at the start is a phone call whose sound can be taken:
     * in a call, or one whose sound some phones already report as redirected.
     */
    fun callStarted(mode: Int): Boolean = mode == MODE_IN_CALL || mode == MODE_CALL_REDIRECT

    /**
     * Whether the call is still going while its sound is redirected, by the
     * audio mode alone. Android 13 added `MODE_CALL_REDIRECT`, and some phones
     * switch to it (or report the call as communication) once the redirect
     * starts, so anything but a call mode, such as `MODE_NORMAL` after hanging
     * up, ends it.
     */
    fun callGoing(mode: Int): Boolean = when (mode) {
        MODE_IN_CALL, MODE_IN_COMMUNICATION, MODE_CALL_SCREENING,
        MODE_CALL_REDIRECT, MODE_COMMUNICATION_REDIRECT,
        -> true
        else -> false
    }

    /**
     * Whether the call is still going: what Telecom says ([telecomInCall])
     * when it answers, since some phones report an audio mode outside the
     * call ones while the sound is redirected (#663, #1183); the audio [mode]
     * otherwise.
     */
    fun inCall(telecomInCall: Boolean?, mode: Int): Boolean = telecomInCall ?: callGoing(mode)

    private fun refuse(out: java.io.OutputStream, why: String) {
        runCatching {
            out.write("ERR $why\n".toByteArray())
            out.flush()
        }
    }

    private fun release(record: AudioRecord) {
        runCatching { record.stop() }
        runCatching { record.release() }
    }

    private fun release(track: AudioTrack) {
        runCatching { track.stop() }
        runCatching { track.release() }
    }

    @SuppressLint("PrivateApi", "DiscouragedPrivateApi")
    private fun audioService(): Any {
        val binder = Class.forName("android.os.ServiceManager")
            .getMethod("getService", String::class.java).invoke(null, "audio") as android.os.IBinder
        return Class.forName("android.media.IAudioService\$Stub")
            .getMethod("asInterface", android.os.IBinder::class.java).invoke(null, binder)!!
    }

    /** Telecom's service, or null where it can't be reached. */
    @SuppressLint("PrivateApi", "DiscouragedPrivateApi")
    private fun telecomService(): Any? = runCatching {
        val binder = Class.forName("android.os.ServiceManager")
            .getMethod("getService", String::class.java).invoke(null, "telecom") as android.os.IBinder?
        binder?.let {
            Class.forName("com.android.internal.telecom.ITelecomService\$Stub")
                .getMethod("asInterface", android.os.IBinder::class.java).invoke(null, it)
        }
    }.getOrNull()

    /**
     * Whether Telecom has a call (`isInCall(callingPackage, callingFeatureId)`),
     * or null when it can't be asked or won't answer.
     */
    private fun inCall(telecom: Any?): Boolean? = telecom?.let { service ->
        runCatching {
            val method = service.javaClass.methods.first { it.name == "isInCall" && it.parameterTypes.size == 2 }
            method.invoke(service, SHELL_PACKAGE, null) as Boolean
        }.getOrNull()
    }

    /** Whether the HAL has the telephony Rx/Tx devices (Android 13+). */
    private fun interceptable(audio: Any): Boolean =
        runCatching { audio.javaClass.getMethod("isPstnCallAudioInterceptable").invoke(audio) as Boolean }
            .getOrDefault(false)

    /**
     * Picks the telephony uplink sink (`AUDIO_DEVICE_OUT_TELEPHONY_TX`) from
     * [devices], or null when none is there. Both the downlink input and the
     * uplink output report [AudioDeviceInfo.TYPE_TELEPHONY], so only a sink
     * matches.
     */
    fun <T> telephonyOutput(devices: Iterable<T>, typeOf: (T) -> Int, isSink: (T) -> Boolean): T? =
        devices.firstOrNull { isSink(it) && typeOf(it) == AudioDeviceInfo.TYPE_TELEPHONY }

    /**
     * Picks the telephony downlink source (`AUDIO_DEVICE_IN_TELEPHONY_RX`) from
     * [devices], or null when none is there. Both the downlink input and the
     * uplink output report [AudioDeviceInfo.TYPE_TELEPHONY], so only a source
     * matches.
     */
    fun <T> telephonyInput(devices: Iterable<T>, typeOf: (T) -> Int, isSource: (T) -> Boolean): T? =
        devices.firstOrNull { isSource(it) && typeOf(it) == AudioDeviceInfo.TYPE_TELEPHONY }

    /**
     * Distinct sorted `AudioDeviceInfo` type integers from [devices], for logs
     * (no device names or addresses).
     */
    fun <T> deviceTypes(devices: Iterable<T>, typeOf: (T) -> Int): String =
        devices.map(typeOf).distinct().sorted().joinToString(",")

    /**
     * Whether a telephony-targeted track or recorder's [routedType] (from
     * `getRoutedDevice()`, null when not yet reported) didn't land on another
     * device like the speaker, earpiece or microphone.
     */
    fun routedToTelephonyOrUnknown(routedType: Int?): Boolean =
        routedType == null || routedType == AudioDeviceInfo.TYPE_TELEPHONY

    private fun routedType(record: AudioRecord): Int? = runCatching { record.routedDevice?.type }.getOrNull()

    private fun routedType(track: AudioTrack): Int? = runCatching { track.routedDevice?.type }.getOrNull()

    /**
     * Audio devices for [flags] (`GET_DEVICES_OUTPUTS` or `GET_DEVICES_INPUTS`)
     * from `AudioManager.getDevicesStatic` (no `Context` needed in the shell
     * process), falling back to [ShellContext]'s `AudioManager` if that hidden
     * static method isn't there.
     */
    @SuppressLint("PrivateApi", "DiscouragedPrivateApi", "SoonBlockedPrivateApi", "BlockedPrivateApi")
    private fun audioDevices(flags: Int): List<AudioDeviceInfo> {
        val staticList = runCatching {
            val method = AudioManager::class.java
                .getDeclaredMethod("getDevicesStatic", Int::class.javaPrimitiveType)
                .apply { isAccessible = true }
            @Suppress("UNCHECKED_CAST")
            (method.invoke(null, flags) as? Array<AudioDeviceInfo>)?.toList()
        }.getOrNull()
        if (staticList != null) return staticList
        val manager = runCatching {
            ShellContext.get().getSystemService(Context.AUDIO_SERVICE) as? AudioManager
        }.getOrNull()
        return manager?.getDevices(flags)?.toList().orEmpty()
    }

    private fun outputDevices(): List<AudioDeviceInfo> = audioDevices(AudioManager.GET_DEVICES_OUTPUTS)

    private fun inputDevices(): List<AudioDeviceInfo> = audioDevices(AudioManager.GET_DEVICES_INPUTS)

    /** A track playing into the call the [way] given, already playing. */
    @SuppressLint("PrivateApi", "DiscouragedPrivateApi")
    private fun uplinkTrack(way: Uplink): AudioTrack {
        val telephony = if (way == Uplink.ASSISTANT_TELEPHONY || way == Uplink.INCALL_MUSIC) {
            telephonyOutput(outputDevices(), AudioDeviceInfo::getType, AudioDeviceInfo::isSink)
                ?: error("no telephony output device")
        } else {
            null
        }
        val attrs = AudioAttributes.Builder().setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
        if (way == Uplink.INCALL_MUSIC) {
            attrs.setUsage(AudioAttributes.USAGE_MEDIA)
        } else {
            attrs.javaClass.getMethod("setSystemUsage", Int::class.javaPrimitiveType).invoke(attrs, USAGE_CALL_ASSISTANT)
        }
        val minBuf = AudioTrack.getMinBufferSize(RATE, AudioFormat.CHANNEL_OUT_MONO, AudioFormat.ENCODING_PCM_16BIT)
        val builder = AudioTrack.Builder()
            .setAudioAttributes(attrs.build())
            .setAudioFormat(format(AudioFormat.CHANNEL_OUT_MONO))
            .setBufferSizeInBytes(bufferBytes(minBuf))
        if (way == Uplink.REDIRECTED) {
            builder.javaClass.getMethod("setCallRedirectionMode", Int::class.javaPrimitiveType)
                .invoke(builder, CALL_REDIRECT_PSTN)
        }
        val track = builder.build()
        try {
            check(track.state == AudioTrack.STATE_INITIALIZED) { "not initialized" }
            if (telephony != null) {
                check(track.setPreferredDevice(telephony)) { "preferred telephony device refused" }
            }
            track.play()
            check(track.playState == AudioTrack.PLAYSTATE_PLAYING) { "didn't start playing" }
            if (telephony != null) {
                val routed = track.routedDevice
                check(routedToTelephonyOrUnknown(routed?.type)) {
                    "routed to device type ${routed?.type}, not telephony"
                }
            }
        } catch (e: Exception) {
            release(track)
            throw e
        }
        return track
    }

    /** A recording of the other party the [way] given, already recording. */
    // VOICE_DOWNLINK and VOICE_CALL are real sources for the shell user, but
    // the platform annotation only lists the ones apps may use (WrongConstant).
    @SuppressLint("PrivateApi", "DiscouragedPrivateApi", "MissingPermission", "WrongConstant")
    private fun downlinkRecord(way: Downlink): AudioRecord {
        val telephony = if (way == Downlink.DOWNLINK_TELEPHONY || way == Downlink.CALL_TELEPHONY) {
            telephonyInput(inputDevices(), AudioDeviceInfo::getType, AudioDeviceInfo::isSource)
                ?: error("no telephony input device")
        } else {
            null
        }
        val minBuf = AudioRecord.getMinBufferSize(RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT)
        val builder = AudioRecord.Builder()
            .setAudioFormat(format(AudioFormat.CHANNEL_IN_MONO))
            .setBufferSizeInBytes(bufferBytes(minBuf))
        if (telephony != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            runCatching { ShellContext.get() }.getOrNull()?.let { builder.setContext(it) }
        }
        when (way) {
            Downlink.REDIRECTED -> {
                val attrs = AudioAttributes.Builder()
                attrs.javaClass.getMethod("setInternalCapturePreset", Int::class.javaPrimitiveType)
                    .invoke(attrs, SOURCE_VOICE_DOWNLINK)
                builder.javaClass.getMethod("setAudioAttributes", AudioAttributes::class.java)
                    .invoke(builder, attrs.build())
                builder.javaClass.getMethod("setCallRedirectionMode", Int::class.javaPrimitiveType)
                    .invoke(builder, CALL_REDIRECT_PSTN)
            }
            Downlink.DOWNLINK, Downlink.DOWNLINK_TELEPHONY -> builder.setAudioSource(SOURCE_VOICE_DOWNLINK)
            Downlink.CALL, Downlink.CALL_TELEPHONY -> builder.setAudioSource(SOURCE_VOICE_CALL)
        }
        val record = builder.build()
        try {
            check(record.state == AudioRecord.STATE_INITIALIZED) { "not initialized" }
            if (telephony != null) {
                check(record.setPreferredDevice(telephony)) { "preferred telephony input refused" }
            }
            // A phone that won't start a recording leaves it stopped without a word.
            record.startRecording()
            check(record.recordingState == AudioRecord.RECORDSTATE_RECORDING) { "didn't start recording" }
            if (telephony != null) {
                val routed = record.routedDevice
                check(routedToTelephonyOrUnknown(routed?.type)) {
                    "routed to input device type ${routed?.type}, not telephony"
                }
            }
        } catch (e: Exception) {
            release(record)
            throw e
        }
        return record
    }

    private fun format(channels: Int): AudioFormat =
        AudioFormat.Builder().setSampleRate(RATE).setEncoding(AudioFormat.ENCODING_PCM_16BIT)
            .setChannelMask(channels).build()
}
