// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.content.Context
import android.net.Uri
import android.util.Log
import app.nectarlink.android.R
import app.nectarlink.android.clipboard.PhoneClipboard
import app.nectarlink.android.files.OutgoingFiles
import app.nectarlink.android.files.ReceiveDestination
import app.nectarlink.android.files.ReceiveStarts
import app.nectarlink.android.files.ReceivedFiles
import app.nectarlink.android.files.TransferNotifications
import app.nectarlink.android.files.TransferPower
import app.nectarlink.android.files.UnsavedFiles
import app.nectarlink.android.files.transferTitle
import app.nectarlink.android.recorder.DeliveryState
import app.nectarlink.android.recorder.RecordingsStore
import app.nectarlink.android.recorder.SavedRecording
import app.nectarlink.core.FileToSend
import app.nectarlink.core.NectarlinkException
import app.nectarlink.core.NectarlinkNode
import app.nectarlink.core.RecordingMarker
import app.nectarlink.core.TimelineKind
import app.nectarlink.core.Transfer
import app.nectarlink.core.TransferDirection
import app.nectarlink.core.TransferStatus
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * [Core]'s file transfers: sending files and folders, the send queue, what a
 * transfer event does besides the state fold, and voice recordings on their way
 * to a PC.
 *
 * Holds no node: each send or queue read asks [host] for the running one, so
 * work left over from a stopped run finds none and stops where Core's own code
 * stopped.
 */
internal class CoreTransfers(
    private val host: CoreHost,
    private val recordings: RecordingsStore,
    private val timeline: CoreTimeline,
    /** A notice that something was queued for an offline PC, with Undo. */
    private val queued: (Core.OfflineQueuedNotice) -> Unit,
    /** The queue as just read: clips that failed may go again (#1197). */
    private val onQueueRead: (List<QueueItemUi>) -> Unit,
    /** The phone's elapsed realtime in ms; tests give their own clock. */
    private val elapsedRealtime: () -> Long = { android.os.SystemClock.elapsedRealtime() },
) {
    private val context: Context get() = host.context
    private val node: NectarlinkNode? get() = host.node

    /** When each running transfer's progress last reached the UI. */
    private val lastTransferUiEmitMs = ConcurrentHashMap<String, Long>()

    /**
     * Whether [transfer]'s event is only progress on a transfer the UI showed running
     * less than 100 ms ago, and so isn't folded. Checked before the fold, as always.
     */
    fun skipsProgress(transfer: Transfer): Boolean {
        val isRunningProgress = transfer.status is TransferStatus.Running &&
            transfer.done > 0uL &&
            (transfer.total == 0uL || transfer.done < transfer.total)
        if (isRunningProgress) {
            val now = elapsedRealtime()
            val prev = lastTransferUiEmitMs[transfer.id] ?: 0L
            val wasRunning = host.state.value.transfers.firstOrNull { it.id == transfer.id }?.status is TransferStatus.Running
            if (wasRunning && now - prev < 100L) {
                return true
            }
            lastTransferUiEmitMs[transfer.id] = now
        } else {
            lastTransferUiEmitMs.remove(transfer.id)
        }
        return false
    }

    /** What a transfer event does after the fold: power, notifications, recordings, received files. */
    fun onTransfer(transfer: Transfer) {
        if (transfer.direction == TransferDirection.INCOMING) {
            // One that failed may be sent again, and goes on where it was.
            if (transfer.status is TransferStatus.Cancelled) {
                ReceiveStarts.forget(context, transfer.id)
            } else {
                ReceiveStarts.note(context, transfer.id)
            }
        }
        val pc = host.state.value.nameOf(transfer.deviceId).orEmpty()
        val pcOnline = host.state.value.device(transfer.deviceId)?.online == true
        TransferPower.update(context, transfer, host.state.value.device(transfer.deviceId)?.link)
        recordings.onTransferEvent(transfer, pcOnline)
        TransferNotifications.update(context, transfer, pc)
        if (transfer.direction == TransferDirection.OUTGOING && transfer.isFinished()) {
            if (OutgoingFiles.onOutgoingTransferFinished(transfer.id)) {
                refreshSendQueue()
            }
        }
        val fetched = transfer.direction == TransferDirection.INCOMING && transfer.isFinished() &&
            fetching.remove(fetchKey(transfer.deviceId, transfer.names.firstOrNull().orEmpty()))
        val done = transfer.status as? TransferStatus.Done ?: return
        if (transfer.direction != TransferDirection.INCOMING) {
            host.scope.launch(Dispatchers.IO) { timeline.refreshDataRetention() }
            return
        }
        val into = ReceiveStarts.of(context, transfer.id)
        // Into Downloads or the picked folder, for what came into the app's cache, then tell the user.
        host.scope.launch(Dispatchers.IO) {
            if (transfer.shareOnArrival) timeline.pruneOldTempCaches()
            UnsavedFiles.add(context, transfer, pc, into)
            ReceiveStarts.forget(context, transfer.id)
            saveReceived(transfer, done.saved, pc, into, toClipboard = !fetched)
        }
    }

    /** Files asked for from here, by PC and name, until their transfer ends. */
    private val fetching = ConcurrentHashMap.newKeySet<String>()

    private fun fetchKey(pcId: String, name: String) = "$pcId/$name"

    /** Gets the file at [path] on [pcId] as a transfer; [onStarted] hears whether it's on its way. */
    fun fetchFromPc(pcId: String, path: String, onStarted: (Boolean) -> Unit) {
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            // Before it starts: a small file can be here before the call returns.
            val key = fetchKey(pcId, path.substringAfterLast('/'))
            fetching += key
            val started = runCatching {
                checkNotNull(node).saveRemoteStorage(pcId, path, ReceivedFiles.receiveInto(context).absolutePath)
            }.onFailure {
                fetching -= key
                Log.i(TAG, "can't get a file from a PC: ${it.javaClass.name}")
            }.isSuccess
            withContext(Dispatchers.Main) { onStarted(started) }
        }
    }

    /** Transfers whose files are being put in Downloads, or found there, now. */
    private val saving = ConcurrentHashMap.newKeySet<String>()

    /**
     * Copies a finished transfer's files from the cache to Downloads or [into], the folder
     * the user had picked when it began, unless they came straight there, and tells the user.
     * What can't be copied stays in the cache; with [tellFailure] a notification says so.
     * A single file goes on the clipboard too, unless it's late or was fetched from here
     * ([toClipboard]): then it isn't something the PC just sent.
     */
    private fun saveReceived(
        transfer: Transfer,
        items: List<String>,
        pc: String,
        into: ReceiveDestination.Picked?,
        toClipboard: Boolean = false,
        tellFailure: Boolean = true,
    ) {
        if (!saving.add(transfer.id)) return
        try {
            val failed = mutableListOf<java.io.File>()
            val published = ReceivedFiles.publish(
                context, items.map { java.io.File(it) }, into, forSharing = transfer.shareOnArrival, onFailed = failed::add,
            )
            ReceivedFiles.noteSavedIn(transfer.id, published)
            if (failed.isEmpty()) UnsavedFiles.remove(context, transfer.id)
            if (published.isNotEmpty()) {
                if (toClipboard && published.size == 1 && transfer.files <= 1u && !transfer.recording) {
                    val first = published.first()
                    val label = transfer.names.firstOrNull()?.takeIf(String::isNotBlank)
                        ?: first.name.ifBlank { "File" }
                    PhoneClipboard.setFileUri(context, first.uri, label)
                }
                val title = transferTitle(context.resources, transfer)
                val detail = if (transfer.files > 1u) {
                    context.resources.getQuantityString(R.plurals.transfer_files, transfer.files.toInt(), transfer.files.toInt())
                } else {
                    ""
                }
                node?.updateTimelineByRef(
                    transfer.id,
                    TimelineKind.FILE,
                    title,
                    detail,
                    published.first().uri.toString(),
                    transfer.total,
                )
                timeline.refresh()
            } else {
                timeline.refreshDataRetention()
            }
            if (failed.isEmpty()) {
                TransferNotifications.received(context, transfer, published, pc, into)
            } else if (tellFailure) {
                val noSpace = failed.any { it.length() > it.usableSpace }
                TransferNotifications.unsaved(context, transfer, failed.size, noSpace)
            }
        } finally {
            saving.remove(transfer.id)
        }
    }

    /** "Try again" on files that couldn't be copied to Downloads. */
    fun saveAgain(id: String) {
        host.scope.launch(Dispatchers.IO) {
            val (transfer, pc, into) = UnsavedFiles.get(context, id) ?: return@launch
            saveReceived(transfer, (transfer.status as TransferStatus.Done).saved, pc, into)
        }
    }

    /** Tries files left from an earlier run once more, without a word when they still don't fit. */
    fun saveLeftovers() {
        host.scope.launch(Dispatchers.IO) {
            for ((transfer, pc, into) in UnsavedFiles.all(context)) {
                saveReceived(transfer, (transfer.status as TransferStatus.Done).saved, pc, into, tellFailure = false)
            }
        }
    }

    // ---- Recordings ----

    /** Saves a finished voice recording and sends it to the chosen PC. */
    fun onRecordingFinished(
        pcId: String,
        file: java.io.File,
        durationMs: Long,
        markers: List<RecordingMarker>,
    ): SavedRecording {
        val online = host.state.value.device(pcId)?.online == true
        val saved = recordings.add(
            file = file,
            durationMs = durationMs,
            markers = markers,
            targetPcId = pcId,
            waiting = !online,
        )
        sendSavedRecording(pcId, saved.id)
        return saved
    }

    /** Sends (or re-sends) a saved voice recording and its markers to `pcId`. */
    fun sendSavedRecording(pcId: String, recordingId: String) {
        val rec = recordings.get(recordingId) ?: return
        val file = recordings.fileFor(rec)
        if (!file.exists()) return
        val online = host.state.value.device(pcId)?.online == true
        recordings.updateDelivery(
            id = recordingId,
            pcId = pcId,
            transferId = rec.transferId,
            delivery = if (online) DeliveryState.Sending else DeliveryState.Waiting,
        )
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            val node = node ?: return@launch
            try {
                val tid = node.sendRecording(
                    pcId,
                    FileToSend.Path(
                        path = file.absolutePath,
                        name = file.name,
                        folder = null,
                    ),
                    rec.markers,
                )
                val nowOnline = host.state.value.device(pcId)?.online == true
                val existing = host.state.value.transfers.firstOrNull { it.id == tid }
                val delivery = when (existing?.status) {
                    is TransferStatus.Done -> DeliveryState.Sent
                    is TransferStatus.Running -> DeliveryState.Sending
                    is TransferStatus.Waiting -> DeliveryState.Waiting
                    else -> if (nowOnline) DeliveryState.Sending else DeliveryState.Waiting
                }
                recordings.updateDelivery(
                    id = recordingId,
                    pcId = pcId,
                    transferId = tid,
                    delivery = delivery,
                )
            } catch (e: NectarlinkException) {
                val name = host.state.value.nameOf(pcId).orEmpty()
                when (e) {
                    is NectarlinkException.Denied -> {
                        recordings.updateDelivery(recordingId, pcId, null, DeliveryState.Denied)
                        host.message(context.getString(R.string.recorder_denied_text, name))
                    }
                    is NectarlinkException.Offline -> {
                        recordings.updateDelivery(recordingId, pcId, null, DeliveryState.Waiting)
                    }
                    is NectarlinkException.QueueFull -> {
                        recordings.updateDelivery(recordingId, pcId, null, DeliveryState.Failed)
                        reportQueueFull(e)
                    }
                    else -> {
                        recordings.updateDelivery(recordingId, pcId, null, DeliveryState.Failed)
                        host.message(host.describe(e))
                    }
                }
            }
        }
    }

    /** [pcId] connected: its recordings still waiting go again, unless already on their way. */
    fun retryWaitingRecordings(pcId: String) {
        val activeIds = host.state.value.transfers.filterNot { it.isFinished() }.map { it.id }.toSet()
        for (rec in recordings.waitingForPc(pcId)) {
            if (rec.transferId == null || rec.transferId !in activeIds) {
                sendSavedRecording(pcId, rec.id)
            }
        }
    }

    // ---- Files ----

    /** Active `(pcId, sorted URI strings)` opens/enqueues so rapid duplicate sends never race (#1542). */
    private val inFlightFileSends: MutableSet<Pair<String, List<String>>> = ConcurrentHashMap.newKeySet()

    /**
     * Sends picked or shared files to a PC; problems arrive as messages.
     *
     * [onOpened] runs once every URI has been opened (or rejected), before
     * the transfer starts, so a short-lived caller can hold its temporary
     * read URI grants until the file descriptors are detached. [fromApp]: another
     * app handed them over, so the PC saves them and leaves its clipboard alone.
     */
    fun sendFiles(
        pcId: String,
        uris: List<Uri>,
        fromApp: Boolean,
        showOfflineToast: Boolean,
        onOpened: (() -> Unit)?,
    ) {
        val sendKey = if (uris.isNotEmpty()) {
            pcId to uris.map { it.toString() }.sorted()
        } else {
            null
        }
        if (sendKey != null && !inFlightFileSends.add(sendKey)) {
            runCatching { onOpened?.invoke() }
            return
        }
        host.scope.launch(Dispatchers.IO) {
            var handedToSend = false
            try {
                val opened = try {
                    OutgoingFiles.openResultAndNotify(
                        open = { OutgoingFiles.open(context, uris) },
                        onTooMany = { err ->
                            val msg = err.limit?.let { context.resources.getQuantityString(R.plurals.transfer_too_many_picked, it, it) }
                                ?: context.getString(R.string.transfer_too_many)
                            host.message(msg)
                            if (showOfflineToast) {
                                android.os.Handler(android.os.Looper.getMainLooper()).post {
                                    android.widget.Toast.makeText(context, msg, android.widget.Toast.LENGTH_LONG).show()
                                }
                            }
                        },
                        onOpened = onOpened,
                    )
                } catch (e: Exception) {
                    Log.w(TAG, "can't open outgoing files: ${e.javaClass.name}")
                    refreshSendQueue()
                    return@launch
                } ?: run {
                    refreshSendQueue()
                    return@launch
                }
                handedToSend = true
                send(
                    pcId,
                    opened.files,
                    fromApp,
                    holdToken = opened.holdToken,
                    showOfflineToast = showOfflineToast,
                    onSettled = sendKey?.let { key -> { inFlightFileSends.remove(key) } },
                )
            } finally {
                if (!handedToSend && sendKey != null) {
                    inFlightFileSends.remove(sendKey)
                }
            }
        }
    }

    /** Sends a folder the user picked, with everything in it. */
    fun sendFolder(pcId: String, tree: Uri) {
        val sendKey = pcId to listOf("tree:$tree")
        if (!inFlightFileSends.add(sendKey)) return
        host.scope.launch(Dispatchers.IO) {
            var handedToSend = false
            try {
                val opened = try {
                    OutgoingFiles.openFolder(context, tree)
                } catch (_: OutgoingFiles.TooManyFiles) {
                    refreshSendQueue()
                    host.message(context.getString(R.string.transfer_too_many))
                    return@launch
                } catch (e: Exception) {
                    Log.w(TAG, "can't read a picked folder: ${e.javaClass.name}")
                    refreshSendQueue()
                    OutgoingFiles.OpenedFiles(emptyList(), null)
                }
                handedToSend = true
                send(
                    pcId,
                    opened.files,
                    holdToken = opened.holdToken,
                    onSettled = { inFlightFileSends.remove(sendKey) },
                )
            } finally {
                if (!handedToSend) {
                    inFlightFileSends.remove(sendKey)
                }
            }
        }
    }

    /** Hands [files] to the core for [pcId] once it's up; queued for an offline PC. */
    fun send(
        pcId: String,
        files: List<FileToSend>,
        fromApp: Boolean = false,
        holdToken: Long? = null,
        showOfflineToast: Boolean = false,
        onSettled: (() -> Unit)? = null,
    ) {
        if (files.isEmpty()) {
            if (holdToken != null) {
                OutgoingFiles.releaseGrantHold(holdToken)
            }
            onSettled?.invoke()
            refreshSendQueue()
            val msg = context.getString(R.string.transfer_nothing)
            host.message(msg)
            if (showOfflineToast) {
                android.os.Handler(android.os.Looper.getMainLooper()).post {
                    android.widget.Toast.makeText(context, msg, android.widget.Toast.LENGTH_SHORT).show()
                }
            }
            return
        }
        host.scope.launch(Dispatchers.IO) {
            var handedToCore = false
            var holdSettled = false
            try {
                host.awaitStart()
                val node = node ?: return@launch
                // A LocalSend device isn't paired, so it's never online here, but a
                // send to it goes out at once rather than waiting for it.
                val isLocalSend = host.state.value.localsendPeers.any { it.id == pcId }
                val wasOnline = host.state.value.device(pcId)?.online == true || isLocalSend
                try {
                    handedToCore = true
                    val returnedId = if (fromApp) node.sendFilesFromApp(pcId, files) else node.sendFiles(pcId, files)
                    if (holdToken != null) {
                        if (isLocalSend || returnedId.startsWith("ls_")) {
                            OutgoingFiles.bindGrantHoldToTransfer(holdToken, returnedId)
                        } else {
                            OutgoingFiles.releaseGrantHold(holdToken)
                        }
                        holdSettled = true
                    }
                    refreshSendQueue()
                    if (!wasOnline) {
                        val name = host.state.value.nameOf(pcId).orEmpty()
                        val qid = runCatching { node.latestQueuedIdForPeer(pcId) }.getOrNull()
                            ?: returnedId.takeIf { it.isNotBlank() }
                        emitOfflineQueuedNotice(pcId, name, qid)
                        if (showOfflineToast) {
                            val displayName = name.ifBlank { context.getString(R.string.your_pc) }
                            val msg = context.getString(R.string.send_queue_offline_toast, displayName)
                            android.os.Handler(android.os.Looper.getMainLooper()).post {
                                android.widget.Toast.makeText(context, msg, android.widget.Toast.LENGTH_SHORT).show()
                            }
                        }
                    }
                } catch (e: NectarlinkException) {
                    if (holdToken != null && !holdSettled) {
                        OutgoingFiles.releaseGrantHold(holdToken)
                        holdSettled = true
                    }
                    refreshSendQueue()
                    if (e is NectarlinkException.QueueFull) {
                        reportQueueFull(e)
                    } else {
                        val name = host.state.value.nameOf(pcId).orEmpty()
                        host.message(
                            if (e is NectarlinkException.Denied) context.getString(R.string.transfer_off_for, name) else host.describe(e),
                        )
                    }
                }
            } finally {
                onSettled?.invoke()
                if (holdToken != null && !holdSettled) {
                    OutgoingFiles.releaseGrantHold(holdToken)
                    refreshSendQueue()
                }
                if (!handedToCore) {
                    OutgoingFiles.closeAll(files)
                }
            }
        }
    }

    fun acceptTransfer(id: String) {
        host.scope.launch(Dispatchers.IO) { runCatching { node?.acceptTransfer(id) } }
    }

    /**
     * Takes the sent, received, failed and cancelled transfers off Home. Only the list on Home:
     * the files and the Timeline keep them.
     */
    fun clearFinishedTransfers() {
        host.updateState { s -> s.copy(transfers = s.transfers.withoutFinished()) }
    }

    fun cancelTransfer(id: String) {
        host.scope.launch(Dispatchers.IO) { runCatching { node?.cancelTransfer(id) } }
    }

    fun pauseTransfer(id: String) {
        host.scope.launch(Dispatchers.IO) { runCatching { node?.pauseTransfer(id) } }
    }

    fun resumeTransfer(id: String) {
        host.scope.launch(Dispatchers.IO) { runCatching { node?.resumeTransfer(id) } }
    }

    // ---- Send Queue ----

    private val refreshQueueRunning = AtomicBoolean(false)
    private val refreshQueuePending = AtomicBoolean(false)

    /** Whether a send queue read is running or still owed (tests: one left from a stopped run lets go). */
    internal val isRefreshingQueueForTest: Boolean
        get() = refreshQueueRunning.get() || refreshQueuePending.get()

    /** Reads the send queue again, one read at a time; asked again meanwhile, it reads once more. */
    fun refreshSendQueue() {
        refreshQueuePending.set(true)
        if (!refreshQueueRunning.compareAndSet(false, true)) return
        host.scope.launch(Dispatchers.IO) {
            try {
                while (refreshQueuePending.compareAndSet(true, false)) {
                    val currentNode = node ?: break
                    val epochBeforeRead = OutgoingFiles.currentGrantEpoch()
                    val rawItems = runCatching { currentNode.sendQueue(null) }.getOrNull()
                    if (rawItems != null) {
                        val activeUris = rawItems.flatMap { it.files }.mapNotNull { it.uri }.toSet()
                        if (!OutgoingFiles.pruneUnusedGrants(context, activeUris, snapshotEpoch = epochBeforeRead)) {
                            // A grant hold changed while reading send_queue; re-loop for a fresh snapshot.
                            refreshQueuePending.set(true)
                        }
                    }
                    val items = rawItems?.map { it.toUi() }.orEmpty()
                    host.updateState { prev ->
                        val merged = items.map { item ->
                            if (item.kind.isFileBacked() && item.status is app.nectarlink.core.FfiQueueStatus.Sending) {
                                val targetId = item.activeTransferId ?: item.id
                                val liveTransfer = prev.transfers.firstOrNull {
                                    it.id == targetId && it.direction == TransferDirection.OUTGOING
                                }
                                val prevItem = prev.sendQueue.firstOrNull { it.id == item.id }
                                val liveDone = maxOf(
                                    item.bytesDone,
                                    liveTransfer?.done?.toLong() ?: 0L,
                                    prevItem?.bytesDone ?: 0L,
                                )
                                val liveTotal = if (item.totalBytes > 0L) {
                                    item.totalBytes
                                } else {
                                    liveTransfer?.total?.toLong() ?: prevItem?.totalBytes ?: 0L
                                }
                                item.copy(
                                    totalBytes = liveTotal.coerceAtLeast(0L),
                                    bytesDone = liveDone.coerceIn(0L, liveTotal.coerceAtLeast(0L)),
                                )
                            } else {
                                item
                            }
                        }
                        prev.copy(sendQueue = merged)
                    }
                    onQueueRead(items)
                }
            } finally {
                refreshQueueRunning.set(false)
                if (refreshQueuePending.get()) {
                    refreshSendQueue()
                }
            }
        }
    }

    fun cancelQueueItem(id: String) {
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            runCatching { node?.cancelQueueItem(id) }
            refreshSendQueue()
        }
    }

    /** Cancels file [index], called [name], of the queued send [id]; its others still go. */
    fun cancelQueuedFile(id: String, index: Int, name: String) {
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            // It began, or ended, since the list was drawn.
            if (runCatching { node?.cancelQueuedFile(id, index.toUInt(), name) }.getOrNull() == false) {
                host.message(context.getString(R.string.chat_cancel_too_late))
            }
            refreshSendQueue()
        }
    }

    fun cancelAllQueueItems(peerId: String?) {
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            runCatching { node?.cancelAllQueueItems(peerId) }
            refreshSendQueue()
        }
    }

    fun retryQueueItem(id: String) {
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            try {
                node?.retryQueueItem(id)
            } catch (e: NectarlinkException.QueueFull) {
                reportQueueFull(e)
            } catch (_: Exception) {
                // Handled by refresh below.
            }
            refreshSendQueue()
        }
    }

    fun dismissQueueFullNotice() {
        host.updateState { if (it.queueFullNotice != null) it.copy(queueFullNotice = null) else it }
    }

    /** The core's queue is full: Home shows why, and so does a notification. */
    fun reportQueueFull(e: NectarlinkException.QueueFull) {
        val notice = app.nectarlink.android.files.QueueFullMessages.notice(context, e)
        host.updateState { it.copy(queueFullNotice = notice) }
        TransferNotifications.queueRefused(context, notice.title, notice.message)
    }

    fun clearFinishedQueueItems(peerId: String?) {
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            runCatching { node?.clearFinishedQueueItems(peerId) }
            refreshSendQueue()
        }
    }

    /** Tells the user something for [pcId] waits in the queue, with Undo for [queueId] (the newest if null). */
    fun emitOfflineQueuedNotice(pcId: String, pcName: String, queueId: String? = null) {
        val resolvedQueueId = queueId ?: runCatching { node?.latestQueuedIdForPeer(pcId) }.getOrNull()
        val displayName = pcName.ifBlank { context.getString(R.string.your_pc) }
        val message = context.getString(R.string.send_queue_offline_toast, displayName)
        queued(
            Core.OfflineQueuedNotice(
                message = message,
                queueId = resolvedQueueId,
                peerId = pcId,
            ),
        )
    }

    private companion object {
        const val TAG = "Nectarlink"
    }
}
