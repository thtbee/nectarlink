// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.files.ANY_FILE
import app.nectarlink.android.files.FileSizes
import app.nectarlink.android.files.pick
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.core.Device
import app.nectarlink.android.core.isClipboard
import app.nectarlink.android.core.isFileBacked
import androidx.compose.ui.draw.clip
import app.nectarlink.android.ui.theme.LocalGlassTheme
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.bentoWell
import app.nectarlink.android.ui.theme.hiveAmoledEdge
import app.nectarlink.android.ui.theme.liquidGlassCard
import app.nectarlink.android.core.QueueItemUi
import app.nectarlink.android.core.formatQueueItemTitle
import app.nectarlink.core.FfiQueueKind
import app.nectarlink.core.FfiQueueStatus
import app.nectarlink.core.Link
import app.nectarlink.core.LocalSendPeer
import app.nectarlink.core.Transfer
import app.nectarlink.core.TransferDirection
import app.nectarlink.core.TransferStatus
import java.io.File
import kotlinx.coroutines.launch

@Composable
internal fun LocalSendPeerRow(
    peer: LocalSendPeer,
    onSendFiles: (pcId: String, uris: List<Uri>) -> Unit,
    onAllowUnencrypted: (id: String) -> Unit = {},
) {
    val context = LocalContext.current
    var asking by remember { mutableStateOf(false) }
    val pickFiles = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isNotEmpty()) onSendFiles(peer.id, uris)
    }
    Surface(
        shape = MaterialTheme.shapes.large,
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
                Text(
                    peer.alias,
                    style = MaterialTheme.typography.titleSmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                val subtitle = peer.deviceModel?.takeIf { it.isNotBlank() } ?: peer.ip
                Text(
                    subtitle,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            FilledTonalButton(
                onClick = { if (peer.protocol == "http") asking = true else pickFiles.pick(context, ANY_FILE) },
            ) {
                Text(stringResource(R.string.action_send_files))
            }
        }
    }
    if (asking) {
        AlertDialog(
            onDismissRequest = { asking = false },
            title = { Text(stringResource(R.string.localsend_unencrypted_title)) },
            text = { Text(stringResource(R.string.localsend_unencrypted_text, peer.alias)) },
            confirmButton = {
                TextButton(
                    onClick = {
                        asking = false
                        onAllowUnencrypted(peer.id)
                        pickFiles.pick(context, ANY_FILE)
                    },
                ) { Text(stringResource(R.string.localsend_unencrypted_send)) }
            },
            dismissButton = {
                TextButton(onClick = { asking = false }) { Text(stringResource(R.string.action_cancel)) }
            },
        )
    }
}

/**
 * What the send queue's card lists: everything but clips, which have their own notice (#1197), and
 * files the Transfers card shows. A file is on one of the two cards: on Transfers once it goes, and
 * here while it only waits ([transferCardItems]).
 */
internal fun sendQueueCardItems(queue: List<QueueItemUi>, transfers: List<Transfer>): List<QueueItemUi> =
    queue.filterNot { item -> item.kind.isClipboard() || item.goesIn(transfers) }

/** What the Transfers card lists: every transfer but one that waits in the send queue's card. */
internal fun transferCardItems(queue: List<QueueItemUi>, transfers: List<Transfer>): List<Transfer> {
    val waiting = queue.filter { it.kind.isFileBacked() && it.status is FfiQueueStatus.Waiting }
        .mapTo(HashSet()) { it.activeTransferId ?: it.id }
    if (waiting.isEmpty()) return transfers
    return transfers.filterNot { it.onlyWaits() && it.id in waiting }
}

/** Whether Transfers shows this queued file: it's being sent or paused. A failed one stays here, with its Retry. */
private fun QueueItemUi.goesIn(transfers: List<Transfer>): Boolean {
    if (!kind.isFileBacked()) return false
    val row = transfers.firstOrNull {
        it.id == (activeTransferId ?: id) && it.direction == TransferDirection.OUTGOING
    } ?: return false
    return when (status) {
        is FfiQueueStatus.Sending -> true
        is FfiQueueStatus.Waiting -> !row.onlyWaits()
        else -> false
    }
}

private fun Transfer.onlyWaits(): Boolean =
    direction == TransferDirection.OUTGOING && status is TransferStatus.Waiting && reading == null

@Composable
internal fun SendQueueCard(
    live: HomeLiveState,
    onCancel: (String) -> Unit,
    onCancelAll: () -> Unit,
    onRetry: (String) -> Unit,
    onClearFinished: () -> Unit,
) {
    val items = live.sendQueue.cardItems
    if (items.isEmpty()) return
    val isGlass = LocalGlassTheme.current

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .liquidGlassCard(
                cornerRadius = HOME_CARD_RADIUS,
                isGlass = isGlass,
                baseColor = MaterialTheme.colorScheme.surfaceContainer,
                outlineColor = if (isGlass) MaterialTheme.colorScheme.outlineVariant else hiveAmoledEdge(),
            )
            .padding(20.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = stringResource(R.string.send_queue_title_count, items.size),
                style = MaterialTheme.typography.titleMedium,
                modifier = Modifier.weight(1f).semantics { heading() },
            )
            SendQueueActions(
                live = live,
                onCancel = onCancel,
                onCancelAll = onCancelAll,
                onClearFinished = onClearFinished,
            )
        }
        Spacer(Modifier.height(6.dp))
        SendQueueRows(live = live, limit = null, onCancel = onCancel, onRetry = onRetry)
    }
}

/**
 * The send queue's Cancel all and Clear. They touch only what's on its card: a clip in its notice
 * and a file under Transfers stay.
 */
@Composable
internal fun SendQueueActions(
    live: HomeLiveState,
    onCancel: (String) -> Unit,
    onCancelAll: () -> Unit,
    onClearFinished: () -> Unit,
) {
    val queue = live.sendQueue.items
    val items = live.sendQueue.cardItems
    val hasActive = items.any { it.status is FfiQueueStatus.Waiting || it.status is FfiQueueStatus.Sending }
    val hasFinished = items.any { it.status is FfiQueueStatus.Failed || it.status is FfiQueueStatus.Expired }
    val othersElsewhere = items.size != queue.size
    val cancelAll: () -> Unit = if (!othersElsewhere) onCancelAll else {
        {
            items.filter { it.status is FfiQueueStatus.Waiting || it.status is FfiQueueStatus.Sending }
                .forEach { onCancel(it.id) }
        }
    }
    val clearFinished: () -> Unit = if (!othersElsewhere) onClearFinished else {
        {
            items.filter { it.status is FfiQueueStatus.Failed || it.status is FfiQueueStatus.Expired }
                .forEach { onCancel(it.id) }
        }
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        if (hasActive) {
            TextButton(
                onClick = cancelAll,
                contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 8.dp, vertical = 0.dp),
                modifier = Modifier.heightIn(min = 28.dp),
            ) {
                Text(
                    stringResource(R.string.send_queue_cancel_all),
                    style = MaterialTheme.typography.labelMedium,
                )
            }
        }
        if (hasFinished) {
            TextButton(
                onClick = clearFinished,
                contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 8.dp, vertical = 0.dp),
                modifier = Modifier.heightIn(min = 28.dp),
            ) {
                Text(
                    stringResource(R.string.send_queue_clear),
                    style = MaterialTheme.typography.labelMedium,
                )
            }
        }
    }
}

/** The send queue's rows in the order they go: all of them, or the next [limit] and how many more. */
@Composable
internal fun SendQueueRows(
    live: HomeLiveState,
    limit: Int?,
    onCancel: (String) -> Unit,
    onRetry: (String) -> Unit,
) {
    val slice = live.sendQueue
    val items = slice.cardItems
    val shown = if (limit != null) items.take(limit) else items
    val showPeerChip = slice.showPeerChip
    Column(modifier = Modifier.fillMaxWidth()) {
        shown.forEachIndexed { index, item ->
            if (index > 0) {
                androidx.compose.material3.HorizontalDivider(
                    color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f),
                )
            }
            SendQueueRow(
                item = item,
                transfers = slice.activeOutgoing,
                showPeerChip = showPeerChip,
                onCancel = { onCancel(item.id) },
                onRetry = { onRetry(item.id) },
            )
        }
        MoreRowsNote(count = items.size - shown.size)
    }
}

/** Under a list a Small card cuts short: how many more there are. */
@Composable
internal fun MoreRowsNote(count: Int) {
    if (count <= 0) return
    Text(
        text = stringResource(R.string.home_more_rows, count),
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(top = 4.dp),
    )
}

@Composable
internal fun queueReason(reason: String): String = when {
    reason == "Refused by receiving device" -> stringResource(R.string.queue_label_refused)
    reason == "Device unreachable" -> stringResource(R.string.queue_label_unreachable)
    reason == "Not enough storage space on receiving device" -> stringResource(R.string.queue_label_space)
    reason == "Interrupted by shutdown" -> stringResource(R.string.queue_label_interrupted)
    reason == "BLAKE3 integrity check failed" -> stringResource(R.string.queue_label_integrity)
    reason == "File sharing is disabled for this device" -> stringResource(R.string.queue_label_disabled)
    reason == "Cannot read source files" -> stringResource(R.string.queue_label_read_files)
    reason == "Has to be shared again" -> stringResource(R.string.transfer_share_again)
    reason == "Not enough storage space here to send it later" -> stringResource(R.string.transfer_no_space_to_wait)
    reason == "Transfer failed after 5 attempts" -> stringResource(R.string.transfer_failed)
    reason.startsWith("can't read the send queue: ") -> stringResource(R.string.transfer_failed)
    reason == "a file got shorter while sending" -> stringResource(R.string.queue_label_read_files)
    reason.startsWith("can't read a file: ") -> stringResource(R.string.queue_label_read_files)
    reason == "Failed to send" -> stringResource(R.string.queue_label_send)
    // A queued link that went out but got no answer: it may not have opened.
    reason == "Sent, but the device didn't answer" -> stringResource(R.string.error_timed_out)
    reason == "Expired (camera requests expire after 2 minutes)" -> stringResource(R.string.queue_label_camera_expiry)
    reason == "Expired (waited more than 24 hours)" -> stringResource(R.string.queue_label_day_expiry)
    reason == "Expired (waited more than 7 days)" -> stringResource(R.string.queue_label_week_expiry)
    reason.startsWith("File was deleted before sending: ") -> stringResource(R.string.queue_label_deleted, reason.substringAfter(": "))
    reason.startsWith("File was modified before sending: ") -> stringResource(R.string.queue_label_modified, reason.substringAfter(": "))
    reason.startsWith("Cannot read source file: ") -> stringResource(R.string.queue_label_read, reason.substringAfter(": "))
    else -> reason
}

@Composable
internal fun queueTitle(item: QueueItemUi, fallback: String): String {
    val title = when {
        item.kind == FfiQueueKind.CLIPBOARD_IMAGE -> stringResource(R.string.queue_label_image)
        item.kind == FfiQueueKind.CAMERA_REQUEST && item.title == "Take photo with phone" -> stringResource(R.string.queue_label_photo)
        item.kind == FfiQueueKind.CAMERA_REQUEST && item.title == "Scan document with phone" -> stringResource(R.string.queue_label_scan)
        item.kind == FfiQueueKind.FILES && item.filesTotal > 1 && item.title.endsWith(" (+${item.filesTotal - 1} more)") ->
            stringResource(R.string.queue_label_more, item.title.substringBeforeLast(" (+"), item.filesTotal - 1)
        else -> item.title
    }
    return remember(title, fallback) { formatQueueItemTitle(title, fallback) }
}

@Composable
private fun SendQueueRow(
    item: QueueItemUi,
    transfers: List<Transfer>,
    showPeerChip: Boolean = false,
    onCancel: () -> Unit,
    onRetry: () -> Unit,
) {
    val isFileKind = item.kind == FfiQueueKind.FILES ||
        item.kind == FfiQueueKind.FOLDER ||
        item.kind == FfiQueueKind.HANDOFF_DOCUMENT ||
        item.kind == FfiQueueKind.RECORDING
    val kindIcon = when (item.kind) {
        FfiQueueKind.CLIPBOARD, FfiQueueKind.CLIPBOARD_IMAGE -> NectarIcons.Clipboard
        FfiQueueKind.LINK -> NectarIcons.Link
        FfiQueueKind.FILES,
        FfiQueueKind.FOLDER,
        FfiQueueKind.HANDOFF_DOCUMENT,
        FfiQueueKind.RECORDING,
        FfiQueueKind.TASK_NOTIFY,
        FfiQueueKind.CAMERA_REQUEST -> NectarIcons.Send
    }
    val status = item.status
    val targetId = item.activeTransferId ?: item.id
    val activeTransfer = if (status is FfiQueueStatus.Sending && isFileKind) {
        transfers.firstOrNull {
            it.id == targetId &&
                it.direction == TransferDirection.OUTGOING &&
                (it.status is TransferStatus.Running || it.status is TransferStatus.Waiting)
        } ?: transfers.firstOrNull {
            it.deviceId == item.peerId &&
                it.direction == TransferDirection.OUTGOING &&
                (it.status is TransferStatus.Running || it.status is TransferStatus.Waiting)
        }
    } else {
        null
    }
    val progressDone = activeTransfer?.shownDone()?.toLong() ?: item.bytesDone
    val progressTotal = activeTransfer?.total?.toLong()?.takeIf { it > 0L } ?: item.totalBytes
    val progressPercent = if (status is FfiQueueStatus.Sending && isFileKind && progressTotal > 0L) {
        ((progressDone.toDouble() / progressTotal.toDouble()) * 100.0).toInt().coerceIn(0, 100)
    } else {
        null
    }
    val queueFallback = stringResource(queueKindLabel(item.kind))
    val displayTitle = queueTitle(item, queueFallback)
    val statusText = when (status) {
        is FfiQueueStatus.Waiting -> stringResource(R.string.send_queue_waiting_for, item.peerName)
        is FfiQueueStatus.Sending -> if (activeTransfer?.reading != null) {
            val context = LocalContext.current
            stringResource(
                R.string.transfer_preparing,
                FileSizes.short(context, progressDone),
                FileSizes.short(context, progressTotal),
            )
        } else if (progressPercent != null) {
            stringResource(R.string.send_queue_sending_progress, progressPercent)
        } else {
            stringResource(R.string.send_queue_sending)
        }
        is FfiQueueStatus.Failed -> stringResource(R.string.send_queue_failed_reason, queueReason(status.error))
        is FfiQueueStatus.Expired -> stringResource(R.string.send_queue_expired_reason, queueReason(status.error))
    }
    val statusColor = when (status) {
        is FfiQueueStatus.Failed -> MaterialTheme.colorScheme.error
        else -> MaterialTheme.colorScheme.onSurfaceVariant
    }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Icon(
                painter = painterResource(kindIcon),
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
                        text = displayTitle,
                        style = MaterialTheme.typography.titleSmall,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                    if (showPeerChip && item.peerName.isNotBlank()) {
                        Text(
                            text = item.peerName,
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSecondaryContainer,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier
                                .bentoWell(
                                    cornerRadius = 8.dp,
                                    fillColor = MaterialTheme.colorScheme.secondaryContainer,
                                )
                                .padding(horizontal = 6.dp, vertical = 2.dp),
                        )
                    }
                }
                Spacer(Modifier.height(2.dp))
                Text(
                    text = statusText,
                    style = MaterialTheme.typography.bodySmall,
                    color = statusColor,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            when (status) {
                is FfiQueueStatus.Waiting, is FfiQueueStatus.Sending -> {
                    IconButton(
                        onClick = onCancel,
                        modifier = Modifier.size(32.dp),
                    ) {
                        Icon(
                            painter = painterResource(NectarIcons.Close),
                            contentDescription = stringResource(R.string.transfer_cancel_named, displayTitle),
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.size(NectarIconSize.Sm),
                        )
                    }
                }
                is FfiQueueStatus.Failed -> {
                    TextButton(onClick = onRetry) {
                        Text(stringResource(R.string.send_queue_retry))
                    }
                    TextButton(onClick = onCancel) {
                        Text(stringResource(R.string.send_queue_dismiss))
                    }
                }
                is FfiQueueStatus.Expired -> {
                    TextButton(onClick = onCancel) {
                        Text(stringResource(R.string.send_queue_dismiss))
                    }
                }
            }
        }
        if (status is FfiQueueStatus.Sending && isFileKind) {
            val reducedMotion = LocalReducedMotion.current
            if (progressPercent != null) {
                LinearProgressIndicator(
                    progress = { progressPercent / 100f },
                    modifier = Modifier.fillMaxWidth(),
                )
            } else if (reducedMotion) {
                LinearProgressIndicator(
                    progress = { 0.5f },
                    modifier = Modifier.fillMaxWidth(),
                )
            } else {
                LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
            }
        }
    }
}

/** The localized fallback label for a queue item whose title is empty. */
private fun queueKindLabel(kind: FfiQueueKind): Int = when (kind) {
    FfiQueueKind.CLIPBOARD -> R.string.queue_kind_clipboard
    FfiQueueKind.CLIPBOARD_IMAGE -> R.string.queue_kind_clipboard_image
    FfiQueueKind.FILES -> R.string.queue_kind_files
    FfiQueueKind.FOLDER -> R.string.queue_kind_folder
    FfiQueueKind.LINK -> R.string.queue_kind_link
    FfiQueueKind.HANDOFF_DOCUMENT -> R.string.queue_kind_document
    FfiQueueKind.RECORDING -> R.string.queue_kind_recording
    FfiQueueKind.TASK_NOTIFY -> R.string.queue_kind_task_alert
    FfiQueueKind.CAMERA_REQUEST -> R.string.queue_kind_camera_request
}
