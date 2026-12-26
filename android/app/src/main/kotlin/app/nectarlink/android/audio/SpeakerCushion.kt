// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.audio

/**
 * How much of a PC's sound the phone keeps waiting, from the buffer setting
 * (#321, #600). A Wi-Fi stall empties the low-latency track (a click), and
 * the burst that follows it used to be cut down to the buffer (a skip), so
 * the next small delay emptied it again. Now a burst of up to
 * [QUEUE_FACTOR] times the buffer is kept, and after the track runs dry it
 * waits for a whole buffer before playing on.
 */
internal object SpeakerCushion {
    /** The most that may wait, in buffers: the bound on the delay a burst adds. */
    const val QUEUE_FACTOR = 3

    /** Beyond the buffer, how long a refill may wait for sound that doesn't come. */
    private const val REFILL_GRACE_MS = 20

    /** [ms] of 16-bit sound, in whole frames. */
    fun bytes(sampleRate: Int, channels: Int, ms: Int): Int = (sampleRate.toLong() * ms / 1000 * channels * 2).toInt()

    /** The most sound that may wait to play; the oldest goes beyond it. */
    fun mostQueuedBytes(sampleRate: Int, channels: Int, bufferMs: Int): Int =
        bytes(sampleRate, channels, bufferMs * QUEUE_FACTOR)

    /** What's gathered before playing, at the start and after the track ran dry. */
    fun refillBytes(sampleRate: Int, channels: Int, bufferMs: Int): Int = bytes(sampleRate, channels, bufferMs)

    /** How long a refill waits at most. */
    fun refillWaitMs(bufferMs: Int): Int = bufferMs + REFILL_GRACE_MS

    /** Whether the track ran dry since [seen] underruns were counted. */
    fun ranDry(seen: Int, now: Int): Boolean = now > seen
}
