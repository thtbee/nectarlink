// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.second

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.remote.PcMirrorView
import app.nectarlink.android.ui.remote.SecondScreenLaunch

/** Maps the PC's bitrate choice back to the quality name shown on the phone. */
internal fun qualityForBitrate(bitrate: Int): String = when {
    bitrate <= 4_000_000 -> "smoother"
    bitrate >= 12_000_000 -> "sharper"
    else -> "balanced"
}

/**
 * The Second screen section: this PC's extended screen on the phone, with its
 * own controls (orientation, frame rate, quality, scale, input). It opens by
 * itself when the PC presses Start, or from the Home button; it never goes
 * through Control PC.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SecondScreenScreen(
    device: Device,
    core: Core,
    launch: SecondScreenLaunch?,
    onClose: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var showControls by rememberSaveable { mutableStateOf(false) }
    val orient by core.pcScreenOrient.collectAsStateWithLifecycle()
    val liveOrient = orient?.takeIf { it.first == device.id }?.second

    var orientation by rememberSaveable(device.id) { mutableStateOf(launch?.orientation ?: "auto") }
    var pendingOrientation by rememberSaveable(device.id) { mutableStateOf<String?>(null) }
    var fps by rememberSaveable(device.id) { mutableIntStateOf(launch?.fps ?: 60) }
    var quality by rememberSaveable(device.id) {
        mutableStateOf(qualityForBitrate(launch?.bitrate ?: 8_000_000))
    }
    var resolution by rememberSaveable(device.id) { mutableStateOf("fit") }
    var scalePct by rememberSaveable(device.id) { mutableIntStateOf(100) }
    var touch by rememberSaveable(device.id) { mutableStateOf(launch?.touch ?: true) }
    var pen by rememberSaveable(device.id) { mutableStateOf(launch?.pen ?: true) }
    var cursor by rememberSaveable(device.id) { mutableStateOf(launch?.cursor ?: false) }
    var stayAwake by rememberSaveable(device.id) { mutableStateOf(launch?.stayAwake ?: false) }

    // A fresh PC open carries the options the PC applied. A just-chosen
    // orientation stays until the PC confirms it in a fresh open.
    LaunchedEffect(launch?.open) {
        val current = launch ?: return@LaunchedEffect
        if (pendingOrientation == null || pendingOrientation == current.orientation) {
            orientation = current.orientation
            pendingOrientation = null
        }
        fps = current.fps
        quality = qualityForBitrate(current.bitrate)
        touch = current.touch
        pen = current.pen
        cursor = current.cursor
        stayAwake = current.stayAwake
    }
    LaunchedEffect(liveOrient, device.id) {
        if (pendingOrientation == null) {
            liveOrient?.let { orientation = it }
        }
    }

    Box(modifier.fillMaxSize().background(Color.Black)) {
        if (launch != null) {
            PcMirrorView(
                pcId = device.id,
                pcName = device.name,
                core = core,
                isFullScreen = true,
                onFullScreenChange = { full -> if (!full) onClose() },
                onStatus = {},
                secondScreen = launch.copy(
                    orientation = orientation,
                    touch = touch,
                    pen = pen,
                    cursor = cursor,
                    stayAwake = stayAwake,
                ),
                modifier = Modifier.fillMaxSize(),
            )
            FilledTonalButton(
                onClick = { showControls = true },
                modifier = Modifier
                    .align(Alignment.TopEnd)
                    .statusBarsPadding()
                    .padding(12.dp),
            ) {
                Text(stringResource(R.string.second_screen_controls))
            }
        } else {
            WaitingForPc(device = device, onClose = onClose, modifier = Modifier.fillMaxSize())
        }
    }

    if (showControls && launch != null) {
        ModalBottomSheet(onDismissRequest = { showControls = false }) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 20.dp)
                    .padding(bottom = 28.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Text(
                    text = stringResource(R.string.second_screen_title),
                    style = MaterialTheme.typography.titleLarge,
                )
                OptionRow(stringResource(R.string.second_screen_orientation)) {
                    Choice(stringResource(R.string.second_screen_auto), orientation == "auto") {
                        orientation = "auto"
                        pendingOrientation = "auto"
                        core.setPcScreenOptions(device.id, orientation = "auto")
                    }
                    Choice(stringResource(R.string.second_screen_portrait), orientation == "portrait") {
                        orientation = "portrait"
                        pendingOrientation = "portrait"
                        core.setPcScreenOptions(device.id, orientation = "portrait")
                    }
                    Choice(stringResource(R.string.second_screen_landscape), orientation == "landscape") {
                        orientation = "landscape"
                        pendingOrientation = "landscape"
                        core.setPcScreenOptions(device.id, orientation = "landscape")
                    }
                }
                OptionRow(stringResource(R.string.second_screen_fps)) {
                    for (value in listOf(30, 60, 120)) {
                        Choice("$value fps", fps == value) {
                            fps = value
                            core.setPcScreenOptions(device.id, fps = value)
                        }
                    }
                }
                OptionRow(stringResource(R.string.second_screen_quality)) {
                    Choice(stringResource(R.string.second_screen_smoother), quality == "smoother") {
                        quality = "smoother"
                        core.setPcScreenOptions(device.id, quality = "smoother")
                    }
                    Choice(stringResource(R.string.second_screen_balanced), quality == "balanced") {
                        quality = "balanced"
                        core.setPcScreenOptions(device.id, quality = "balanced")
                    }
                    Choice(stringResource(R.string.second_screen_sharper), quality == "sharper") {
                        quality = "sharper"
                        core.setPcScreenOptions(device.id, quality = "sharper")
                    }
                }
                OptionRow(stringResource(R.string.second_screen_resolution)) {
                    Choice(stringResource(R.string.second_screen_fit), resolution == "fit") {
                        resolution = "fit"
                        core.setPcScreenOptions(device.id, resolution = "fit")
                    }
                    Choice(stringResource(R.string.second_screen_native), resolution == "native") {
                        resolution = "native"
                        core.setPcScreenOptions(device.id, resolution = "native")
                    }
                    Choice(stringResource(R.string.second_screen_scaled), resolution == "scaled") {
                        resolution = "scaled"
                        core.setPcScreenOptions(
                            device.id,
                            resolution = "scaled",
                            scalePct = scalePct,
                        )
                    }
                }
                if (resolution == "scaled") {
                    OptionRow(stringResource(R.string.second_screen_scale)) {
                        for (value in listOf(50, 75, 100)) {
                            Choice("$value%", scalePct == value) {
                                scalePct = value
                                core.setPcScreenOptions(device.id, scalePct = value)
                            }
                        }
                    }
                }
                OptionRow(stringResource(R.string.second_screen_input)) {
                    Choice(stringResource(R.string.second_screen_touch), touch) {
                        touch = !touch
                        core.setPcScreenOptions(device.id, touch = touch)
                    }
                    Choice(stringResource(R.string.second_screen_pen), pen) {
                        pen = !pen
                        core.setPcScreenOptions(device.id, pen = pen)
                    }
                    Choice(stringResource(R.string.second_screen_cursor), cursor) {
                        cursor = !cursor
                        core.setPcScreenOptions(device.id, cursor = cursor)
                    }
                    Choice(stringResource(R.string.second_screen_stay_awake), stayAwake) {
                        stayAwake = !stayAwake
                        core.setPcScreenOptions(device.id, stayAwake = stayAwake)
                    }
                }
                Spacer(Modifier.height(4.dp))
                OutlinedButton(
                    onClick = {
                        showControls = false
                        core.stopPcMirror(device.id)
                        onClose()
                    },
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(stringResource(R.string.second_screen_stop))
                }
                TextButton(onClick = { showControls = false }, modifier = Modifier.fillMaxWidth()) {
                    Text(stringResource(R.string.second_screen_close))
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun OptionRow(label: String, content: @Composable () -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(
            text = label,
            style = MaterialTheme.typography.labelLarge,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) { content() }
    }
}

@Composable
private fun Choice(label: String, selected: Boolean, onClick: () -> Unit) {
    FilterChip(selected = selected, onClick = onClick, label = { Text(label) })
}

@Composable
private fun WaitingForPc(device: Device, onClose: () -> Unit, modifier: Modifier = Modifier) {
    Column(
        modifier = modifier.padding(28.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        CircularProgressIndicator()
        Spacer(Modifier.height(20.dp))
        Text(
            text = stringResource(R.string.second_screen_title),
            style = MaterialTheme.typography.headlineSmall,
            color = Color.White,
        )
        Spacer(Modifier.height(8.dp))
        Text(
            text = if (device.online) {
                stringResource(R.string.second_screen_waiting_body, device.name)
            } else {
                stringResource(R.string.second_screen_pc_offline, device.name)
            },
            style = MaterialTheme.typography.bodyMedium,
            color = Color.White.copy(alpha = 0.75f),
            textAlign = TextAlign.Center,
        )
        Spacer(Modifier.height(20.dp))
        Button(onClick = onClose, shape = RoundedCornerShape(50)) {
            Text(stringResource(R.string.second_screen_close))
        }
    }
}
