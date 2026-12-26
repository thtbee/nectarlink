// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

/** Checks on what the phone feeds its decoder of a PC's screen. */
object PcDecoderFeed {
    /**
     * Whether the PC's picture ([width] x [height], null when not known) is
     * now bigger on a side than the decoder was set up for: its input buffers
     * are sized for the old picture, so a keyframe can stop fitting (#968).
     */
    fun outgrew(decoderWidth: Int, decoderHeight: Int, width: Int?, height: Int?): Boolean {
        if (width == null || height == null) return false
        return width.coerceAtLeast(MIN_SIDE) > decoderWidth || height.coerceAtLeast(MIN_SIDE) > decoderHeight
    }

    /**
     * Whether packets were dropped between the last one fed ([lastSeq]) and
     * [seq]: the buffer in front of the decoder drops the oldest when it falls
     * behind. 0 is a packet that wasn't counted; an older or repeated one (the
     * last keyframe, sent again on subscribing) is no gap.
     */
    fun missed(lastSeq: Long, seq: Long): Boolean = lastSeq > 0 && seq > lastSeq + 1

    /** The smallest side the decoder is ever set up for. */
    const val MIN_SIDE = 64
}
