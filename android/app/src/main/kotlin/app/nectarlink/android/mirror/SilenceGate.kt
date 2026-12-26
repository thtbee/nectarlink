// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

/**
 * Decides which 10 ms packets of the phone's sound are worth sending to a PC.
 * Raw 48 kHz stereo PCM is about 1.5 Mbit/s, silence included, so a phone
 * that plays nothing would keep the network busy for nothing. Like the PC's
 * own sound stream, it sends while there is sound and for half a second
 * after, so a word's tail and the gaps between songs' tracks come through
 * whole, then nothing until sound comes back. The PC plays silence when
 * packets stop and stamps the next packet by its time.
 */
class SilenceGate(private val tailPackets: Int = TAIL_PACKETS) {
    private var tail = 0

    /** Whether the last packet handed to [shouldSend] itself had sound (not just the quiet tail). */
    var lastPacketAudible: Boolean = false
        private set

    /** Whether to send [packet] (16-bit little-endian samples). */
    fun shouldSend(packet: ByteArray, length: Int = packet.size): Boolean {
        val audible = hasSound(packet, length)
        lastPacketAudible = audible
        if (audible) {
            tail = tailPackets
            return true
        }
        if (tail > 0) {
            tail--
            return true
        }
        return false
    }

    companion object {
        /** Half a second of 10 ms packets. */
        const val TAIL_PACKETS = 50

        /**
         * Samples this small count as silence: some phones add a bit of
         * dither or noise to an idle output, about -84 dBFS, well below hearing.
         */
        private const val QUIET = 2

        /** Whether any 16-bit little-endian sample in the first [length] bytes is louder than [QUIET]. */
        fun hasSound(packet: ByteArray, length: Int = packet.size): Boolean {
            var i = 0
            val end = length.coerceAtMost(packet.size) and 1.inv()
            while (i < end) {
                val sample = (packet[i].toInt() and 0xFF) or (packet[i + 1].toInt() shl 8)
                if (sample > QUIET || sample < -QUIET) return true
                i += 2
            }
            return false
        }
    }
}
