// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.QueueItemUi
import app.nectarlink.android.core.isClipboard
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.theme.Motion
import app.nectarlink.core.FfiQueueKind
import app.nectarlink.core.FfiQueueStatus

/** The clips in the send queue, newest first (the queue's own order breaks a tie). */
internal fun pendingClipsNewestFirst(queue: List<QueueItemUi>): List<QueueItemUi> =
    queue.withIndex()
        .filter { it.value.kind.isClipboard() }
        .sortedWith(compareByDescending<IndexedValue<QueueItemUi>> { it.value.createdAtMs }.thenByDescending { it.index })
        .map { it.value }

/**
 * Clips waiting for a PC, or that didn't get there (#1197). It floats over the bottom of Home,
 * above the dock, instead of taking a place in the list: nothing on Home moves when it comes
 * or goes. A failed clip has Resend and Dismiss; a waiting one can be cancelled.
 */
@Composable
internal fun PendingClipNoticeHost(
    clips: List<QueueItemUi>,
    visible: Boolean,
    showPeerName: Boolean,
    reducedMotion: Boolean,
    onResend: (String) -> Unit,
    onDismiss: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    // What it showed last, so it fades out with its words rather than empty.
    var lastClips by remember { mutableStateOf(clips) }
    LaunchedEffect(clips) {
        if (clips.isNotEmpty()) lastClips = clips
    }
    val shown = clips.ifEmpty { lastClips }
    AnimatedVisibility(
        visible = visible && clips.isNotEmpty(),
        modifier = modifier,
        enter = if (reducedMotion) EnterTransition.None else fadeIn(Motion.fade()) + slideInVertically(Motion.standard()) { it / 3 },
        exit = if (reducedMotion) ExitTransition.None else fadeOut(Motion.fade(Motion.FAST)) + slideOutVertically(Motion.standard()) { it / 3 },
    ) {
        PendingClipNotice(
            clips = shown,
            showPeerName = showPeerName,
            onResend = onResend,
            onDismiss = onDismiss,
        )
    }
}

@Composable
private fun PendingClipNotice(
    clips: List<QueueItemUi>,
    showPeerName: Boolean,
    onResend: (String) -> Unit,
    onDismiss: (String) -> Unit,
) {
    // Solid, like the dock: the list scrolls under it.
    Surface(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(24.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.45f)),
        shadowElevation = 6.dp,
    ) {
        Column(Modifier.padding(start = 16.dp, end = 8.dp, top = 6.dp, bottom = 6.dp)) {
            clips.forEachIndexed { index, clip ->
                if (index > 0) {
                    HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f))
                }
                PendingClipRow(
                    clip = clip,
                    showPeerName = showPeerName,
                    onResend = { onResend(clip.id) },
                    onDismiss = { onDismiss(clip.id) },
                )
            }
        }
    }
}

@Composable
private fun PendingClipRow(
    clip: QueueItemUi,
    showPeerName: Boolean,
    onResend: () -> Unit,
    onDismiss: () -> Unit,
) {
    val status = clip.status
    val fallback = stringResource(
        if (clip.kind == FfiQueueKind.CLIPBOARD_IMAGE) R.string.queue_kind_clipboard_image else R.string.queue_kind_clipboard,
    )
    val title = queueTitle(clip, fallback)
    val statusText = when (status) {
        is FfiQueueStatus.Waiting -> stringResource(R.string.send_queue_waiting_for, clip.peerName)
        is FfiQueueStatus.Sending -> stringResource(R.string.send_queue_sending)
        is FfiQueueStatus.Failed -> stringResource(R.string.send_queue_failed_reason, queueReason(status.error))
        is FfiQueueStatus.Expired -> stringResource(R.string.send_queue_expired_reason, queueReason(status.error))
    }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Icon(
            painter = painterResource(NectarIcons.Clipboard),
            contentDescription = null,
            tint = MaterialTheme.colorScheme.primary,
            modifier = Modifier.size(NectarIconSize.Md),
        )
        Column(modifier = Modifier.weight(1f)) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(
                    text = title,
                    style = MaterialTheme.typography.titleSmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                // "Waiting for" already names the PC.
                if (showPeerName && status !is FfiQueueStatus.Waiting && clip.peerName.isNotBlank()) {
                    Text(
                        text = clip.peerName,
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            Text(
                text = statusText,
                style = MaterialTheme.typography.bodySmall,
                color = if (status is FfiQueueStatus.Failed) {
                    MaterialTheme.colorScheme.error
                } else {
                    MaterialTheme.colorScheme.onSurfaceVariant
                },
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        when (status) {
            is FfiQueueStatus.Waiting, is FfiQueueStatus.Sending -> {
                IconButton(onClick = onDismiss, modifier = Modifier.size(40.dp)) {
                    Icon(
                        painter = painterResource(NectarIcons.Close),
                        contentDescription = stringResource(R.string.action_cancel),
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.size(NectarIconSize.Sm),
                    )
                }
            }
            is FfiQueueStatus.Failed -> {
                TextButton(onClick = onResend) {
                    Text(stringResource(R.string.send_queue_resend))
                }
                TextButton(onClick = onDismiss) {
                    Text(stringResource(R.string.send_queue_dismiss))
                }
            }
            is FfiQueueStatus.Expired -> {
                TextButton(onClick = onDismiss) {
                    Text(stringResource(R.string.send_queue_dismiss))
                }
            }
        }
    }
}
