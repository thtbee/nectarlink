// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.annotation.StringRes
import androidx.compose.runtime.Immutable
import app.nectarlink.android.R
import org.json.JSONException
import org.json.JSONObject
import kotlin.math.roundToInt

/** The parts of the pad that can be moved, resized and hidden, each on its own. */
internal enum class PadPart(
    val saved: String,
    /** What it's called on every controller; for the others there's [title]. */
    val print: String = "",
    @StringRes val title: Int = 0,
) {
    LT("lt", "LT"),
    LB("lb", "LB"),
    RB("rb", "RB"),
    RT("rt", "RT"),
    BACK("back", "Back"),
    GUIDE("home", "Home"),
    START("start", "Start"),
    DPAD("dpad", title = R.string.gamepad_dpad),

    /** A B X Y, which stay together: a thumb slides from one to the next. */
    FACES("faces", "A B X Y"),
    LEFT_STICK("left_stick", title = R.string.gamepad_left_stick),
    RIGHT_STICK("right_stick", title = R.string.gamepad_right_stick),
}

/** What a part's place is counted from, sideways. */
internal enum class PadEdge(val saved: String) { LEFT("left"), MIDDLE("middle"), RIGHT("right") }

/**
 * Where somebody put a part: its middle, [x] in from the edge it's nearest to (or right of the
 * middle) and [y] up from the bottom, both in dp of the usual phone. [PadLayout] makes a place on
 * this screen of it, as it does with the usual ones: past the camera, and on a tablet as high as the
 * hands are.
 */
@Immutable
internal data class PadPlace(val from: PadEdge, val x: Float, val y: Float)

/** What somebody changed about one part. [size] is in percent of the usual one. */
@Immutable
internal data class PadTweak(val place: PadPlace? = null, val size: Int = 100, val hidden: Boolean = false) {
    val isNone: Boolean get() = place == null && size == 100 && !hidden
}

/** The pad as somebody arranged it: only what differs from the usual one. */
@Immutable
internal data class PadArrangement(val tweaks: Map<PadPart, PadTweak> = emptyMap()) {
    val isUsual: Boolean get() = tweaks.isEmpty()

    operator fun get(part: PadPart): PadTweak = tweaks[part] ?: NONE

    fun with(part: PadPart, tweak: PadTweak): PadArrangement =
        PadArrangement(if (tweak.isNone) tweaks - part else tweaks + (part to tweak))

    /** As it's saved, and as it is in a settings file; empty for the usual pad. */
    fun write(): String {
        if (isUsual) return ""
        val parts = JSONObject()
        for (part in PadPart.entries) {
            val tweak = tweaks[part] ?: continue
            val saved = JSONObject()
            tweak.place?.let { saved.put("from", it.from.saved).put("x", tenths(it.x)).put("y", tenths(it.y)) }
            if (tweak.size != 100) saved.put("size", tweak.size)
            if (tweak.hidden) saved.put("hidden", true)
            parts.put(part.saved, saved)
        }
        return JSONObject().put("parts", parts).toString()
    }

    companion object {
        val USUAL = PadArrangement()
        private val NONE = PadTweak()

        /** The sizes a part can have, in percent, and how far one step goes. */
        val SIZES = 70..150
        const val SIZE_STEP = 10

        /** No screen is further across than this, in dp. */
        private const val FURTHEST = 4_000f

        private fun tenths(value: Float): Double = (value * 10f).roundToInt() / 10.0

        /** What [write] made, or null for anything else. A part or a value this version doesn't know is left out. */
        fun read(text: String): PadArrangement? {
            if (text.isEmpty()) return USUAL
            val parts = try {
                JSONObject(text).getJSONObject("parts")
            } catch (_: JSONException) {
                return null
            }
            var read = USUAL
            for (part in PadPart.entries) {
                val saved = parts.optJSONObject(part.saved) ?: continue
                val from = PadEdge.entries.firstOrNull { it.saved == saved.optString("from") }
                val x = saved.optDouble("x").toFloat()
                val y = saved.optDouble("y").toFloat()
                val place = if (from != null && x.isFinite() && y.isFinite()) {
                    PadPlace(from, x.coerceIn(-FURTHEST, FURTHEST), y.coerceIn(-FURTHEST, FURTHEST))
                } else {
                    null
                }
                val size = saved.optInt("size", 100).coerceIn(SIZES)
                read = read.with(part, PadTweak(place, size, saved.optBoolean("hidden", false)))
            }
            return read
        }
    }
}
