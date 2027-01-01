// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.MonitorSize
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import kotlin.math.roundToInt

/** This phone or tablet as one more monitor of a PC (#1908). */
internal object PcMonitor {
    /** What a PC offers that can make one for it. */
    const val CAPABILITY = "mirror.monitor.phone"

    /** Makes monitors on Windows. Not part of NectarLink. */
    const val DRIVER_PAGE = "https://github.com/VirtualDrivers/Virtual-Display-Driver"

    /** The longer side at most, as of any PC's picture here. */
    private const val MAX_SIDE = 2560

    /** The shorter side at least, as the PC takes it. */
    private const val MIN_SIDE = 320

    /**
     * The monitor for a [window] of this app: its shape, upright or sideways, with as many
     * lines on the shorter side as the picture quality ([resolution]) has, and never more
     * than there are. Fewer make everything on it larger.
     */
    fun of(window: IntSize, resolution: Int): MonitorSize? {
        val short = minOf(window.width, window.height)
        val long = maxOf(window.width, window.height)
        if (short <= 0) return null
        val scale = minOf(resolution.toFloat() / short, MAX_SIDE.toFloat() / long, 1f)
        // Video has even sides.
        fun side(pixels: Int) = (pixels * scale).roundToInt().coerceIn(MIN_SIDE, MAX_SIDE) / 2 * 2
        return MonitorSize(side(window.width), side(window.height))
    }
}

/** The choice to be a new monitor, above the screens the PC has. */
@Composable
internal fun PcMonitorCard(pcName: String, compact: Boolean, onClick: () -> Unit) {
    Surface(
        onClick = onClick,
        shape = MaterialTheme.shapes.medium,
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            Modifier.padding(horizontal = 12.dp, vertical = if (compact) 8.dp else 12.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(painterResource(NectarIcons.Desktop), contentDescription = null, modifier = Modifier.size(NectarIconSize.Md))
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(stringResource(R.string.pc_monitor_use), style = MaterialTheme.typography.labelLarge)
                if (!compact) {
                    Text(
                        stringResource(R.string.pc_monitor_use_text, pcName),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
    }
}
