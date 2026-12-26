// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.media.MediaCodec
import android.media.MediaFormat
import android.os.Build
import android.view.Surface
import app.nectarlink.android.core.Core
import java.nio.ByteBuffer
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.onSubscription
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** The calls a [DecoderSession] makes on its video decoder, so tests can pass a fake. */
internal interface VideoCodec {
    fun dequeueInputBuffer(timeoutUs: Long): Int
    fun getInputBuffer(index: Int): ByteBuffer?
    fun queueInputBuffer(index: Int, offset: Int, size: Int, presentationTimeUs: Long, flags: Int)

    /** An output buffer's index, or a negative `MediaCodec.INFO_*` value. */
    fun dequeueOutputBuffer(timeoutUs: Long): Int
    fun releaseOutputBuffer(index: Int, render: Boolean)
    fun stop()
    fun release()
}

/** A [VideoCodec] over a real [MediaCodec]. */
internal class MediaCodecVideoCodec(private val codec: MediaCodec) : VideoCodec {
    // One for the whole stream: it's only touched under the session's codec lock.
    private val bufferInfo = MediaCodec.BufferInfo()

    override fun dequeueInputBuffer(timeoutUs: Long): Int = codec.dequeueInputBuffer(timeoutUs)

    override fun getInputBuffer(index: Int): ByteBuffer? = codec.getInputBuffer(index)

    override fun queueInputBuffer(index: Int, offset: Int, size: Int, presentationTimeUs: Long, flags: Int) {
        codec.queueInputBuffer(index, offset, size, presentationTimeUs, flags)
    }

    override fun dequeueOutputBuffer(timeoutUs: Long): Int = codec.dequeueOutputBuffer(bufferInfo, timeoutUs)

    override fun releaseOutputBuffer(index: Int, render: Boolean) {
        codec.releaseOutputBuffer(index, render)
    }

    override fun stop() {
        codec.stop()
    }

    override fun release() {
        codec.release()
    }
}

/**
 * One decoder of a PC's screen, bound to one surface for one stream
 * generation. It owns the codec: it queues the PC's packets into it, drains
 * its output onto the surface, and asks the PC for keyframes when the picture
 * can't go on without one. The view starts it, and restarts it or moves to the
 * software decoder when it fails.
 */
internal class DecoderSession(
    private val codec: VideoCodec,
    private val pcId: String,
    /** H.264 keyframes carry their SPS and PPS, which some decoders want queued apart. */
    private val h264: Boolean,
    /** The config seq a screen switch waits past, or -1 when not switching. */
    private val since: Long,
    /** The screen a switch waits for, when known. */
    private val wantedDisplay: Int?,
    private val surfaceValid: () -> Boolean,
    /** Whether the PC's picture is now bigger than the decoder was set up for. */
    private val outgrown: () -> Boolean,
    private val requestKeyframe: () -> Unit,
    /** Milliseconds on a monotonic clock. */
    private val clock: () -> Long,
) {
    private val codecLock = Any()
    private val rendered = AtomicBoolean(false)
    private val gateStart = clock()
    private var needKeyframe = since >= 0
    private var askedKeyframe = false
    private var lastSeq = 0L

    /** When a packet last went in, or the session started on its surface. */
    @Volatile
    private var lastActivity = gateStart

    /** Wakes a backed-off drainer when a packet goes in. */
    private val wakes = Channel<Unit>(Channel.CONFLATED)

    // Pictures queued into the codec and pictures drained from it, under codecLock.
    private var framesQueued = 0L
    private var framesDrained = 0L

    /**
     * Feeds [packets] (with [latestKeyframe] first, once subscribed, so none is
     * missed in between) until cancelled or the decoder fails. [onRendered]
     * runs once, when the first frame reaches the surface.
     */
    suspend fun run(
        packets: SharedFlow<Core.PcMirrorPacket>,
        latestKeyframe: () -> Core.PcMirrorPacket?,
        onRendered: suspend () -> Unit,
    ): Unit = coroutineScope {
        // Output drainer, so frames the decoder finishes after their packet still reach the
        // surface: every 12 ms while packets come, backing off while the PC's screen is still.
        val drainJob = launch {
            while (isActive && surfaceValid()) {
                if (drainOutputs()) onRendered()
                // A wake left by a packet that the idle time below already counts.
                wakes.tryReceive()
                val wait = drainWait(clock() - lastActivity, owesFrames())
                if (wait <= DRAIN_MS) {
                    delay(wait)
                } else if (withTimeoutOrNull(wait) { wakes.receive() } != null) {
                    // A packet went in while backed off: drain 12 ms after it.
                    delay(DRAIN_MS)
                }
            }
        }

        // Keyframe retry watchdog until the first frame is rendered on screen.
        val watchdogJob = launch {
            delay(KEYFRAME_RETRY_MS)
            while (isActive && !rendered.get()) {
                requestKeyframe()
                delay(KEYFRAME_RETRY_MS)
            }
        }

        try {
            packets
                .onSubscription { latestKeyframe()?.let { emit(it) } }
                .collect { packet ->
                    if (packet.pcId != pcId || !surfaceValid()) return@collect
                    // Packets dropped while this fell behind: the next ones lean on
                    // them, so wait for a keyframe rather than show a smeared picture.
                    if (PcDecoderFeed.missed(lastSeq, packet.seq)) {
                        needKeyframe = true
                        askedKeyframe = false
                    }
                    lastSeq = maxOf(lastSeq, packet.seq)
                    if (!admit(packet)) return@collect
                    val first = queuePacket(packet)
                    lastActivity = clock()
                    wakes.trySend(Unit)
                    if (first) onRendered()
                }
        } finally {
            watchdogJob.cancel()
            drainJob.cancel()
        }
    }

    /** Stops and releases the codec. */
    fun close() {
        synchronized(codecLock) {
            runCatching { codec.stop() }
            runCatching { codec.release() }
        }
    }

    private fun admit(packet: Core.PcMirrorPacket): Boolean {
        val waited = clock() - gateStart
        if (!ScreenSwipeMath.freshPacket(packet.configSeq, since, waited, packet.display, wantedDisplay)) {
            return false
        }
        if (needKeyframe) {
            if (!packet.keyframe) {
                if (!askedKeyframe) {
                    askedKeyframe = true
                    requestKeyframe()
                }
                return false
            }
            needKeyframe = false
        }
        return true
    }

    private fun queueRaw(bytes: ByteArray, timeUs: Long, flags: Int): Boolean = synchronized(codecLock) {
        val inIdx = codec.dequeueInputBuffer(INPUT_TIMEOUT_US)
        if (inIdx < 0) return false
        val inBuf = codec.getInputBuffer(inIdx)
        if (inBuf != null && bytes.size <= inBuf.capacity()) {
            inBuf.clear()
            inBuf.put(bytes)
            codec.queueInputBuffer(inIdx, 0, bytes.size, timeUs, flags)
            if ((flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG) == 0) framesQueued++
            return true
        } else {
            codec.queueInputBuffer(inIdx, 0, 0, 0L, 0)
            // Asking for another keyframe wouldn't help: it won't fit either.
            if (inBuf != null && outgrown()) throw DecoderOutgrown()
            return false
        }
    }

    /** Renders every output the codec has ready; true when that was the first frame. */
    private fun drainOutputs(): Boolean {
        var newlyRendered = false
        synchronized(codecLock) {
            while (surfaceValid()) {
                val outIdx = codec.dequeueOutputBuffer(0L)
                if (outIdx >= 0) {
                    codec.releaseOutputBuffer(outIdx, true)
                    framesDrained++
                    if (rendered.compareAndSet(false, true)) {
                        newlyRendered = true
                    }
                } else if (outIdx == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                    continue
                } else {
                    break
                }
            }
        }
        return newlyRendered
    }

    /** Whether the codec still owes a picture for a packet queued into it. */
    private fun owesFrames(): Boolean = synchronized(codecLock) { framesQueued > framesDrained }

    private fun queuePacket(packet: Core.PcMirrorPacket): Boolean {
        if (packet.keyframe && h264) {
            val split = extractH264CodecConfig(packet.data)
            if (split != null) {
                val (csd, idrSlice) = split
                queueRaw(csd, packet.timeUs, MediaCodec.BUFFER_FLAG_CODEC_CONFIG)
                drainOutputs()
                if (!queueRaw(idrSlice, packet.timeUs, MediaCodec.BUFFER_FLAG_KEY_FRAME)) lostOne()
                return drainOutputs()
            }
        }
        val flags = if (packet.keyframe) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0
        if (!queueRaw(packet.data, packet.timeUs, flags)) lostOne()
        return drainOutputs()
    }

    /** A packet didn't go in: the next ones lean on it, so they wait for a keyframe too. */
    private fun lostOne() {
        needKeyframe = true
        askedKeyframe = true
        requestKeyframe()
    }

    companion object {
        /** How often the output drainer runs while packets come. */
        const val DRAIN_MS = 12L

        /** The longest the output drainer sleeps while the PC's screen is still. */
        const val DRAIN_MAX_MS = 1_000L

        /**
         * How long after the last packet the drainer keeps to [DRAIN_MS] while
         * the codec owes a picture. Past it the codec is taken to have dropped
         * the picture, or to hold it until the next input, and the drainer backs off.
         */
        const val OWED_HOLD_MAX_MS = 1_000L

        /** How long to wait for a first frame before asking the PC for a keyframe again. */
        const val KEYFRAME_RETRY_MS = 1_500L

        /** How long queueing a packet waits for a free input buffer. */
        const val INPUT_TIMEOUT_US = 10_000L

        /**
         * The output drainer's wait after a drain made [idleMs] after the last
         * packet went in (or the session started): [DRAIN_MS] while packets come
         * or the codec [owesFrames] (for up to [OWED_HOLD_MAX_MS]), then 24, 48,
         * 96 ms and so on, up to [DRAIN_MAX_MS].
         */
        fun drainWait(idleMs: Long, owesFrames: Boolean = false): Long {
            if (idleMs < DRAIN_MS) return DRAIN_MS
            if (owesFrames && idleMs < OWED_HOLD_MAX_MS) return DRAIN_MS
            if (idleMs >= DRAIN_MAX_MS) return DRAIN_MAX_MS
            return (java.lang.Long.highestOneBit(idleMs / DRAIN_MS) * 2 * DRAIN_MS).coerceAtMost(DRAIN_MAX_MS)
        }

        /**
         * Creates a [mime] decoder for a [width] x [height] picture, binds it to
         * [surface] and starts it, asking for low latency where the decoder takes
         * it. The decoder is released again if any of that fails.
         */
        suspend fun openCodec(
            mime: String,
            width: Int,
            height: Int,
            surface: Surface,
            preferSoftware: Boolean,
        ): VideoCodec {
            val created = createVideoDecoder(mime, preferSoftware = preferSoftware)
            try {
                currentCoroutineContext().ensureActive()
                val lowLatencyFormat = MediaFormat.createVideoFormat(mime, width, height).apply {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                        setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
                    }
                    setInteger(MediaFormat.KEY_PRIORITY, 0)
                }
                try {
                    created.configure(lowLatencyFormat, surface, null, 0)
                } catch (_: Throwable) {
                    currentCoroutineContext().ensureActive()
                    runCatching { created.reset() }
                    val plainFormat = MediaFormat.createVideoFormat(mime, width, height)
                    created.configure(plainFormat, surface, null, 0)
                }
                currentCoroutineContext().ensureActive()
                created.start()
            } catch (e: Throwable) {
                runCatching { created.stop() }
                runCatching { created.release() }
                throw e
            }
            return MediaCodecVideoCodec(created)
        }
    }
}
