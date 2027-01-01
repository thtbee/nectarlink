// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import app.nectarlink.android.elevated.InputServer.diag

/** What the phone plays, recorded as the shell for the PC (a connection's first line `A`). */
internal object HelperSound {
    /** `AudioRecord.SUBMIX_FIXED_VOLUME`: locks `DEVICE_OUT_REMOTE_SUBMIX` to full fixed volume while recording. */
    internal const val SUBMIX_FIXED_VOLUME_TAG = "fixedVolume"

    /**
     * Ways [streamDeviceAudio] tries to open a `REMOTE_SUBMIX` recorder, in order.
     *
     * Tagging the capture attributes with [SUBMIX_FIXED_VOLUME_TAG] lets
     * Android's own `AudioRecord` call `IAudioService.forceRemoteSubmixFullVolume`
     * for `DEVICE_OUT_REMOTE_SUBMIX` alone while recording (released on stop,
     * release or process death), keeping the submix loud without pressing
     * `KEYCODE_VOLUME_UP` or changing the phone's own speaker or ringer volume
     * (#241, #1550).
     */
    internal enum class SubmixWay(
        /** Tagged [SUBMIX_FIXED_VOLUME_TAG]: `AudioRecord` keeps the submix at full volume itself. */
        val fixedVolume: Boolean,
    ) {
        /** Android 12+ shell context + `REMOTE_SUBMIX` attributes with `"fixedVolume"`. */
        SHELL_FIXED_VOLUME(fixedVolume = true),
        /** Android 12+ shell context + plain `REMOTE_SUBMIX` source. */
        SHELL_SOURCE(fixedVolume = false),
        /** `REMOTE_SUBMIX` attributes with `"fixedVolume"` (no shell context). */
        ATTRS_FIXED_VOLUME(fixedVolume = true),
        /** `REMOTE_SUBMIX` attributes without `"fixedVolume"` (no shell context). */
        ATTRS_PLAIN(fixedVolume = false),
        /** Legacy `AudioRecord(REMOTE_SUBMIX, ...)` constructor. */
        LEGACY_SOURCE(fixedVolume = false),
    }

    /** Ordered `REMOTE_SUBMIX` capture attempts for [sdk]. */
    internal fun submixWays(sdk: Int): List<SubmixWay> = buildList {
        if (sdk >= android.os.Build.VERSION_CODES.S) {
            add(SubmixWay.SHELL_FIXED_VOLUME)
            add(SubmixWay.SHELL_SOURCE)
        }
        add(SubmixWay.ATTRS_FIXED_VOLUME)
        add(SubmixWay.ATTRS_PLAIN)
        add(SubmixWay.LEGACY_SOURCE)
    }

    /**
     * Builds `AudioAttributes` for `REMOTE_SUBMIX` capture, optionally tagged
     * with [SUBMIX_FIXED_VOLUME_TAG] so `AudioRecord` locks the remote submix
     * itself to full fixed volume without touching any speaker or ring stream.
     */
    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi")
    internal fun buildSubmixAttributes(fixedVolume: Boolean): android.media.AudioAttributes {
        val attrBuilder = android.media.AudioAttributes.Builder()
        attrBuilder.javaClass
            .getMethod("setInternalCapturePreset", Int::class.javaPrimitiveType)
            .invoke(attrBuilder, android.media.MediaRecorder.AudioSource.REMOTE_SUBMIX)
        if (fixedVolume) {
            attrBuilder.javaClass
                .getMethod("addTag", String::class.java)
                .invoke(attrBuilder, SUBMIX_FIXED_VOLUME_TAG)
        }
        return attrBuilder.build()
    }

    /**
     * Tries each [SubmixWay] in [ways] until one opens and starts recording, and
     * says which one did ([onStarted]). Releases any recorder whose start fails so
     * no submix handle leaks.
     */
    internal fun <R> startSubmixRecorder(
        ways: List<SubmixWay>,
        open: (SubmixWay) -> R?,
        start: (R) -> Unit,
        release: (R) -> Unit,
        onAllFailed: (RuntimeException?) -> Unit = {},
        onStarted: (SubmixWay) -> Unit = {},
    ): R? {
        var failure: RuntimeException? = null
        for (way in ways) {
            val rec = open(way) ?: continue
            try {
                start(rec)
                onStarted(way)
                return rec
            } catch (e: RuntimeException) {
                failure = e
                runCatching { release(rec) }
            }
        }
        onAllFailed(failure)
        return null
    }

    /**
     * Captures internal device audio at 48 kHz 16-bit stereo PCM in the
     * `shell` process (`CAPTURE_AUDIO_OUTPUT` / `REMOTE_SUBMIX`) without a
     * MediaProjection prompt and streams 10 ms (1920-byte) frames until the
     * socket closes.
     */
    @android.annotation.SuppressLint("MissingPermission", "PrivateApi", "DiscouragedPrivateApi", "WrongConstant")
    fun streamDeviceAudio(out: java.io.OutputStream) {
        val rate = 48_000
        val channelMask = android.media.AudioFormat.CHANNEL_IN_STEREO
        val encoding = android.media.AudioFormat.ENCODING_PCM_16BIT
        val frameBytes = (rate / 100) * 2 * 2 // 1920 bytes = 10 ms
        val minBuf = maxOf(
            android.media.AudioRecord.getMinBufferSize(rate, channelMask, encoding),
            frameBytes * 4,
        )
        val format = android.media.AudioFormat.Builder()
            .setSampleRate(rate)
            .setChannelMask(channelMask)
            .setEncoding(encoding)
            .build()

        fun buildWithAttributes(shellContext: Boolean, fixedVolume: Boolean): android.media.AudioRecord? {
            if (shellContext && android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.S) return null
            val recBuilder = android.media.AudioRecord.Builder()
                .setAudioFormat(format)
                .setBufferSizeInBytes(minBuf)
            if (shellContext && android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.S) {
                recBuilder.setContext(ShellContext.get())
            }
            val setAttrs = recBuilder.javaClass.getMethod(
                "setAudioAttributes",
                android.media.AudioAttributes::class.java,
            )
            setAttrs.invoke(recBuilder, buildSubmixAttributes(fixedVolume))
            return recBuilder.build()
        }

        // With the shell's own context (Android 12+), as scrcpy does: without
        // one, startRecording throws inside AudioRecord on Android 17 (#518,
        // #1061). Fixed-volume attributes come first so the submix captures at
        // full scale without injecting volume keys (#241, #1550).
        // Nothing outside REMOTE_SUBMIX: any other source is the microphone,
        // and the PC asked for what the phone plays, not what it hears.
        fun openWay(way: SubmixWay): android.media.AudioRecord? = runCatching {
            val rec = when (way) {
                SubmixWay.SHELL_FIXED_VOLUME -> buildWithAttributes(shellContext = true, fixedVolume = true)
                SubmixWay.SHELL_SOURCE -> {
                    if (android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.S) {
                        null
                    } else {
                        android.media.AudioRecord.Builder()
                            .setContext(ShellContext.get())
                            .setAudioSource(android.media.MediaRecorder.AudioSource.REMOTE_SUBMIX)
                            .setAudioFormat(format)
                            .setBufferSizeInBytes(minBuf)
                            .build()
                    }
                }
                SubmixWay.ATTRS_FIXED_VOLUME -> buildWithAttributes(shellContext = false, fixedVolume = true)
                SubmixWay.ATTRS_PLAIN -> buildWithAttributes(shellContext = false, fixedVolume = false)
                SubmixWay.LEGACY_SOURCE -> android.media.AudioRecord(
                    android.media.MediaRecorder.AudioSource.REMOTE_SUBMIX,
                    rate,
                    channelMask,
                    encoding,
                    minBuf,
                )
            } ?: return@runCatching null
            if (rec.state == android.media.AudioRecord.STATE_INITIALIZED) {
                rec
            } else {
                rec.release()
                null
            }
        }.onFailure {
            if (way == SubmixWay.SHELL_FIXED_VOLUME || way == SubmixWay.SHELL_SOURCE) {
                System.err.println("device audio: no recorder with the shell's context ($way): $it")
            }
        }.getOrNull()

        var way: SubmixWay? = null
        val recorder = startSubmixRecorder(
            ways = submixWays(android.os.Build.VERSION.SDK_INT),
            open = ::openWay,
            start = { it.startRecording() },
            release = { it.release() },
            onAllFailed = { failure ->
                // Some phones can't capture the submix from here at all: the phone's
                // sound stays off and the screen still mirrors.
                failure?.let { System.err.println("device audio unavailable: $it") }
            },
            onStarted = { way = it },
        ) ?: return
        // Which way recorded, so a report of quiet sound on the PC shows it.
        diag("device audio: recording the submix with $way")
        // A way without the fixedVolume tag records at the submix's own volume, low by
        // default (#241): ask the audio service for what the tag has AudioRecord ask for.
        val fullVolume = if (way?.fixedVolume == false) holdSubmixFullVolume() else null
        try {
            val buf = ByteArray(frameBytes)
            while (true) {
                val n = recorder.read(buf, 0, buf.size)
                if (n <= 0) break
                out.write(buf, 0, n)
                out.flush()
            }
        } catch (_: java.io.IOException) {
            // Client disconnected.
        } catch (e: RuntimeException) {
            // Reading failed after all (#518): the phone's sound stops and
            // the screen still mirrors.
            System.err.println("device audio unavailable: $e")
        } finally {
            fullVolume?.let { runCatching { forceSubmixFullVolume(false, it) } }
            runCatching { recorder.stop() }
            runCatching { recorder.release() }
        }
    }

    /**
     * Keeps the remote submix alone at full volume while recording, the way
     * `AudioRecord` does for [SUBMIX_FIXED_VOLUME_TAG]: the audio service raises
     * only `DEVICE_OUT_REMOTE_SUBMIX` and lets go when told or when this process
     * ends. The phone's speaker and ringer stay where they are, which the volume
     * keys pressed before didn't do on every phone (#1550). The token to let go
     * with, or null when the call couldn't be made.
     */
    private fun holdSubmixFullVolume(): android.os.IBinder? {
        val token = android.os.Binder()
        return runCatching {
            forceSubmixFullVolume(true, token)
            token
        }.onFailure { diag("device audio: can't keep the submix at full volume: $it") }.getOrNull()
    }

    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi")
    private fun forceSubmixFullVolume(on: Boolean, token: android.os.IBinder) {
        val binder = Class.forName("android.os.ServiceManager")
            .getMethod("getService", String::class.java).invoke(null, "audio") as android.os.IBinder
        val audio = Class.forName("android.media.IAudioService\$Stub")
            .getMethod("asInterface", android.os.IBinder::class.java).invoke(null, binder)!!
        audio.javaClass
            .getMethod("forceRemoteSubmixFullVolume", Boolean::class.javaPrimitiveType, android.os.IBinder::class.java)
            .invoke(audio, on, token)
    }
}
