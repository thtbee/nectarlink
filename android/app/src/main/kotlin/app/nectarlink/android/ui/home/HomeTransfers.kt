// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import android.os.SystemClock
import android.text.format.DateUtils
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.remember
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.material3.Button
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.LocalLinks
import app.nectarlink.android.core.isFinished
import app.nectarlink.android.files.FileSizes
import app.nectarlink.android.files.ReceivedFiles
import app.nectarlink.android.files.TransferNotifications
import app.nectarlink.android.files.setApart
import app.nectarlink.android.files.transferTitle
import app.nectarlink.android.ui.theme.LocalGlassTheme
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.hiveAmoledEdge
import app.nectarlink.android.ui.theme.liquidGlassCard
import app.nectarlink.core.Link
import app.nectarlink.core.Transfer
import app.nectarlink.core.TransferDirection
import app.nectarlink.core.TransferStatus

/** Running transfers and the latest finished ones. Their progress is read in [TransferRows] only. */
@Composable
internal fun TransfersCard(
    live: HomeLiveState,
    onAccept: (String) -> Unit,
    onCancel: (String) -> Unit,
    onPause: (String) -> Unit = {},
    onResume: (String) -> Unit = {},
    /** Takes the finished ones off the card; the card goes once nothing is left. */
    onClearFinished: () -> Unit = {},
) {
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
            // Same insets and title as Home's cards, so the edges line up.
            .padding(horizontal = 18.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth().heightIn(min = 28.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                stringResource(R.string.transfers_title),
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier
                    .weight(1f)
                    .semantics { heading() },
            )
            // Its label ends on the card's inset edge, like the other cards' chevrons.
            TransfersClearButton(live = live, onClearFinished = onClearFinished, modifier = Modifier.offset(x = 6.dp))
        }
        TransferRows(
            live = live,
            limit = null,
            onAccept = onAccept,
            onCancel = onCancel,
            onPause = onPause,
            onResume = onResume,
        )
    }
}

/** Clear on Transfers: takes the finished ones off. There only while there are some. */
@Composable
internal fun TransfersClearButton(
    live: HomeLiveState,
    onClearFinished: () -> Unit,
    modifier: Modifier = Modifier,
) {
    if (!live.transfers.transfers.any { it.isFinished() }) return
    val clearDescription = stringResource(R.string.transfers_clear_description)
    TextButton(
        onClick = onClearFinished,
        contentPadding = PaddingValues(horizontal = 6.dp, vertical = 0.dp),
        modifier = modifier
            .heightIn(min = 28.dp)
            .semantics { contentDescription = clearDescription },
    ) {
        Text(
            stringResource(R.string.transfers_clear),
            style = MaterialTheme.typography.labelMedium,
        )
    }
}

/**
 * The transfers, newest first: all of them, or the latest [limit] and how many more.
 * The one place Home reads transfer progress, so a progress tick recomposes these rows only.
 */
@Composable
internal fun TransferRows(
    live: HomeLiveState,
    limit: Int?,
    onAccept: (String) -> Unit,
    onCancel: (String) -> Unit,
    onPause: (String) -> Unit = {},
    onResume: (String) -> Unit = {},
) {
    val slice = live.transfers
    val shown = if (limit != null) slice.transfers.take(limit) else slice.transfers
    Column(
        modifier = Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        shown.forEach { transfer ->
            TransferRow(
                transfer = transfer,
                peer = slice.names[transfer.deviceId].orEmpty(),
                namePeer = slice.namePeers,
                onAccept = onAccept,
                onCancel = onCancel,
                onPause = onPause,
                onResume = onResume,
            )
        }
        MoreRowsNote(count = slice.transfers.size - shown.size)
    }
}

/**
 * One transfer: its name, a bar and how far it is, with Pause and Cancel beside them (under them
 * with large text). The line under the bar keeps its height while the numbers in it change.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun TransferRow(
    transfer: Transfer,
    peer: String,
    /** More than one device: the line names the one it's with. */
    namePeer: Boolean,
    onAccept: (String) -> Unit,
    onCancel: (String) -> Unit,
    onPause: (String) -> Unit,
    onResume: (String) -> Unit,
) {
    val context = LocalContext.current
    val incoming = transfer.direction == TransferDirection.INCOMING
    val status = transfer.status
    val title = transferTitle(context.resources, transfer)
    val peerName = peer.ifEmpty { stringResource(R.string.localsend_nearby_device) }
    val total = FileSizes.short(context, transfer.total.toLong())
    val done = FileSizes.short(context, transfer.shownDone().toLong())
    val running = status is TransferStatus.Running
    val paused = status is TransferStatus.Paused
    val waiting = status is TransferStatus.Waiting
    val known = transfer.total > 0uL
    val eta = rememberTimeLeft(transfer)
    val detail = when (status) {
        is TransferStatus.Requested -> stringResource(R.string.transfer_requested_nearby_size, peerName, total)
        is TransferStatus.Waiting ->
            if (transfer.reading != null) {
                stringResource(R.string.transfer_preparing, done, total)
            } else {
                stringResource(R.string.transfer_waiting, peerName)
            }
        is TransferStatus.Running -> listOfNotNull(
            if (known) stringResource(R.string.transfer_done_of, done, total) else done,
            eta?.let { timeLeftText(it) },
            if (!namePeer) {
                null
            } else if (incoming) {
                stringResource(R.string.clipboard_history_from, peerName)
            } else {
                stringResource(R.string.transfer_to, peerName)
            },
        ).joinToString(" · ")
        is TransferStatus.Paused -> stringResource(R.string.transfer_paused_progress, done, total)
        is TransferStatus.Done -> {
            val savedIn = ReceivedFiles.savedIn.collectAsStateWithLifecycle().value[transfer.id]
            when {
                !incoming -> stringResource(R.string.transfer_sent_to, peerName)
                savedIn != null -> stringResource(R.string.transfer_received_from, peerName, context.setApart(savedIn))
                // Still being copied there, or it couldn't be.
                else -> stringResource(R.string.clipboard_history_from, peerName)
            }
        }
        is TransferStatus.Cancelled -> stringResource(R.string.transfer_cancelled)
        is TransferStatus.Failed -> when (TransferNotifications.shownReason(status.reason, incoming)) {
            "denied" -> stringResource(R.string.transfer_denied, peerName)
            "unreachable" -> stringResource(R.string.transfer_unreachable, peerName)
            "noSpace" -> stringResource(R.string.transfer_no_space)
            "integrity" -> stringResource(R.string.transfer_failed_integrity)
            "shareAgain" -> stringResource(R.string.transfer_share_again)
            "noSpaceToWait" -> stringResource(R.string.transfer_no_space_to_wait)
            else -> stringResource(R.string.transfer_failed)
        }
    }
    val active = running || paused || waiting
    val buttons: @Composable () -> Unit = {
        val pauseLabel = stringResource(if (paused) R.string.transfer_resume_named else R.string.transfer_pause_named, title)
        val cancelLabel = stringResource(R.string.transfer_cancel_named, title)
        TextButton(
            onClick = { if (paused) onResume(transfer.id) else onPause(transfer.id) },
            modifier = Modifier.semantics { contentDescription = pauseLabel },
        ) { Text(stringResource(if (paused) R.string.transfer_resume else R.string.transfer_pause)) }
        TextButton(
            onClick = { onCancel(transfer.id) },
            modifier = Modifier.semantics { contentDescription = cancelLabel },
        ) { Text(stringResource(R.string.action_cancel)) }
    }
    val largeText = LocalDensity.current.fontScale >= 1.5f
    Column(modifier = Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
                if (active) {
                    Spacer(Modifier.height(6.dp))
                    TransferBar(transfer, known, waiting || paused)
                }
                Spacer(Modifier.height(4.dp))
                Text(
                    detail,
                    style = MaterialTheme.typography.bodySmall.copy(fontFeatureSettings = "tnum"),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    minLines = if (running) 2 else 1,
                    maxLines = if (running) 2 else 3,
                    overflow = TextOverflow.Ellipsis,
                    // Its end is said by itself; the numbers on the way aren't.
                    modifier = if (active) Modifier else Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                )
            }
            if (active && !largeText) buttons()
        }
        if (active && largeText) FlowRow { buttons() }
        if (status is TransferStatus.Requested) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = { onAccept(transfer.id) }) { Text(stringResource(R.string.action_accept)) }
                OutlinedButton(onClick = { onCancel(transfer.id) }) { Text(stringResource(R.string.action_decline)) }
            }
        }
    }
}

/** The bytes a transfer's bar counts: read so far while its files are being prepared, then sent or received. */
internal fun Transfer.shownDone(): ULong = reading ?: done

/** How far it is, or, while nobody has said how much there is, a bar that only says it's going. */
@Composable
private fun TransferBar(transfer: Transfer, known: Boolean, quiet: Boolean) {
    val alpha = if (quiet) 0.5f else 1f
    val color = MaterialTheme.colorScheme.primary.copy(alpha = alpha)
    val track = MaterialTheme.colorScheme.secondaryContainer.copy(alpha = alpha)
    val bar = Modifier.fillMaxWidth()
    when {
        known -> {
            val progress = (transfer.shownDone().toDouble() / transfer.total.toDouble()).toFloat().coerceIn(0f, 1f)
            LinearProgressIndicator(progress = { progress }, color = color, trackColor = track, modifier = bar)
        }
        // Nothing moves with reduced motion or while it waits: the line under it says what's going on.
        quiet || LocalReducedMotion.current ->
            LinearProgressIndicator(progress = { 0f }, color = color, trackColor = track, modifier = bar.clearAndSetSemantics {})
        else -> LinearProgressIndicator(color = color, trackColor = track, modifier = bar)
    }
}

/** How long a transfer still takes, going by how fast it went since it was first seen here. */
internal class TransferPace(private val now: () -> Long) {
    private var startAt = 0L
    private var startDone = 0L

    /** Seconds left with [done] of [total] bytes there, or null while it's too early to say. */
    fun left(done: Long, total: Long): Long? {
        val at = now()
        if (startAt == 0L || done < startDone) {
            startAt = at
            startDone = done
            return null
        }
        val elapsed = at - startAt
        val moved = done - startDone
        if (elapsed < MIN_ELAPSED_MS || moved <= 0 || total <= done) return null
        return ((total - done).toDouble() * elapsed / moved / 1000).toLong().coerceAtLeast(1)
    }

    private companion object {
        const val MIN_ELAPSED_MS = 2_000L
    }
}

@Composable
private fun rememberTimeLeft(transfer: Transfer): Long? {
    // A pause isn't pace: it starts over when the transfer goes on.
    val running = transfer.status is TransferStatus.Running
    val pace = remember(transfer.id, running) { TransferPace(SystemClock::elapsedRealtime) }
    return if (running) pace.left(transfer.done.toLong(), transfer.total.toLong()) else null
}

/** "about 40 s" or "about 3 min": tens of seconds, then minutes, so it doesn't flicker. */
@Composable
private fun timeLeftText(seconds: Long): String = if (seconds < 60) {
    stringResource(R.string.transfer_left_seconds, ((seconds + 9) / 10 * 10).toInt())
} else {
    stringResource(R.string.transfer_left_minutes, ((seconds + 59) / 60).toInt())
}

/** Whether the phone serves its own hotspot and is on no other network ([CoreState.onOwnHotspot]), for [linkText]. */
internal val LocalOnOwnHotspot = compositionLocalOf { false }

@Composable
internal fun linkText(link: Link): String {
    val onOwnHotspot = LocalOnOwnHotspot.current
    return linkText(link, onOwnHotspot)
}

@Composable
private fun linkText(link: Link, onOwnHotspot: Boolean): String = when (link) {
    is Link.Online -> when {
        link.relayed -> stringResource(R.string.link_away)
        link.bluetooth -> stringResource(R.string.link_bluetooth)
        link.usb -> if (link.rttMs >= 1u) stringResource(R.string.link_usb_rtt, link.rttMs.toInt()) else stringResource(R.string.link_usb)
        link.usbNetwork -> if (link.rttMs >= 1u) {
            stringResource(R.string.link_usb_network_rtt, link.rttMs.toInt())
        } else {
            stringResource(R.string.link_usb_network)
        }
        // The phone isn't on Wi-Fi, but the PC is on its hotspot (#1351).
        LocalLinks.overOwnHotspot(link, onOwnHotspot) -> if (link.rttMs >= 1u) {
            stringResource(R.string.link_hotspot_rtt, link.rttMs.toInt())
        } else {
            stringResource(R.string.link_hotspot)
        }
        link.rttMs >= 1u -> stringResource(R.string.link_online_rtt, link.rttMs.toInt())
        else -> stringResource(R.string.link_online)
    }
    Link.Connecting -> stringResource(R.string.link_connecting)
    is Link.Offline -> when (val seen = link.lastSeen) {
        null -> stringResource(R.string.link_never)
        else -> {
            val now = System.currentTimeMillis()
            if (now - seen * 1000 < DateUtils.MINUTE_IN_MILLIS) {
                stringResource(R.string.link_offline_now)
            } else {
                stringResource(
                    R.string.link_offline_seen,
                    DateUtils.getRelativeTimeSpanString(seen * 1000, now, DateUtils.MINUTE_IN_MILLIS),
                )
            }
        }
    }
}
