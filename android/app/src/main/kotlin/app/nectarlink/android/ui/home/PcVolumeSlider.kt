// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import androidx.compose.material3.Slider
import androidx.compose.material3.SliderColors
import androidx.compose.material3.SliderDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import app.nectarlink.android.R
import kotlinx.coroutines.delay
import kotlin.math.roundToInt

/**
 * A PC's volume while someone sets it. The PC reports the new level a moment after it was
 * sent, longer over a relay: until then the value let go of stays, so the slider doesn't
 * fall back to the old one and up again.
 */
@Stable
internal class PcVolumeState {
    private var dragging by mutableStateOf<Float?>(null)
    var released by mutableStateOf<Int?>(null)
        private set
    private var lastSent: Int? = null

    fun shown(reported: Int): Float = (dragging ?: released?.toFloat() ?: reported.toFloat()).coerceIn(0f, 100f)

    /** The thumb moved to [value]: the level to send, or null when it's still the same step. */
    fun drag(value: Float): Int? {
        dragging = value
        val step = value.roundToInt()
        if (step == lastSent) return null
        lastSent = step
        return step
    }

    /** Let go: the level to keep showing. */
    fun release(): Int? {
        val level = dragging?.roundToInt()
        dragging = null
        released = level
        lastSent = null
        return level
    }

    /** The PC reported [level]. */
    fun reported(level: Int) {
        if (released == level) released = null
    }

    /** It never came to it (another change won): show what the PC says. */
    fun giveUp() {
        released = null
    }
}

@Composable
internal fun rememberPcVolumeState(reported: Int): PcVolumeState {
    val state = remember { PcVolumeState() }
    LaunchedEffect(reported) { state.reported(reported) }
    LaunchedEffect(state.released) {
        if (state.released != null) {
            delay(RELEASE_HOLD_MS)
            state.giveUp()
        }
    }
    return state
}

private const val RELEASE_HOLD_MS = 1_000L

/**
 * A PC's volume slider. [live] sends each step while it moves; without it, only where it's let go.
 * [label] is what it sets the volume of, and [valueText] its level in words, both for TalkBack.
 */
@Composable
internal fun PcVolumeSlider(
    state: PcVolumeState,
    reported: Int,
    onSet: (Int) -> Unit,
    modifier: Modifier = Modifier,
    live: Boolean = true,
    colors: SliderColors = SliderDefaults.colors(),
    label: String = stringResource(R.string.pc_audio_volume),
    valueText: String? = null,
) {
    Slider(
        value = state.shown(reported),
        onValueChange = { value ->
            val step = state.drag(value)
            if (live && step != null) onSet(step)
        },
        onValueChangeFinished = {
            val level = state.release()
            if (!live && level != null) onSet(level)
        },
        valueRange = 0f..100f,
        colors = colors,
        modifier = modifier.semantics {
            contentDescription = label
            if (valueText != null) stateDescription = valueText
        },
    )
}
