// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.media.MediaFormat
import app.nectarlink.android.core.Device
import app.nectarlink.core.DeckLayout
import app.nectarlink.core.DeckState
import app.nectarlink.core.Link

/** What [PcMirrorView] reads of its PC. */
internal data class PcViewInfo(
    val sendsSound: Boolean,
    val canWake: Boolean,
    val online: Boolean,
    /** Connected over Bluetooth alone, which carries no controller. */
    val onlyBluetooth: Boolean,
    val deckLayout: DeckLayout?,
    val deckState: DeckState?,
    val takesPen: Boolean,
    val takesGamepad: Boolean,
    /** The PC's system ("windows", "linux", "macos"), for the pen hint. */
    val os: String,
) {
    companion object {
        fun of(pc: Device?, showDeckControls: Boolean): PcViewInfo = PcViewInfo(
            sendsSound = pc?.has(PcViewerSound.CAPABILITY) == true,
            canWake = pc?.canWake == true,
            online = pc?.online == true,
            onlyBluetooth = (pc?.link as? Link.Online)?.bluetooth == true,
            deckLayout = if (showDeckControls) pc?.deckLayout else null,
            deckState = if (showDeckControls) pc?.deckState else null,
            takesPen = pc?.has(PenMath.FEATURE) == true,
            takesGamepad = pc?.has("input.gamepad") == true,
            os = pc?.os.orEmpty(),
        )
    }
}

/** What [PcMirrorView] asks the PC to stream: the longest side and the bitrate. */
internal data class PcMirrorStreamParams(val maxSize: Int, val bitrate: Int) {
    companion object {
        /** For a resolution (its short side: 480, 720, 1080, 1440) at [frameRate] fps. */
        fun of(resolution: Int, frameRate: Int): PcMirrorStreamParams {
            val maxSize = when (resolution) {
                480 -> 854
                1080 -> 1920
                1440 -> 2560
                else -> 1280
            }
            val baseBitrate = when (resolution) {
                480 -> 2_000_000
                1080 -> 8_000_000
                1440 -> 12_000_000
                else -> 4_000_000
            }
            val bitrate = when {
                frameRate > 60 -> (baseBitrate * 2).coerceAtMost(20_000_000)
                frameRate > 30 -> baseBitrate * 3 / 2
                else -> baseBitrate
            }
            return PcMirrorStreamParams(maxSize, bitrate)
        }

        /** The decoder's MIME type for the stream's codec ("h264", "h265", "av1"). */
        fun decoderMime(codec: String): String = when (codec) {
            "h265" -> MediaFormat.MIMETYPE_VIDEO_HEVC
            "av1" -> "video/av01"
            else -> MediaFormat.MIMETYPE_VIDEO_AVC
        }
    }
}
