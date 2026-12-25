// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.media.MediaCodec
import app.nectarlink.android.core.Core
import java.nio.ByteBuffer
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent

/**
 * A [VideoCodec] with no real decoder behind it. Each queued picture comes
 * out [latencyMs] after it went in, by [clock]; codec config makes no picture.
 */
internal class FakeVideoCodec(
    private val clock: () -> Long,
    var latencyMs: Long = 0,
    var inputCapacity: Int = 1 shl 16,
) : VideoCodec {
    class Queued(val data: ByteArray, val timeUs: Long, val flags: Int)

    private class Pending(val readyAt: Long, val timeUs: Long)

    /** Every input buffer queued, in order, empty ones included. */
    val queued = mutableListOf<Queued>()

    /** The timeUs of every picture rendered, in order. */
    val rendered = mutableListOf<Long>()

    /** When, by [clock], each picture was rendered. */
    val renderedAt = mutableListOf<Long>()

    /** The timeout of every dequeueInputBuffer call. */
    val inputTimeouts = mutableListOf<Long>()

    /** Every dequeueOutputBuffer call: one per drain while nothing is ready. */
    var outputDequeues = 0

    /** When, by [clock], each dequeueOutputBuffer call was made. */
    val outputDequeuedAt = mutableListOf<Long>()

    var inputAvailable = true
    var stopped = false
    var released = false

    private var inputBuffer: ByteBuffer? = null
    private val pending = ArrayDeque<Pending>()
    private val held = mutableMapOf<Int, Pending>()
    private var nextOutput = 0

    override fun dequeueInputBuffer(timeoutUs: Long): Int {
        inputTimeouts += timeoutUs
        return if (inputAvailable) 0 else MediaCodec.INFO_TRY_AGAIN_LATER
    }

    override fun getInputBuffer(index: Int): ByteBuffer =
        ByteBuffer.allocate(inputCapacity).also { inputBuffer = it }

    override fun queueInputBuffer(index: Int, offset: Int, size: Int, presentationTimeUs: Long, flags: Int) {
        val data = ByteArray(size)
        if (size > 0) {
            val buffer = checkNotNull(inputBuffer).duplicate()
            buffer.position(offset)
            buffer.get(data)
        }
        queued += Queued(data, presentationTimeUs, flags)
        if (size > 0 && flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0) {
            pending.addLast(Pending(clock() + latencyMs, presentationTimeUs))
        }
    }

    override fun dequeueOutputBuffer(timeoutUs: Long): Int {
        outputDequeues++
        outputDequeuedAt += clock()
        val next = pending.firstOrNull()
        if (next == null || next.readyAt > clock()) return MediaCodec.INFO_TRY_AGAIN_LATER
        pending.removeFirst()
        val index = nextOutput++
        held[index] = next
        return index
    }

    override fun releaseOutputBuffer(index: Int, render: Boolean) {
        val output = checkNotNull(held.remove(index))
        if (render) {
            rendered += output.timeUs
            renderedAt += clock()
        }
    }

    override fun stop() {
        stopped = true
    }

    override fun release() {
        released = true
    }
}

/** Packets as the PC sends them. */
internal object FakePackets {
    const val PC = "pc-1"

    /** An H.264 keyframe: SPS, PPS, then the IDR slice. */
    val sps = byteArrayOf(0, 0, 0, 1, 0x67, 0x42, 0x00, 0x1f)
    val pps = byteArrayOf(0, 0, 0, 1, 0x68, 0xce.toByte(), 0x3c, 0x80.toByte())
    val idrSlice = byteArrayOf(0, 0, 0, 1, 0x65, 0x88.toByte(), 0x84.toByte(), 0x00, 0x33)
    val h264Keyframe = sps + pps + idrSlice

    fun keyframe(seq: Long, timeUs: Long = seq * 1_000, configSeq: Long = 0, data: ByteArray = h264Keyframe) =
        Core.PcMirrorPacket(
            pcId = PC,
            keyframe = true,
            timeUs = timeUs,
            data = data,
            configSeq = configSeq,
            seq = seq,
        )

    fun delta(seq: Long, timeUs: Long = seq * 1_000, configSeq: Long = 0) =
        Core.PcMirrorPacket(
            pcId = PC,
            keyframe = false,
            timeUs = timeUs,
            data = byteArrayOf(0, 0, 0, 1, 0x41, 0x9a.toByte(), seq.toByte()),
            configSeq = configSeq,
            seq = seq,
        )
}

/**
 * One [DecoderSession] on a [FakeVideoCodec], run on [scope]'s virtual clock
 * the way the view runs it.
 */
@OptIn(ExperimentalCoroutinesApi::class)
internal class DecoderHarness(
    private val scope: TestScope,
    h264: Boolean = true,
    since: Long = -1,
    wantedDisplay: Int? = null,
    latencyMs: Long = 0,
) {
    val now: Long get() = scope.testScheduler.currentTime
    val codec = FakeVideoCodec({ now }, latencyMs)
    val packets = MutableSharedFlow<Core.PcMirrorPacket>(extraBufferCapacity = 64)
    val keyframeRequests = mutableListOf<Long>()
    var latestKeyframe: Core.PcMirrorPacket? = null
    var surfaceValid = true
    var outgrown = false
    var firstFrames = 0
    var failure: Throwable? = null
    var running = false
        private set

    val session = DecoderSession(
        codec = codec,
        pcId = FakePackets.PC,
        h264 = h264,
        since = since,
        wantedDisplay = wantedDisplay,
        surfaceValid = { surfaceValid },
        outgrown = { outgrown },
        requestKeyframe = { keyframeRequests += now },
        clock = { now },
    )

    private var job: Job? = null

    /** Starts the session and lets it subscribe. */
    fun start() {
        running = true
        job = scope.backgroundScope.launch {
            try {
                session.run(packets, { latestKeyframe }) { firstFrames++ }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Throwable) {
                failure = e
            } finally {
                running = false
            }
        }
        scope.runCurrent()
    }

    /** Sends [packet] and runs what it sets off at once. */
    fun send(packet: Core.PcMirrorPacket) {
        check(packets.tryEmit(packet))
        scope.runCurrent()
    }

    /** Lets [ms] of virtual time pass. */
    fun advance(ms: Long) {
        scope.advanceTimeBy(ms)
        scope.runCurrent()
    }

    /** Stops the session the way the view does: cancel it, then close it. */
    fun stop() {
        job?.cancel()
        scope.runCurrent()
        session.close()
    }
}
