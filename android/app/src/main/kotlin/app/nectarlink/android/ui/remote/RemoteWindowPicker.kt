// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.key.key
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.ui.WaitingBar
import app.nectarlink.android.ui.kit.TextButton
import app.nectarlink.android.ui.kit.segmentShape
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@Composable
internal fun PcWindowPicker(
    pcId: String,
    core: Core,
    canShareWindows: Boolean,
    qualityLabel: String,
    onStreamQuality: () -> Unit,
    onDismiss: () -> Unit,
    /** This device becomes a new monitor of the PC, [pcName]; null where the PC can't make one. */
    onMonitor: (() -> Unit)? = null,
    pcName: String = "",
    onChoose: (app.nectarlink.core.PcWindow?, Int?, String) -> Unit,
) {
    var screens by rememberSaveable(pcId, canShareWindows) { mutableStateOf(true) }
    val windowHeight = LocalWindowInfo.current.containerSize.height
    val compactCards = with(LocalDensity.current) { windowHeight.toDp() < 480.dp }
    var displays by remember(pcId) { mutableStateOf<List<app.nectarlink.core.PcDisplay>?>(null) }
    var displaysFailed by remember(pcId) { mutableStateOf(false) }
    var displayRetry by remember(pcId) { mutableIntStateOf(0) }
    LaunchedEffect(pcId, screens, displayRetry) {
        if (screens && displays == null && !displaysFailed) {
            displays = core.pcDisplays(pcId, wantPreviews = true)
            displaysFailed = displays == null
        }
    }
    var windows by remember(pcId) { mutableStateOf<List<app.nectarlink.core.PcWindow>?>(null) }
    var failed by remember(pcId) { mutableStateOf(false) }
    var windowRetry by remember(pcId) { mutableIntStateOf(0) }
    LaunchedEffect(pcId, screens, canShareWindows, windowRetry) {
        if (screens || !canShareWindows || windows != null || failed) return@LaunchedEffect
        windows = core.pcWindows(pcId)
        failed = windows == null
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.pc_mirror_choose_source)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                if (canShareWindows) SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                    listOf(R.string.pc_mirror_entire_screen, R.string.pc_mirror_applications).forEachIndexed { i, label ->
                        SegmentedButton(
                            selected = screens == (i == 0),
                            onClick = { screens = i == 0 },
                            shape = segmentShape(i, 2),
                        ) { Text(stringResource(label)) }
                    }
                }
                if (screens) {
                    if (onMonitor != null) PcMonitorCard(pcName, compactCards, onMonitor)
                    val available = displays
                    if (displaysFailed) {
                        Text(stringResource(R.string.pc_mirror_displays_error))
                        TextButton(onClick = {
                            displaysFailed = false
                            displayRetry++
                        }) { Text(stringResource(R.string.action_try_again)) }
                    } else if (available == null) {
                        WaitingBar(Modifier.fillMaxWidth())
                    } else {
                        PcSourceGrid(maxOf(1, available.size)) { index ->
                            val display = available.getOrNull(index)
                            val label = if (display != null) {
                                stringResource(R.string.pc_mirror_screen, available.shownNumber(index))
                            } else {
                                stringResource(
                                    if (canShareWindows) R.string.pc_mirror_primary_screen else R.string.pc_mirror_entire_screen,
                                )
                            }
                            val detail = display?.detail()
                            PcSourceCard(label, detail, compactCards, onClick = { onChoose(null, display?.id?.toInt(), label) }) {
                                PcSourcePreview(display?.preview)
                            }
                        }
                    }
                } else {
                    val available = windows
                    when {
                        failed -> {
                            Text(stringResource(R.string.pc_mirror_windows_error))
                            TextButton(onClick = {
                                failed = false
                                windowRetry++
                            }) { Text(stringResource(R.string.action_try_again)) }
                        }
                        available == null -> WaitingBar(Modifier.fillMaxWidth())
                        available.isEmpty() -> Text(stringResource(R.string.pc_mirror_no_windows))
                        else -> PcSourceGrid(available.size, key = { available[it].id }) { index ->
                            val window = available[index]
                            PcSourceCard(window.title, detail = null, compact = compactCards, onClick = { onChoose(window, null, window.title) }) {
                                PcSourcePreview(window.preview)
                            }
                        }
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.action_cancel)) } },
        dismissButton = {
            TextButton(onClick = onStreamQuality) { Text(qualityLabel) }
        },
    )
}

@Composable
private fun PcSourceGrid(count: Int, key: ((Int) -> Any)? = null, item: @Composable (Int) -> Unit) {
    LazyVerticalGrid(
        columns = GridCells.Adaptive(112.dp),
        modifier = Modifier.heightIn(max = 320.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        items(count, key = key) { item(it) }
    }
}

@Composable
private fun PcSourceCard(
    title: String,
    detail: String?,
    compact: Boolean,
    onClick: () -> Unit,
    preview: @Composable () -> Unit,
) {
    val previewSize = if (compact) Modifier.height(44.dp) else Modifier.aspectRatio(1.6f)
    Surface(onClick = onClick, shape = MaterialTheme.shapes.medium, color = MaterialTheme.colorScheme.surfaceContainerHigh) {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = if (compact) 4.dp else 8.dp),
            verticalArrangement = Arrangement.spacedBy(if (compact) 4.dp else 6.dp),
        ) {
            Surface(shape = MaterialTheme.shapes.small, color = MaterialTheme.colorScheme.surfaceContainer) {
                Box(Modifier.fillMaxWidth().then(previewSize)) { preview() }
            }
            Text(title, maxLines = 2, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.labelMedium)
            if (detail != null) Text(detail, style = MaterialTheme.typography.labelSmall)
        }
    }
}

// The PC's preview limits: `mirror::MAX_PREVIEW_BYTES`, and thumbnails fit 192 x 120 (`win/browser.rs`).
private const val PC_SOURCE_PREVIEW_MAX_BYTES = 48 * 1024

private const val PC_SOURCE_PREVIEW_MAX_WIDTH = 192

private const val PC_SOURCE_PREVIEW_MAX_HEIGHT = 120

@Composable
private fun PcSourcePreview(bytes: ByteArray?) {
    val image = key(bytes) {
        produceState<ImageBitmap?>(null) {
            if (bytes == null || bytes.size !in 1..PC_SOURCE_PREVIEW_MAX_BYTES) return@produceState
            value = withContext(Dispatchers.Default) {
                val bounds = android.graphics.BitmapFactory.Options().apply { inJustDecodeBounds = true }
                android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
                if (bounds.outWidth in 1..PC_SOURCE_PREVIEW_MAX_WIDTH && bounds.outHeight in 1..PC_SOURCE_PREVIEW_MAX_HEIGHT) {
                    android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
                } else null
            }
        }.value
    }
    if (image != null) {
        Image(image, null, Modifier.fillMaxSize())
    } else {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            Icon(
                painter = painterResource(R.drawable.ic_widget_pc),
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}
