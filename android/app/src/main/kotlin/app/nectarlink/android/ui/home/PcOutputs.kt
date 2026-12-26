// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.core.AudioOutputDevice
import app.nectarlink.core.DeckState
import app.nectarlink.core.PcOutput
import kotlin.math.roundToInt

/** A PC's outputs, each with its own volume, while their list is open (#1731), and how to change one. */
internal class PcOutputLevels(
    val outputs: List<PcOutput>,
    val onVolume: (output: String, volume: Int) -> Unit,
    val onMuted: (output: String, muted: Boolean) -> Unit,
) {
    fun of(output: String?): PcOutput? = outputs.firstOrNull { it.id == output }
}

/**
 * Follows the outputs of PC [pcId] for as long as this is on show. Null until the PC has sent
 * them, while it's away, and with a PC that doesn't tell each one's volume.
 */
@Composable
internal fun rememberPcOutputLevels(pcId: String): PcOutputLevels? {
    val core = (LocalContext.current.applicationContext as? NectarlinkApplication)?.core ?: return null
    val state by core.state.collectAsStateWithLifecycle()
    val online = state.device(pcId)?.online == true
    // The PC forgets it when the connection ends, so it's asked again on the next one.
    LifecycleStartEffect(pcId, online) {
        if (online) core.watchPcOutputs(pcId, true)
        onStopOrDispose { if (online) core.watchPcOutputs(pcId, false) }
    }
    val all by core.pcOutputs.collectAsStateWithLifecycle()
    val outputs = all[pcId]?.takeIf { online } ?: return null
    return remember(core, pcId, outputs) {
        PcOutputLevels(
            outputs = outputs,
            onVolume = { output, volume -> core.setPcOutputVolume(pcId, output, volume) },
            onMuted = { output, muted -> core.setPcOutputMuted(pcId, output, muted) },
        )
    }
}

/**
 * The PC's outputs as its list shows them, by name, so none moves when another becomes the
 * default. From [levels] once they're here; until then, and with an older PC, from [deck],
 * which also knows first when a tap here switched the default.
 */
internal fun pcListedOutputs(deck: DeckState, levels: List<PcOutput>?): List<AudioOutputDevice> {
    val known = pcHardwareOutputs(deck)
    val default = pcDefaultOutput(deck)?.id
    val listed = if (levels.isNullOrEmpty()) {
        known.map { it.copy(isDefault = it.id == default) }
    } else {
        val current = levels.firstOrNull { it.id == default } ?: levels.firstOrNull { it.isDefault }
        levels.distinctBy { it.id }.map { AudioOutputDevice(it.id, it.name, it.id == current?.id) }
    }
    return listed.sortedWith(compareBy({ it.name.lowercase() }, { it.id }))
}

/** The PC's outputs to pick from, without this phone: it has a switch of its own beside them. */
internal fun pcOutputTargets(deck: DeckState, levels: List<PcOutput>?): List<PlayTarget> =
    pcListedOutputs(deck, levels).map { out ->
        PlayTarget(
            id = "out:${out.id}",
            deviceId = out.id,
            title = out.name,
            selected = out.isDefault,
            isDefaultBadge = out.isDefault,
            kind = PlayTarget.Kind.PC_OUTPUT,
        )
    }

/** The list behind a PC's volume: tap an output to play there; its slider sets only its own volume. */
@Composable
internal fun PcOutputsSheet(
    pcId: String,
    pcName: String,
    deckState: DeckState,
    onPick: (output: String) -> Unit,
    onDismiss: () -> Unit,
) {
    val levels = rememberPcOutputLevels(pcId)
    WhereItPlaysSheet(
        title = stringResource(R.string.pc_audio_outputs_title, pcName),
        targets = pcOutputTargets(deckState, levels?.outputs),
        note = stringResource(R.string.pc_audio_outputs_hint, pcName),
        levels = levels,
        onSelect = { target -> target.deviceId?.takeIf { !target.selected }?.let(onPick) },
        onDismiss = onDismiss,
    )
}

/** Mute, volume and level of one output. What the PC can't set for it isn't there. */
@Composable
internal fun PcOutputVolumeRow(output: PcOutput, levels: PcOutputLevels, ink: Color, modifier: Modifier = Modifier) {
    val level = output.volume?.toInt()
    val muted = output.muted
    if (level == null && muted == null) return
    Row(
        modifier = modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .padding(start = 4.dp, end = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        if (muted != null) {
            IconButton(onClick = { levels.onMuted(output.id, !muted) }) {
                Icon(
                    painter = painterResource(NectarIcons.forMute(muted)),
                    contentDescription = stringResource(
                        if (muted) R.string.pc_output_unmute else R.string.pc_output_mute,
                        output.name,
                    ),
                    tint = ink,
                    modifier = Modifier.size(NectarIconSize.Md),
                )
            }
        }
        if (level != null) {
            val volume = rememberPcVolumeState(level)
            val percent = stringResource(R.string.deck_volume_percent, volume.shown(level).roundToInt())
            val text = if (muted == true) stringResource(R.string.pc_audio_muted) else percent
            PcVolumeSlider(
                state = volume,
                reported = level,
                onSet = { levels.onVolume(output.id, it) },
                label = stringResource(R.string.pc_output_volume, output.name),
                valueText = if (muted == true) "$text, $percent" else percent,
                modifier = Modifier.weight(1f),
            )
            Text(
                text = text,
                style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
                color = ink,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.widthIn(max = 96.dp),
            )
        }
    }
}
