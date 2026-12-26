// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.content.Context
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.media.projection.MediaProjection
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import android.view.Display
import android.view.Surface
import android.view.WindowManager
import app.nectarlink.core.MirrorEndReason
import app.nectarlink.core.MirrorSendResult
import app.nectarlink.core.MirrorStream
import app.nectarlink.core.VideoPacketKind
import app.nectarlink.core.mirrorConfigCodec
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.max
import kotlin.math.min

/**
 * The screen as H.264 / H.265 / AV1 for a PC (docs/protocol/mirror.md): the projection
 * draws into the hardware encoder's input surface, and each encoded
 * picture goes straight to the stream. When the network is behind, the
 * stream drops pictures and this asks the encoder for a keyframe. Turning
 * the phone restarts the encoder at the new size.
 */
internal class ScreenEncoder(
    context: Context,
    private val projection: MediaProjection,
    private val stream: MirrorStream,
    private val maxSize: Int,
    private val fps: Int,
    private val bitrate: Int,
    preferredCodec: String = "h264",
    private val onEnded: () -> Unit,
) {
    private val context = context.applicationContext
    private val displays = context.getSystemService(DisplayManager::class.java)
    private val main = Handler(Looper.getMainLooper())
    private val codecName = selectCodec(preferredCodec)

    @Volatile private var running = true
    /** Why it was stopped ([stop]), for the phone's log. */
    @Volatile private var stoppedFor: MirrorEndReason? = null
    @Volatile private var keyframeWanted = false
    private val keyframeAsks = KeyframeAsks()
    private val resizeWanted = AtomicBoolean(false)
    private val recreateDisplayWanted = AtomicBoolean(false)
    private val displayState = VirtualDisplayState()
    @Volatile private var size: Size = screenSize()

    private data class Size(val width: Int, val height: Int, val dpi: Int)

    /** An encoder at [width] x [height], the screen's size or less if that's all it takes (#1225). */
    private data class Encoder(val name: String, val codec: MediaCodec, val surface: Surface, val width: Int, val height: Int)

    private val rotation = object : DisplayManager.DisplayListener {
        override fun onDisplayChanged(displayId: Int) {
            if (displayId != Display.DEFAULT_DISPLAY) return
            val now = screenSize()
            if (now.width != size.width || now.height != size.height) resizeWanted.set(true)
        }
        override fun onDisplayAdded(displayId: Int) {}
        override fun onDisplayRemoved(displayId: Int) {}
    }

    fun start() {
        displays.registerDisplayListener(rotation, main)
        Thread(::run, "screen-encoder").start()
    }

    /** Stops (the encoder thread ends and calls `onEnded`); [reason] goes to the phone's log. */
    fun stop(reason: MirrorEndReason = MirrorEndReason.STOPPED) {
        if (stoppedFor == null) stoppedFor = reason
        running = false
    }

    /** The PC needs a fresh start. */
    fun requestKeyframe() {
        keyframeWanted = true
    }

    private fun displayCallback(gen: Int) = object : VirtualDisplay.Callback() {
        override fun onPaused() {
            if (!running) return
            if (displayState.onPaused(gen, SystemClock.elapsedRealtime())) {
                Log.i(TAG, "virtual display paused")
            }
        }

        override fun onResumed() {
            if (!running) return
            if (displayState.onResumed(gen, SystemClock.elapsedRealtime())) {
                Log.i(TAG, "virtual display resumed; restarting capture")
                recreateDisplayWanted.set(true)
                resizeWanted.set(true)
            }
        }

        override fun onStopped() {
            if (!running || !displayState.isCurrent(gen)) return
            Log.i(TAG, "virtual display stopped")
            stop(MirrorEndReason.CAPTURE_ENDED)
        }
    }

    private fun run() {
        var display: VirtualDisplay? = null
        var failed = false
        try {
            while (running) {
                size = screenSize()
                resizeWanted.set(false)
                val recreateDisplay = recreateDisplayWanted.getAndSet(false)
                // Android 14+ forbids a second createVirtualDisplay on the same MediaProjection;
                // on older Android (e.g. Android 13, #1435), recreating the VirtualDisplay on
                // resume gives SurfaceFlinger a fresh display along with the new encoder surface.
                if (recreateDisplay && display != null && Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                    displayState.nextGeneration()
                    runCatching { display?.release() }
                    display = null
                }
                val active = encoder(size)
                try {
                    val current = display
                    if (current == null) {
                        val gen = displayState.nextGeneration()
                        display = try {
                            projection.createVirtualDisplay(
                                "Nectarlink", active.width, active.height, size.dpi,
                                DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, active.surface,
                                displayCallback(gen), main,
                            )
                        } catch (e: SecurityException) {
                            Log.w(TAG, "virtual display rejected by system", e)
                            stop(MirrorEndReason.CAPTURE_ENDED)
                            break
                        }
                        if (display == null) {
                            Log.w(TAG, "virtual display unavailable")
                            stop(MirrorEndReason.CAPTURE_ENDED)
                            break
                        }
                        displayState.resetFrameClock(SystemClock.elapsedRealtime())
                    } else {
                        current.resize(active.width, active.height, size.dpi)
                        current.surface = active.surface
                        displayState.endSurfaceSwap(SystemClock.elapsedRealtime())
                    }
                    if (!running) break
                    val closed = stream.send(
                        VideoPacketKind.CONFIG,
                        0u,
                        mirrorConfigCodec(active.name, active.width.toUInt(), active.height.toUInt(), 0u),
                    ) == MirrorSendResult.CLOSED || drain(active.codec)
                    if (closed) break
                } finally {
                    displayState.beginSurfaceSwap()
                    runCatching { display?.surface = null }
                    runCatching { active.codec.stop() }
                    runCatching { active.codec.release() }
                    active.surface.release()
                }
            }
        } catch (e: Exception) {
            Log.w(TAG, "screen sharing failed", e)
            failed = true
        } finally {
            running = false
            displayState.nextGeneration()
            main.post { displays.unregisterDisplayListener(rotation) }
            runCatching { display?.release() }
            // A stream the PC's side closed first keeps the reason the core logged.
            stream.endBecause(if (failed) MirrorEndReason.CAPTURE_FAILED else stoppedFor ?: MirrorEndReason.STOPPED)
            onEnded()
        }
    }

    /** Sends what the encoder makes until the size changes (false) or it's over (true). */
    private fun drain(codec: MediaCodec): Boolean {
        val info = MediaCodec.BufferInfo()
        // The parameter sets, sent again with each keyframe so the PC can
        // start from any of them.
        var parameters = ByteArray(0)
        while (running && !resizeWanted.get()) {
            if (keyframeWanted && keyframeAsks.take(SystemClock.elapsedRealtime())) {
                keyframeWanted = false
                codec.setParameters(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0) })
            }
            val index = codec.dequeueOutputBuffer(info, WAIT_US)
            if (index < 0) {
                if (displayState.checkStall(SystemClock.elapsedRealtime())) {
                    Log.w(TAG, "no screen frame produced for ${VirtualDisplayState.STALL_LOG_MS / 1000}s")
                }
                continue
            }
            val bytes = ByteArray(info.size)
            codec.getOutputBuffer(index)?.let { buffer ->
                buffer.position(info.offset)
                buffer.get(bytes)
            }
            codec.releaseOutputBuffer(index, false)
            if (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) return true
            if (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0) {
                parameters = bytes
                continue
            }
            if (bytes.isEmpty()) continue
            displayState.onFrame(SystemClock.elapsedRealtime())
            val key = info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0
            val result = stream.send(
                if (key) VideoPacketKind.KEYFRAME else VideoPacketKind.FRAME,
                info.presentationTimeUs.toULong(),
                if (key) parameters + bytes else bytes,
            )
            when (result) {
                // A video stream never drops without asking for a keyframe.
                MirrorSendResult.NEED_KEYFRAME, MirrorSendResult.DROPPED -> keyframeWanted = true
                MirrorSendResult.CLOSED -> return true
                // A keyframe got through: an ask still waiting on the interval is answered.
                MirrorSendResult.QUEUED -> if (key) keyframeWanted = false
            }
        }
        return !running
    }

    private fun createEncoder(name: String, size: Size): Encoder {
        val mime = mimeForCodec(name)
        val codec = MediaCodec.createEncoderByType(mime)
        val (width, height) = EncoderSize.fit(size.width, size.height, EncoderSize.limits(codec, mime))
        if (width != size.width || height != size.height) {
            Log.i(TAG, "${codec.name} can't take ${size.width}x${size.height}; sharing the screen at ${width}x$height")
        }
        val format = videoFormat(mime, width, height, bitrate, fps)
        var surface: Surface? = null
        try {
            codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
            surface = codec.createInputSurface()
            codec.start()
            return Encoder(name, codec, surface, width, height)
        } catch (error: Exception) {
            runCatching { surface?.release() }
            runCatching { codec.release() }
            throw error
        }
    }

    private fun encoder(size: Size): Encoder {
        if (codecName != "h264") {
            try {
                return createEncoder(codecName, size)
            } catch (error: Exception) {
                Log.i(TAG, "$codecName screen encoder unavailable; using H.264", error)
            }
        }
        return createEncoder("h264", size)
    }

    /** The screen's size scaled to fit `maxSize`, in multiples of 16 (what encoders like). */
    private fun screenSize(): Size {
        val (w, h, dpi) = computeScreenSize(context, maxSize)
        return Size(w, h, dpi)
    }

    companion object {
        private const val TAG = "ScreenEncoder"
        private const val WAIT_US = 50_000L
        private val hevcDecoderSupported by lazy(LazyThreadSafetyMode.PUBLICATION) {
            runCatching {
                hasHardwareCodec(codecEntries(), MediaFormat.MIMETYPE_VIDEO_HEVC, encoder = false)
            }.getOrDefault(false)
        }

        /** The video the encoder makes of the screen. */
        internal fun videoFormat(mime: String, width: Int, height: Int, bitrate: Int, fps: Int): MediaFormat =
            MediaFormat.createVideoFormat(mime, width, height).apply {
                setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
                setInteger(MediaFormat.KEY_BIT_RATE, bitrate)
                setInteger(MediaFormat.KEY_FRAME_RATE, fps)
                // Keyframes when the PC asks; a periodic one heals the rest.
                setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 10)
                // A still screen still sends now and then, so the PC isn't stale.
                setLong(MediaFormat.KEY_REPEAT_PREVIOUS_FRAME_AFTER, 100_000)
                // Real time, no reordering.
                setInteger(MediaFormat.KEY_PRIORITY, 0)
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    // The rate above only describes the stream: a 90 or 120 Hz screen would
                    // still have every frame encoded, up to twice what the PC asked for.
                    setFloat(MediaFormat.KEY_MAX_FPS_TO_ENCODER, fps.toFloat())
                    setInteger(MediaFormat.KEY_MAX_B_FRAMES, 0)
                }
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) setInteger(MediaFormat.KEY_LATENCY, 1)
                // What the PC assumes when it turns the picture into RGB.
                setInteger(MediaFormat.KEY_COLOR_STANDARD, MediaFormat.COLOR_STANDARD_BT709)
                setInteger(MediaFormat.KEY_COLOR_RANGE, MediaFormat.COLOR_RANGE_LIMITED)
                setInteger(MediaFormat.KEY_COLOR_TRANSFER, MediaFormat.COLOR_TRANSFER_SDR_VIDEO)
            }

        /** What choosing a codec needs to know of one of the phone's codecs. */
        data class CodecEntry(
            val name: String,
            val isEncoder: Boolean,
            val types: List<String>,
            /** Android's own word on it (Android 10 and later); null before. */
            val hardware: Boolean?,
        )

        private fun codecEntries(): List<CodecEntry> =
            android.media.MediaCodecList(android.media.MediaCodecList.REGULAR_CODECS).codecInfos.map { info ->
                CodecEntry(
                    name = info.name,
                    isEncoder = info.isEncoder,
                    types = info.supportedTypes.toList(),
                    hardware = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) info.isHardwareAccelerated else null,
                )
            }

        /**
         * Whether a hardware codec handles [mime]. Android ships software HEVC
         * and AV1 codecs too; sharing the screen through one is slow and
         * drains the battery, where the hardware H.264 one is smooth.
         */
        fun hasHardwareCodec(entries: List<CodecEntry>, mime: String, encoder: Boolean): Boolean =
            entries.any { entry ->
                entry.isEncoder == encoder &&
                    entry.types.any { it.equals(mime, ignoreCase = true) } &&
                    (entry.hardware ?: !isSoftwareName(entry.name))
            }

        private fun isSoftwareName(name: String): Boolean =
            name.startsWith("OMX.google.", ignoreCase = true) || name.startsWith("c2.android.", ignoreCase = true)

        fun mimeForCodec(name: String): String = when (name.lowercase()) {
            "h265", "hevc" -> MediaFormat.MIMETYPE_VIDEO_HEVC
            "av1" -> if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) "video/av01" else MediaFormat.MIMETYPE_VIDEO_AVC
            else -> MediaFormat.MIMETYPE_VIDEO_AVC
        }

        fun selectCodec(preferred: String = "h264"): String =
            selectCodec(preferred, runCatching { codecEntries() }.getOrDefault(emptyList()), Build.MODEL.orEmpty())

        /**
         * Phones whose H.265 screen arrives as blocks of colour above a small size (#1560):
         * the Redmi Note 12 Pro 4G. They share it as H.264.
         */
        private val BROKEN_HEVC_MODELS = setOf("2209116AG")

        /** [preferred] if a hardware encoder takes it and it works on this [model], otherwise H.264. */
        fun selectCodec(preferred: String, entries: List<CodecEntry>, model: String = ""): String {
            val want = preferred.lowercase()
            if (want != "h265" && want != "av1") return "h264"
            if (want == "h265" && model.uppercase() in BROKEN_HEVC_MODELS) return "h264"
            return if (hasHardwareCodec(entries, mimeForCodec(want), encoder = true)) want else "h264"
        }

        fun supportsHevcDecoder(): Boolean = hevcDecoderSupported

        fun computeScreenSize(context: Context, maxSize: Int): Triple<Int, Int, Int> {
            val windows = context.getSystemService(WindowManager::class.java)
            val (w, h) = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                windows.maximumWindowMetrics.bounds.let { it.width() to it.height() }
            } else {
                val metrics = android.util.DisplayMetrics()
                @Suppress("DEPRECATION")
                windows.defaultDisplay.getRealMetrics(metrics)
                metrics.widthPixels to metrics.heightPixels
            }
            val scale = min(1.0, maxSize.toDouble() / max(w, h))
            fun fit(v: Int) = max(16, ((v * scale) / 16).toInt() * 16)
            return Triple(fit(w), fit(h), context.resources.displayMetrics.densityDpi)
        }
    }
}
