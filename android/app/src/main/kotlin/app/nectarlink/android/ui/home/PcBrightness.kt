// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.core.PcBacklight
import kotlin.math.roundToInt

/**
 * Follows the screens of PC [pcId] for as long as this is on show. Null until the PC has said
 * which ones it can set, empty when it can set none.
 */
@Composable
internal fun rememberPcBacklights(pcId: String): List<PcBacklight>? {
    val core = (LocalContext.current.applicationContext as? NectarlinkApplication)?.core ?: return null
    LifecycleStartEffect(pcId) {
        core.watchPcBacklights(pcId, true)
        onStopOrDispose { core.watchPcBacklights(pcId, false) }
    }
    val all by core.pcBacklights.collectAsStateWithLifecycle()
    return all[pcId]
}

/** A slider for each of the PC's screens, with its name when there are several. */
@Composable
internal fun PcBrightnessSliders(
    displays: List<PcBacklight>,
    onSet: (display: String, brightness: Int) -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(modifier = modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        for (display in displays) {
            key(display.id) {
                PcBrightnessSlider(display, alone = displays.size == 1) { onSet(display.id, it) }
            }
        }
    }
}

@Composable
private fun PcBrightnessSlider(display: PcBacklight, alone: Boolean, onSet: (Int) -> Unit) {
    val name = when {
        alone -> stringResource(R.string.home_item_brightness)
        display.builtIn -> stringResource(R.string.pc_backlight_built_in)
        else -> display.name.ifEmpty { stringResource(R.string.pc_backlight_external) }
    }
    val reported = display.brightness.toInt()
    val level = rememberPcVolumeState(reported)
    val percent = stringResource(R.string.deck_volume_percent, level.shown(reported).roundToInt())
    Column(modifier = Modifier.fillMaxWidth()) {
        Text(
            text = name,
            style = MaterialTheme.typography.labelLarge,
            color = MaterialTheme.colorScheme.onSurface,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            PcVolumeSlider(
                state = level,
                reported = reported,
                onSet = onSet,
                label = if (alone) name else stringResource(R.string.pc_backlight_brightness, name),
                valueText = percent,
                modifier = Modifier.weight(1f),
            )
            Text(
                text = percent,
                style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
                color = MaterialTheme.colorScheme.onSurface,
            )
        }
    }
}
