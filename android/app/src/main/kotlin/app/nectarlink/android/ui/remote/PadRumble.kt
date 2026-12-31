// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.content.Context
import android.media.AudioAttributes
import android.os.Build
import android.os.VibrationAttributes
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import android.view.InputDevice
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import app.nectarlink.android.core.Core
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.map
import java.util.concurrent.atomic.AtomicBoolean

/** How this phone's controller on the PC [pcId] vibrates now, 0 to 255 for the heavy and the light motor. */
internal data class PadRumble(val pcId: String, val strong: Int, val weak: Int) {
    /** How strongly the phone's one motor runs for both, 0 to 255. The light one is felt less. */
    val level: Int get() = maxOf(strong, weak * 2 / 3).coerceIn(0, 255)
}

/** A PC says it again every 250 ms while the controller vibrates: this long without, and it's over. */
internal const val RUMBLE_WITHOUT_NEWS_MS = 1_000L

/** Runs [motor] at each of [levels] as it changes, 0 to stop, and stops it when the PC goes quiet or this ends. */
internal suspend fun playRumble(levels: Flow<Int>, motor: (Int) -> Unit) {
    var now = 0
    fun set(level: Int) {
        if (level == now) return
        now = level
        motor(level)
    }
    try {
        levels.collectLatest { level ->
            set(level)
            if (level > 0) {
                delay(RUMBLE_WITHOUT_NEWS_MS)
                set(0)
            }
        }
    } finally {
        set(0)
    }
}

/**
 * Vibrates as games on [pcId] ask this phone's controller there to, while [on]: the attached controller
 * [controllerId] if it can, the phone otherwise. Returns whether it vibrates right now.
 */
@Composable
internal fun rememberPadRumble(core: Core, pcId: String, on: Boolean, controllerId: Int?): () -> Boolean {
    val context = LocalContext.current
    val running = remember { AtomicBoolean(false) }
    LaunchedEffect(core, pcId, on, controllerId) {
        if (!on) return@LaunchedEffect
        val vibrator = controllerId?.let(::controllerVibrator) ?: phoneVibrator(context) ?: return@LaunchedEffect
        playRumble(core.padRumble.filter { it.pcId == pcId }.map { it.level }) { level ->
            running.set(level > 0)
            // Some phones' services throw when they're asked too much of.
            runCatching { if (level > 0) vibrator.runAt(level) else vibrator.cancel() }
        }
    }
    return remember(running) { running::get }
}

private fun controllerVibrator(id: Int): Vibrator? {
    @Suppress("DEPRECATION")
    return InputDevice.getDevice(id)?.vibrator?.takeIf { it.hasVibrator() }
}

private fun phoneVibrator(context: Context): Vibrator? {
    val vibrator = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        context.getSystemService(VibratorManager::class.java)?.defaultVibrator
    } else {
        @Suppress("DEPRECATION")
        context.getSystemService(Vibrator::class.java)
    }
    return vibrator?.takeIf { it.hasVibrator() }
}

/** Runs at [level], 1 to 255, until told otherwise. */
private fun Vibrator.runAt(level: Int) {
    val effect = if (hasAmplitudeControl()) {
        VibrationEffect.createWaveform(longArrayOf(1_000), intArrayOf(level), 0)
    } else {
        // It only knows on and off: the weaker, the longer the gaps.
        val (run, gap) = rumblePulse(level)
        if (gap == 0L) VibrationEffect.createWaveform(longArrayOf(0, 1_000), 0) else VibrationEffect.createWaveform(longArrayOf(0, run, gap), 1)
    }
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        vibrate(effect, VibrationAttributes.createForUsage(VibrationAttributes.USAGE_MEDIA))
    } else {
        @Suppress("DEPRECATION")
        vibrate(effect, AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_GAME).build())
    }
}

/** How long a motor without strengths runs and rests, in ms, to feel like [level]. */
internal fun rumblePulse(level: Int): Pair<Long, Long> {
    val round = 40L
    val run = (round * level.coerceIn(1, 255) / 255).coerceAtLeast(10L)
    return run to round - run
}
