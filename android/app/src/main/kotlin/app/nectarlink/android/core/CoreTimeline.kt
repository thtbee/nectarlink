// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.content.Context
import android.util.Log
import app.nectarlink.android.R
import app.nectarlink.android.clipboard.ClipboardNotifications
import app.nectarlink.android.files.ReceivedFiles
import app.nectarlink.android.files.UnsavedFiles
import app.nectarlink.android.tasks.DeskTaskStore
import app.nectarlink.core.NectarlinkException
import app.nectarlink.core.NectarlinkNode
import app.nectarlink.core.TimelineEntry
import app.nectarlink.core.TimelineKind
import app.nectarlink.core.TimelinePage
import app.nectarlink.core.TransferDirection
import app.nectarlink.core.TransferStatus
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * [Core]'s timeline, the chats on it (#698), and the local data the phone keeps
 * (retention counts, caches, Clear everything).
 *
 * Holds no node: each read asks [host] for the running one, so a reload left
 * over from a stopped run finds none and changes nothing.
 */
internal class CoreTimeline(
    private val host: CoreHost,
    /** Reads the clipboard history again (Clear everything empties it). */
    private val refreshClipboardHistory: () -> Unit,
    /** Reads the send queue again (Clear everything empties it). */
    private val refreshSendQueue: () -> Unit,
) {
    private val context: Context get() = host.context
    private val node: NectarlinkNode? get() = host.node

    private val _revision = MutableStateFlow(0)
    private val _chatUnsupported = MutableStateFlow<Set<String>>(emptySet())

    /** Changes each time the timeline was read again after a change: what's on it may differ. */
    val revision: StateFlow<Int> = _revision.asStateFlow()

    /** Devices whose app turned a note down as unknown, until they connect again. */
    val chatUnsupported: StateFlow<Set<String>> = _chatUnsupported.asStateFlow()

    private val reload = Coalesced(host.scope, Dispatchers.IO) { refresh() }

    /** Reads the timeline again after a burst of changes, one read at a time. */
    fun requestReload() {
        reload.request()
    }

    /** [deviceId] connected again or was unpaired: it may take notes now. */
    fun chatMayWork(deviceId: String) {
        _chatUnsupported.update { it - deviceId }
    }

    /** Reads the first page of the timeline again; nothing while no node runs. */
    fun refresh() {
        val currentNode = node ?: return
        val retention = runCatching { currentNode.timelineRetention() }.getOrNull()
        val page = runCatching { currentNode.timelinePage(null, null, null, 0u, 100u) }.getOrNull()
        host.updateState {
            it.copy(
                timeline = page?.items ?: it.timeline,
                timelineTotal = page?.total ?: it.timelineTotal,
                timelineHasMore = page?.hasMore ?: it.timelineHasMore,
                timelineRetentionDays = retention?.maxDays ?: it.timelineRetentionDays,
            )
        }
        _revision.update { it + 1 }
        refreshDataRetention()
    }

    suspend fun queryPage(
        kind: TimelineKind?,
        deviceId: String?,
        search: String?,
        offset: UInt,
        limit: UInt,
    ): TimelinePage? = withContext(Dispatchers.IO) {
        host.awaitStart()
        runCatching { node?.timelinePage(kind, deviceId, search, offset, limit) }.getOrNull()
    }

    // ---- Chat (#698) ----

    /**
     * The newest [limit] entries of the chat with [deviceId] (newest first):
     * its notes and the files, photos and recordings sent between the two,
     * and whether there are more.
     */
    suspend fun chatEntries(deviceId: String, limit: Int): Pair<List<TimelineEntry>, Boolean>? =
        withContext(Dispatchers.IO) {
            host.awaitStart()
            val currentNode = node ?: return@withContext null
            val reads = app.nectarlink.android.ui.chat.CHAT_KINDS.map { kind ->
                newestEntries(currentNode, kind, deviceId, limit) ?: return@withContext null
            }
            app.nectarlink.android.ui.chat.newestOf(reads, limit)
        }

    /** The newest [limit] entries of one kind for [deviceId] (newest first), and whether there are more. */
    private fun newestEntries(
        node: NectarlinkNode,
        kind: TimelineKind,
        deviceId: String,
        limit: Int,
    ): Pair<List<TimelineEntry>, Boolean>? {
        val items = ArrayList<TimelineEntry>()
        var hasMore = true
        while (hasMore && items.size < limit) {
            val pageSize = minOf(CHAT_PAGE, limit - items.size).toUInt()
            val page = runCatching {
                node.timelinePage(kind, deviceId, null, items.size.toUInt(), pageSize)
            }.getOrNull() ?: return null
            items += page.items
            hasMore = page.hasMore && page.items.isNotEmpty()
        }
        return items to hasMore
    }

    /**
     * Writes a note to [deviceId]: it goes out now, or once the device connects. False (with a
     * message, or the composer saying why) if it couldn't be kept.
     */
    suspend fun sendChat(deviceId: String, text: String): Boolean = withContext(Dispatchers.IO) {
        host.awaitStart()
        val currentNode = node ?: return@withContext false
        try {
            currentNode.sendChat(deviceId, text)
            true
        } catch (e: NectarlinkException) {
            onChatFailed(deviceId, e)
            false
        }
    }

    /** Lets a note that couldn't be sent to [deviceId] wait to go out again. */
    fun retryChat(deviceId: String, noteId: String) {
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            try {
                node?.retryChat(deviceId, noteId)
            } catch (e: NectarlinkException) {
                // Sent or deleted already: the chat shows that once it reads the timeline again.
                if (e !is NectarlinkException.NotFound) host.message(host.describe(e))
            }
        }
    }

    /** Changes a note this phone sent [deviceId]; false (with a message) if it couldn't. */
    suspend fun editChat(deviceId: String, noteId: String, text: String): Boolean = withContext(Dispatchers.IO) {
        host.awaitStart()
        val currentNode = node ?: return@withContext false
        try {
            currentNode.editChat(deviceId, noteId, text)
            true
        } catch (e: NectarlinkException) {
            onChatFailed(deviceId, e)
            false
        }
    }

    /** Deletes a note in the chat with [deviceId], here and there. */
    fun deleteChat(deviceId: String, noteId: String) {
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            val currentNode = node ?: return@launch
            try {
                currentNode.deleteChat(deviceId, noteId)
            } catch (e: NectarlinkException) {
                // Already gone: the chat shows that once it reads the timeline again.
                if (e !is NectarlinkException.NotFound) host.message(host.describe(e))
            }
        }
    }

    /** Deletes this phone's copy of every note in the chat with [deviceId]. Its files stay on the timeline. */
    fun clearChat(deviceId: String) {
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            runCatching { node?.clearChatNotes(deviceId) }.onFailure {
                Log.w(TAG, "couldn't clear a chat", it)
                host.message(context.getString(R.string.data_clear_failed))
            }
            refresh()
        }
    }

    private fun onChatFailed(deviceId: String, e: NectarlinkException) {
        when (e) {
            // The composer says so from now on.
            is NectarlinkException.Unsupported -> _chatUnsupported.update { it + deviceId }
            is NectarlinkException.Offline -> host.message(
                context.getString(R.string.chat_not_connected, host.state.value.nameOf(deviceId).orEmpty()),
            )
            else -> host.message(host.describe(e))
        }
    }

    fun setRetentionDays(days: UInt) {
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            runCatching { node?.setTimelineRetention(days, MAX_ENTRIES) }
            refresh()
        }
    }

    fun deleteEntry(id: Long) {
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            runCatching { node?.deleteTimelineEntry(id) }
            refresh()
        }
    }

    fun clear() {
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            runCatching { node?.clearTimeline() }.onFailure {
                Log.w(TAG, "couldn't clear the Timeline", it)
                host.message(context.getString(R.string.data_clear_failed))
            }
            refresh()
        }
    }

    // ---- Data retention & Clear everything ----

    fun pruneOldTempCaches() {
        val cutoff = System.currentTimeMillis() - 24L * 60 * 60 * 1000
        ReceivedFiles.pruneShareCache(context, cutoff)
        // A file from a PC that Android cut off halfway stays in the last one.
        listOf("continuity_camera", "clipboard", PC_DOWNLOADS).forEach { dirName ->
            java.io.File(context.cacheDir, dirName).listFiles()?.forEach { file ->
                if (file.isFile && file.lastModified() in 1 until cutoff) {
                    runCatching { file.delete() }
                }
            }
        }
    }

    fun refreshDataRetention() {
        val counts = runCatching { node?.dataRetentionCounts() }.getOrNull()
        val photoFiles = listOf("continuity_camera", "clipboard").sumOf { dirName ->
            java.io.File(context.cacheDir, dirName).listFiles()?.count { it.isFile } ?: 0
        }
        val mmsFiles = java.io.File(context.cacheDir, "mms")
            .listFiles()
            ?.count { it.isFile && it.name.endsWith(".mms", ignoreCase = true) } ?: 0
        host.updateState {
            it.copy(
                receivedFileRecords = counts?.receivedFileRecords?.toInt() ?: it.receivedFileRecords,
                cachedPhotoFiles = photoFiles,
                cachedMmsFiles = mmsFiles,
            )
        }
    }

    fun clearMessageCache() {
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            java.io.File(context.cacheDir, "mms").listFiles()?.forEach { file ->
                if (file.isFile && file.name.endsWith(".mms", ignoreCase = true)) {
                    runCatching { file.delete() }
                }
            }
            runCatching { node?.clearMessageCache() }.onFailure {
                Log.w(TAG, "couldn't clear the message cache", it)
                host.message(context.getString(R.string.data_clear_failed))
            }
            refreshDataRetention()
        }
    }

    fun clearPhotoThumbnailsCache() {
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            ClipboardNotifications.dismiss(context)
            listOf("continuity_camera", "clipboard", "clipboard_save_tmp").forEach { dirName ->
                java.io.File(context.cacheDir, dirName).listFiles()?.forEach { file ->
                    runCatching { file.deleteRecursively() }
                }
            }
            refreshDataRetention()
        }
    }

    fun clearReceivedFileHistory() {
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            clearReceivedCache()
            host.updateState { s -> s.copy(transfers = s.transfers.filterNot { it.isFinished() }) }
            runCatching { node?.clearReceivedFileHistory() }.onFailure {
                Log.w(TAG, "couldn't clear the received file history", it)
                host.message(context.getString(R.string.data_clear_failed))
            }
            refresh()
            refreshDataRetention()
        }
    }

    /**
     * Empties the cache received files pass through, but for those that aren't in Downloads
     * or the picked folder yet: the other device was told they arrived, and "Try again" on
     * their notification still saves them. What a transfer brings in now stays as well.
     */
    private fun clearReceivedCache() {
        java.io.File(context.cacheDir, ReceivedFiles.SHARE_CACHE).listFiles()?.forEach { file ->
            runCatching { file.deleteRecursively() }
        }
        // Listed before the transfers are looked at: whatever one brings in after that isn't in it.
        val found = ReceivedFiles.cached(context).listFiles().orEmpty()
        val incoming = host.state.value.transfers.filter { it.direction == TransferDirection.INCOMING }
        // It may have put a file here a moment ago, and not said so yet.
        if (incoming.any { it.status is TransferStatus.Running }) return
        // One that just ended is written down among the unsaved ones a moment later.
        val unsaved = (incoming + UnsavedFiles.all(context).map { it.transfer })
            .flatMap { (it.status as? TransferStatus.Done)?.saved.orEmpty() }
            .map { java.io.File(it).canonical() }
        for (file in found) {
            if (file.name == ".nectarlink-incoming") continue
            val here = file.canonical()
            // The file itself, or one in this folder.
            if (unsaved.none { it.startsWith(here) }) runCatching { file.deleteRecursively() }
        }
    }

    private fun java.io.File.canonical(): java.io.File = runCatching { canonicalFile }.getOrDefault(absoluteFile)

    fun clearEverything() {
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            val failed = runCatching { node?.clearAllLocalData() }
                .onFailure { Log.w(TAG, "couldn't clear local data", it) }
                .isFailure
            ClipboardNotifications.dismiss(context)
            DeskTaskStore.get(context).clear()
            listOf("mms", "continuity_camera", "clipboard", "clipboard_save_tmp", PC_DOWNLOADS).forEach { dirName ->
                java.io.File(context.cacheDir, dirName).listFiles()?.forEach { file ->
                    runCatching { file.deleteRecursively() }
                }
            }
            clearReceivedCache()
            host.updateState { s -> s.copy(transfers = s.transfers.filterNot { it.isFinished() }) }
            refreshClipboardHistory()
            refresh()
            refreshSendQueue()
            refreshDataRetention()
            host.message(
                context.getString(if (failed) R.string.data_clear_failed else R.string.data_cleared_everything_toast),
            )
        }
    }

    internal companion object {
        private const val TAG = "Nectarlink"

        /** Where a file goes while it's fetched from a PC, in the app's cache. */
        const val PC_DOWNLOADS = "pc_downloads"

        /** The most entries the core gives in one page (`MAX_TIMELINE_PAGE_LIMIT`). */
        const val CHAT_PAGE = 250

        /** The most entries the Timeline keeps, however long it keeps them. */
        const val MAX_ENTRIES = 5_000u
    }
}
