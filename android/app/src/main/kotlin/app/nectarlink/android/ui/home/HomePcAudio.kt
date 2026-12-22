// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.AlertDialog
import app.nectarlink.android.ui.kit.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import app.nectarlink.android.ui.kit.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.audio.PcSoundMute
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.theme.LocalHomeCardColors
import app.nectarlink.android.ui.theme.bentoWell
import app.nectarlink.android.ui.theme.glassModalContainerColor
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import app.nectarlink.core.AudioOutputDevice
import app.nectarlink.core.DeckState
import kotlin.math.roundToInt

@Composable
internal fun PcAudioCardSection(
    pcId: String,
    pcName: String,
    deckState: DeckState?,
    ink: Color,
    onSetPcAudio: (volume: Int?, muted: Boolean?) -> Unit,
    micAvailable: Boolean = false,
    micOn: Boolean = false,
    onToggleMic: (Boolean) -> Unit = {},
) {
    if (deckState == null) return
    val context = LocalContext.current
    val cardColors = LocalHomeCardColors.current
    val fillInk = cardColors?.fillInk ?: ink
    val secondaryInk = if (cardColors?.exact == true) ink else ink.copy(alpha = 0.78f)
    val volumeInk = if (cardColors?.exact == true) ink else ink.copy(alpha = 0.85f)

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .bentoWell(
                cornerRadius = 20.dp,
                fillColor = fillInk.copy(alpha = 0.06f),
            )
            .padding(horizontal = 10.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        var draggingVolume by remember { mutableStateOf<Float?>(null) }
        var lastSentVolume by remember { mutableStateOf(deckState.volume.toInt()) }
        if (draggingVolume == null) {
            lastSentVolume = deckState.volume.toInt()
        }
        var showOutputs by remember { mutableStateOf(false) }
        val shownVolume = draggingVolume?.roundToInt() ?: deckState.volume.toInt()
        val (streamingToPhone, hardwareOutputs, defaultOutput) = remember(deckState.outputDevices) {
            val streaming = deckState.outputDevices.any { it.id == "nectarlink:phone_speaker" }
            val hw = deckState.outputDevices.filterNot { it.id == "nectarlink:phone_speaker" }
            val def = hw.firstOrNull { it.isDefault } ?: hw.firstOrNull()
            Triple(streaming, hw, def)
        }
        val volumeLabel = stringResource(R.string.pc_audio_volume)
        val soundMuted by PcSoundMute.muted.collectAsStateWithLifecycle()

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .bentoWell(
                    cornerRadius = 16.dp,
                    fillColor = fillInk.copy(alpha = if (streamingToPhone) 0.14f else 0.06f),
                )
                .clickable(role = Role.Switch) {
                    if (streamingToPhone && soundMuted) {
                        PcSoundMute.unmute(context)
                    } else {
                        onSetPcAudio(if (!streamingToPhone) 201 else 200, null)
                    }
                }
                .padding(horizontal = 12.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Icon(
                painter = painterResource(NectarIcons.forSpeakerActive(streamingToPhone)),
                contentDescription = null,
                tint = ink.copy(alpha = 0.9f),
                modifier = Modifier.size(NectarIconSize.Md),
            )
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = stringResource(R.string.pc_audio_use_phone_speaker),
                    style = MaterialTheme.typography.labelLarge,
                    color = ink,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = stringResource(
                        when {
                            streamingToPhone && soundMuted -> R.string.pc_sound_muted_chip
                            streamingToPhone -> R.string.pc_audio_use_phone_speaker_on
                            else -> R.string.pc_audio_use_phone_speaker_sub
                        }
                    ),
                    style = MaterialTheme.typography.labelSmall,
                    color = secondaryInk,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Switch(
                checked = streamingToPhone,
                onCheckedChange = null,
            )
        }
        if (micAvailable) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .bentoWell(
                        cornerRadius = 16.dp,
                        fillColor = fillInk.copy(alpha = if (micOn) 0.14f else 0.06f),
                    )
                    .clickable(role = Role.Switch) { onToggleMic(!micOn) }
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Icon(
                    painter = painterResource(NectarIcons.forMic(active = micOn)),
                    contentDescription = null,
                    tint = ink.copy(alpha = 0.9f),
                    modifier = Modifier.size(NectarIconSize.Md),
                )
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = stringResource(R.string.pc_audio_use_phone_mic),
                        style = MaterialTheme.typography.labelLarge,
                        color = ink,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = stringResource(
                            if (micOn) R.string.pc_audio_use_phone_mic_on else R.string.pc_audio_use_phone_mic_sub,
                        ),
                        style = MaterialTheme.typography.labelSmall,
                        color = secondaryInk,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Switch(
                    checked = micOn,
                    onCheckedChange = null,
                )
            }
        }
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            IconButton(
                onClick = { onSetPcAudio(null, !deckState.muted) },
                modifier = Modifier.size(32.dp),
            ) {
                Icon(
                    painter = painterResource(NectarIcons.forMute(deckState.muted)),
                    contentDescription = stringResource(
                        if (deckState.muted) R.string.pc_audio_unmute else R.string.pc_audio_mute,
                    ),
                    tint = ink.copy(alpha = if (deckState.muted) 0.85f else 0.9f),
                    modifier = Modifier.size(NectarIconSize.Md),
                )
            }
            Slider(
                value = (draggingVolume ?: deckState.volume.toFloat()).coerceIn(0f, 100f),
                onValueChange = { v ->
                    draggingVolume = v
                    val rounded = v.roundToInt()
                    if (rounded != lastSentVolume) {
                        lastSentVolume = rounded
                        onSetPcAudio(rounded, null)
                    }
                },
                onValueChangeFinished = { draggingVolume = null },
                valueRange = 0f..100f,
                colors = SliderDefaults.colors(
                    thumbColor = ink,
                    activeTrackColor = ink,
                    inactiveTrackColor = ink.copy(alpha = 0.22f),
                ),
                modifier = Modifier
                    .weight(1f)
                    .height(32.dp)
                    .semantics { contentDescription = volumeLabel },
            )
            Text(
                text = if (deckState.muted) {
                    stringResource(R.string.pc_audio_muted)
                } else {
                    stringResource(R.string.deck_volume_percent, shownVolume)
                },
                style = MaterialTheme.typography.labelMedium,
                color = ink,
            )
        }
        if (defaultOutput != null) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable(role = Role.Button) { showOutputs = true }
                    .padding(start = 38.dp, end = 4.dp, bottom = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = defaultOutput.name,
                    style = MaterialTheme.typography.labelSmall,
                    color = volumeInk,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                if (hardwareOutputs.size > 1) {
                    Spacer(Modifier.width(8.dp))
                    Text(
                        text = "${hardwareOutputs.size}",
                        style = MaterialTheme.typography.labelSmall,
                        color = volumeInk,
                    )
                }
            }
        }
        if (showOutputs && hardwareOutputs.isNotEmpty()) {
            PcAudioOutputsDialog(
                pcName = pcName,
                devices = hardwareOutputs,
                onPick = { output ->
                    (context.applicationContext as? NectarlinkApplication)?.core?.setPcAudioOutput(pcId, output)
                    showOutputs = false
                },
                onDismiss = { showOutputs = false },
            )
        }
    }
}

@Composable
internal fun PcAudioOutputsDialog(
    pcName: String,
    devices: List<AudioOutputDevice>,
    onPick: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = glassModalContainerColor(),
        title = { Text(stringResource(R.string.pc_audio_outputs_title, pcName)) },
        text = {
            Column(
                verticalArrangement = Arrangement.spacedBy(10.dp),
                modifier = Modifier.verticalScroll(rememberScrollState()),
            ) {
                Text(
                    stringResource(R.string.pc_audio_outputs_hint, pcName),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                devices.forEach { out ->
                    Surface(
                        onClick = { if (!out.isDefault) onPick(out.id) },
                        shape = MaterialTheme.shapes.medium,
                        color = if (out.isDefault) {
                            MaterialTheme.colorScheme.secondaryContainer
                        } else {
                            MaterialTheme.colorScheme.surfaceContainerHigh
                        },
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 12.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Text(
                                text = out.name,
                                style = MaterialTheme.typography.bodyMedium,
                                color = if (out.isDefault) {
                                    MaterialTheme.colorScheme.onSecondaryContainer
                                } else {
                                    MaterialTheme.colorScheme.onSurface
                                },
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f),
                            )
                            if (out.isDefault) {
                                Spacer(Modifier.width(8.dp))
                                Text(
                                    text = stringResource(R.string.pc_audio_default_badge),
                                    style = MaterialTheme.typography.labelMedium,
                                    color = MaterialTheme.colorScheme.primary,
                                )
                            }
                        }
                    }
                }
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) {
                Text(stringResource(R.string.clipboard_history_done))
            }
        },
    )
}
