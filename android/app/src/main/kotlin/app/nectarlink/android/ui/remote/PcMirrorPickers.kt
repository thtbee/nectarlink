// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import androidx.lifecycle.compose.LifecycleStartEffect
import app.nectarlink.android.R
import app.nectarlink.android.ui.SCREEN_RESOLUTIONS
import app.nectarlink.android.ui.kit.TextButton
import app.nectarlink.android.ui.rememberScreenFrameRates
import app.nectarlink.android.ui.settings.AdaptiveChoice
import app.nectarlink.core.PcDisplay
import kotlinx.coroutines.flow.map

/** Ask for a faster display only while the PC stream is actually visible. */
@Composable
internal fun PcScreenRefreshRate(frameRate: Int, active: Boolean) {
    if (!active || frameRate <= 60) return
    val window = LocalActivity.current?.window ?: return
    val requested = rememberScreenFrameRates().highRefreshRate ?: return
    LifecycleStartEffect(window, requested) {
        val previous = window.attributes.preferredRefreshRate
        window.attributes = window.attributes.apply { preferredRefreshRate = requested }
        onStopOrDispose {
            if (window.attributes.preferredRefreshRate == requested) {
                window.attributes = window.attributes.apply { preferredRefreshRate = previous }
            }
        }
    }
}

/** The number the PC's own display settings show for its screen at [index], or its place in the list. */
internal fun List<PcDisplay>.shownNumber(index: Int): Int = getOrNull(index)?.number?.toInt() ?: (index + 1)

/** The monitor's name, when the PC says it, and its size. */
internal fun PcDisplay.detail(): String = listOfNotNull(name, "$width × $height").joinToString(" · ")

@Composable
internal fun pcMirrorResolutionLabel(resolution: Int): String = stringResource(
    when (resolution) {
        480 -> R.string.pc_mirror_quality_480p
        1080 -> R.string.pc_mirror_quality_1080p
        1440 -> R.string.pc_mirror_quality_1440p
        else -> R.string.pc_mirror_quality_720p
    },
)

@Composable
internal fun pcMirrorQualityLabel(resolution: Int, frameRate: Int): String =
    pcMirrorResolutionLabel(resolution) + " · " + stringResource(R.string.pc_mirror_fps, frameRate)

@Composable
internal fun PcMirrorQualityPicker(
    resolution: Int,
    frameRate: Int,
    onDismiss: () -> Unit,
    onApply: (Int, Int) -> Unit,
) {
    var pendingResolution by rememberSaveable(resolution) { mutableIntStateOf(resolution) }
    var requestedFrameRate by rememberSaveable(frameRate) { mutableIntStateOf(frameRate) }
    val pendingFrameRate = rememberScreenFrameRates().effective(requestedFrameRate)
    AlertDialog(
        onDismissRequest = onDismiss,
        modifier = Modifier.padding(horizontal = 16.dp).width(420.dp),
        properties = DialogProperties(usePlatformDefaultWidth = false),
        title = { Text(stringResource(R.string.pc_mirror_quality_desc, pcMirrorQualityLabel(pendingResolution, pendingFrameRate))) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                PcMirrorResolutionChoices(pendingResolution) { pendingResolution = it }
                PcMirrorFrameRateChoices(pendingFrameRate) { requestedFrameRate = it }
            }
        },
        confirmButton = {
            TextButton(onClick = { onApply(pendingResolution, pendingFrameRate) }) {
                Text(stringResource(R.string.action_done))
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.action_cancel)) } },
    )
}

@Composable
internal fun PcMirrorResolutionChoices(selected: Int, onSelect: (Int) -> Unit) {
    StreamQualityChoices(
        stringResource(R.string.webcam_resolution_label), SCREEN_RESOLUTIONS, selected, onSelect,
    ) { pcMirrorResolutionLabel(it) }
}

@Composable
internal fun PcMirrorFrameRateChoices(selected: Int, onSelect: (Int) -> Unit) {
    StreamQualityChoices(
        stringResource(R.string.pc_mirror_frame_rate), rememberScreenFrameRates().choices, selected, onSelect,
    ) { stringResource(R.string.pc_mirror_fps, it) }
}

@Composable
private fun StreamQualityChoices(
    title: String,
    choices: List<Int>,
    selected: Int,
    onSelect: (Int) -> Unit,
    label: @Composable (Int) -> String,
) {
    Text(title, style = MaterialTheme.typography.titleSmall)
    AdaptiveChoice(
        options = choices.map { it.toString() to label(it) },
        selected = selected.toString(),
        contentLabel = title,
        onSelect = { onSelect(it.toInt()) },
    )
}
