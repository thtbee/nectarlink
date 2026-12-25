// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalView

/** PC-to-phone only. Match fractional refresh rates such as 89.91 Hz. */
internal class ScreenFrameRates(refreshRates: List<Float>) {
    val highRefreshRate = refreshRates.filter { it.isFinite() && it >= 89.5f }.minOrNull()
    val choices = if (highRefreshRate != null) SCREEN_FRAME_RATES else SCREEN_FRAME_RATES.filter { it <= 60 }

    // A different display can be active when a saved preference or a dialog is restored.
    fun effective(requested: Int): Int =
        if (requested in SCREEN_FRAME_RATES) requested.coerceAtMost(choices.last()) else DEFAULT_SCREEN_FRAME_RATE
}

@Composable
internal fun rememberScreenFrameRates(): ScreenFrameRates {
    val display = LocalView.current.display
    return remember(display, LocalConfiguration.current) {
        // Offering a faster stream should never require a change of screen resolution.
        val current = display?.mode ?: return@remember ScreenFrameRates(emptyList())
        val rates = display.supportedModes.filter {
            it.physicalWidth == current.physicalWidth && it.physicalHeight == current.physicalHeight
        }.map { it.refreshRate }
        ScreenFrameRates(rates)
    }
}
