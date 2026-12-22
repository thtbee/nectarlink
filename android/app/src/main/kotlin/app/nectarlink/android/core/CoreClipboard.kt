// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.core

import android.content.Context
import android.net.Uri
import android.os.Build
import android.util.Log
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.R
import app.nectarlink.android.clipboard.AutoClipboardImage
import app.nectarlink.android.clipboard.ClipboardNotifications
import app.nectarlink.android.clipboard.ClipboardSaver
import app.nectarlink.android.clipboard.PhoneClipboard
import app.nectarlink.android.clipboard.StartupClipboardSync
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.links.LinkNotifications
import app.nectarlink.android.photos.RecentPhotos
import app.nectarlink.core.ClipboardItemKind
import app.nectarlink.core.FfiQueueStatus
import app.nectarlink.core.NectarlinkException
import app.nectarlink.core.NectarlinkNode
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/**
 * [Core]'s clipboard: sending clips and images, what Elevated sees copied, screenshots,
 * the startup sync (#1315), the clipboard history, and clips left in the queue (#1197).
 *
 * Holds no node: each send asks [host] for the running one, so work left over from a
 * stopped run finds none and sends nothing. The startup sync is bound to its run by the
 * run's number, which [onRunStarted] moves on at each start.
 */
internal class CoreClipboard(
    private val host: CoreHost,
    private val timeline: CoreTimeline,
    private val transfers: CoreTransfers,
    /** A notice that a clip was queued for an offline PC, with Undo. */
    private val queued: (Core.OfflineQueuedNotice) -> Unit,
    /** An action to offer for clipboard text that just arrived. */
    private val suggested: (Core.ClipSuggestionNotice) -> Unit,
    /** The moment a PC that just connected gets before a failed clip is sent to it again. */
    private val resendSettle: suspend () -> Unit = { delay(CLIP_RESEND_SETTLE_MS) },
) {
    private val context: Context get() = host.context
    private val node: NectarlinkNode? get() = host.node

    /** A new node run is up: the startup sync looks once more, for this run. */
    fun onRunStarted() {
        val runId = startupClipboardRunSeq.incrementAndGet()
        startupClipboardGate.onCoreStarted(runId)
        trySyncStartupClipboard()
    }

    /** A clip from a PC was written here, or this one went out: nothing from before the start is newer. */
    fun onClipboardSynced() {
        startupClipboardGate.onLiveActivity(Elevated.helperGeneration)
    }

    /** Whether the clipboard is being written from this phone's own history (not to be sent back). */
    fun isLocalHistoryCopy(): Boolean = copyingClipboardHistory.get() == true

    /** Text arrived from a PC: an image announced before it isn't the latest clip anymore. */
    fun onClipboardTextReceived() {
        pendingClipboardImage.set(null)
    }

    /** An image arrived from a PC; [onClipboardReceived] offers to save it. */
    fun onClipboardImageReceived(fileName: String, mime: String) {
        pendingClipboardImage.set(PendingClipboardImage(fileName, mime, System.currentTimeMillis()))
    }

    /** Reads the history (and the timeline) again after a burst of clips, one read at a time. */
    fun requestHistoryReload() {
        clipboardHistoryReload.request()
    }

    /** Which run the startup sync belongs to (tests). */
    internal val startupRunForTest: Long get() = startupClipboardRunSeq.get()

    /** Whether [pcId]'s queued clips are being looked at (tests: a look from a stopped run lets go). */
    internal fun isSettlingForTest(pcId: String): Boolean = pcId in clipsSettling

    private val copyingClipboardHistory = ThreadLocal<Boolean>()
    private val pendingClipboardImage = java.util.concurrent.atomic.AtomicReference<PendingClipboardImage?>(null)

    private data class PendingClipboardImage(
        val fileName: String,
        val mime: String,
        val receivedAtMs: Long,
    )

    fun onClipboardReceived(pcId: String) {
        val receivedImage = pendingClipboardImage.getAndSet(null)
        if (receivedImage != null) {
            val pcName = host.state.value.nameOf(pcId).orEmpty()
            if (ClipboardSaver.autoSaveImages(context)) {
                val saved = ClipboardSaver.saveCachedImage(
                    context = context,
                    fileName = receivedImage.fileName,
                    mime = receivedImage.mime,
                    timestampMs = receivedImage.receivedAtMs,
                )
                if (saved != null) {
                    ClipboardNotifications.showSaved(context, pcName, saved.uri, saved.mime)
                } else {
                    ClipboardNotifications.showSavePrompt(context, pcName, receivedImage.fileName, receivedImage.mime)
                }
            } else {
                ClipboardNotifications.showSavePrompt(context, pcName, receivedImage.fileName, receivedImage.mime)
            }
            return
        }
        if (!app.nectarlink.android.ui.Preferences.isSuggestClipboardActionsEnabled(context)) return
        val suggestion = runCatching { node?.lastClipSuggestion() }.getOrNull() ?: return
        val pcName = host.state.value.nameOf(pcId).orEmpty()
        val from = pcName.ifEmpty { context.getString(R.string.your_pc) }
        val message = context.getString(R.string.clip_received_from, from)
        val actionLabel = LinkNotifications.actionLabel(context, suggestion.kind)
        suggested(Core.ClipSuggestionNotice(message, actionLabel, suggestion))
        LinkNotifications.showClipSuggestion(context, pcName, suggestion)
    }

    @Volatile private var lastAutoSentClip: Pair<String, String?>? = null
    @Volatile private var lastAutoSentAtMs: Long = 0L
    private val startupClipboardRunSeq = AtomicLong(0L)
    private val startupClipboardGate = StartupClipboardSync.Gate()
    private val _askStartupSync = MutableStateFlow(false)
    val askStartupSync = _askStartupSync.asStateFlow()

    fun answerStartupSync(allow: Boolean) {
        PhoneClipboard.setStartupSync(context, allow)
        _askStartupSync.value = false
        if (allow) trySyncStartupClipboard()
    }

    /**
     * With Elevated running and clipboard sharing on, reads the current clipboard
     * once when the app starts or the helper connects and syncs it like a fresh
     * copy if it is newer than what was last synced (#1315). Without Elevated,
     * nothing happens.
     */
    fun trySyncStartupClipboard() {
        if (!Elevated.helperRunning) return
        val runId = startupClipboardRunSeq.get()
        val helperGen = Elevated.helperGeneration
        if (runId <= 0L || helperGen <= 0L) return
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            val currentNode = node ?: return@launch
            if (!Elevated.helperRunning || Elevated.helperGeneration != helperGen) return@launch
            val targets = autoClipboardTargets()
            // Ask before reading the clipboard or opening the short connection window.
            if (BuildConfig.PLAY && PhoneClipboard.startupSync(context) != true) {
                if (targets.isNotEmpty() && !startupClipboardGate.isSettled(runId, helperGen)) {
                    _askStartupSync.value = PhoneClipboard.startupSync(context) == null
                }
                return@launch
            }
            val nowElapsed = android.os.SystemClock.elapsedRealtime()
            if (!startupClipboardGate.beginAttempt(
                    coreRunId = runId,
                    helperGeneration = helperGen,
                    elevatedRunning = Elevated.helperRunning,
                    hasOnlineTarget = targets.isNotEmpty(),
                    nowElapsedMs = nowElapsed,
                )
            ) {
                return@launch
            }
            var settled = false
            try {
                val read = Elevated.readClipboard()
                if (read is Elevated.ClipboardRead.Unavailable) {
                    return@launch
                }
                settled = true
                // A live copy or incoming PC clip may have arrived while the helper read was in flight.
                if (startupClipboardGate.isSettled(runId, helperGen)) return@launch
                val candidate = when (read) {
                    is Elevated.ClipboardRead.Clip -> StartupClipboardSync.Candidate(
                        text = read.text,
                        html = read.html,
                        sensitive = read.sensitive,
                        own = read.own,
                        timestampMs = read.timestampMs,
                    )
                    Elevated.ClipboardRead.Empty -> null
                    Elevated.ClipboardRead.Unavailable -> return@launch
                }
                val latestHistory = host.state.value.clipboardHistory.maxByOrNull { it.timestamp }
                val lastSynced = StartupClipboardSync.effectiveLastSynced(
                    persisted = PhoneClipboard.lastSynced(context),
                    latestHistoryTimestampSec = latestHistory?.timestamp,
                    latestHistoryText = latestHistory?.takeIf { it.kind == ClipboardItemKind.TEXT }?.text,
                )
                val recentEcho = candidate != null && PhoneClipboard.isRecentEcho(
                    candidate.text,
                    if (candidate.sensitive) null else candidate.html,
                )
                val liveTargets = autoClipboardTargets()
                val decision = StartupClipboardSync.decide(
                    elevatedRunning = Elevated.helperRunning,
                    sharingEnabled = liveTargets.isNotEmpty(),
                    candidate = candidate,
                    lastSynced = lastSynced,
                    recentEcho = recentEcho,
                    syncPasswords = PhoneClipboard.syncPasswords(context),
                    play = BuildConfig.PLAY,
                )
                when (decision) {
                    is StartupClipboardSync.Decision.SyncText -> {
                        val clipTs = candidate?.timestampMs ?: 0L
                        lastAutoSentClip = decision.text to decision.html
                        lastAutoSentAtMs = android.os.SystemClock.elapsedRealtime()
                        PhoneClipboard.recordLocalCopy(decision.text, decision.html)
                        var sentAny = false
                        for (pc in liveTargets) {
                            val startedAtMs = System.currentTimeMillis()
                            runCatching { currentNode.sendClipboardRich(pc.id, decision.text, decision.html, null) }
                                .onSuccess {
                                    noteClipSent(pc.id, startedAtMs)
                                    sentAny = true
                                }
                                .onFailure { Log.d(TAG, "startup clipboard not sent: ${it.javaClass.name}") }
                        }
                        if (sentAny) {
                            PhoneClipboard.recordSyncedText(
                                context,
                                decision.text,
                                decision.html,
                                maxOf(System.currentTimeMillis(), clipTs),
                            )
                        }
                    }
                    is StartupClipboardSync.Decision.SyncSensitive -> {
                        val clipTs = candidate?.timestampMs ?: 0L
                        var sentAny = false
                        for (pc in liveTargets) {
                            val startedAtMs = System.currentTimeMillis()
                            runCatching { currentNode.sendClipboardPrivate(pc.id, decision.text) }
                                .onSuccess {
                                    noteClipSent(pc.id, startedAtMs)
                                    sentAny = true
                                }
                                .onFailure { Log.d(TAG, "startup private clip not sent: ${it.javaClass.name}") }
                        }
                        if (sentAny) {
                            PhoneClipboard.recordSyncedText(
                                context,
                                decision.text,
                                null,
                                maxOf(System.currentTimeMillis(), clipTs),
                            )
                        }
                    }
                    is StartupClipboardSync.Decision.Skip -> Unit
                }
            } finally {
                startupClipboardGate.finishAttempt(runId, helperGen, settled)
            }
        }
    }

    /**
     * Sends text (and optional HTML) to every connected PC (or to `pcId` when chosen via Direct Share);
     * returns what to tell the user. Waits for the core when the app was just launched.
     */
    suspend fun sendClipboard(text: String, pcId: String? = null, html: String? = null): String =
        sendToPcs(
            image = false,
            pcId = pcId,
            onAccepted = {
                PhoneClipboard.recordSyncedText(context, text, html)
                startupClipboardGate.onLiveActivity(Elevated.helperGeneration)
            },
        ) { node, pc -> node.sendClipboardRich(pc, text, html, null) }

    /** Sends what a password manager copied, when the user chose that. Never queued. */
    suspend fun sendClipboardSensitive(text: String, pcId: String? = null): String =
        sendToPcs(
            image = false,
            pcId = pcId,
            onAccepted = {
                PhoneClipboard.recordSyncedText(context, text, null)
                startupClipboardGate.onLiveActivity(Elevated.helperGeneration)
            },
        ) { node, pc -> node.sendClipboardPrivate(pc, text) }

    /** A password manager copied this in the background while Elevated is running. */
    fun onElevatedSensitiveCopied(text: String, timestampMs: Long = 0L) {
        if (text.isBlank()) return
        startupClipboardGate.onLiveActivity(Elevated.helperGeneration)
        if (!PhoneClipboard.syncPasswords(context) || PhoneClipboard.isRecentEcho(text, null)) return
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            val currentNode = node ?: return@launch
            var sentAny = false
            for (pc in autoClipboardTargets()) {
                val startedAtMs = System.currentTimeMillis()
                runCatching { currentNode.sendClipboardPrivate(pc.id, text) }
                    .onSuccess {
                        noteClipSent(pc.id, startedAtMs)
                        sentAny = true
                    }
                    .onFailure { Log.d(TAG, "private clip not sent: ${it.javaClass.name}") }
            }
            if (sentAny) {
                PhoneClipboard.recordSyncedText(context, text, null, maxOf(System.currentTimeMillis(), timestampMs))
            }
        }
    }

    /**
     * Automatically sends non-sensitive text copied in the background while Elevated mode is running.
     * Skips clips NectarLink itself wrote from a PC (`PhoneClipboard.isRecentEcho`).
     */
    fun onElevatedClipboardChanged(text: String, html: String?, timestampMs: Long = 0L) {
        if (text.isBlank() || PhoneClipboard.isRecentEcho(text, html)) return
        startupClipboardGate.onLiveActivity(Elevated.helperGeneration)
        val now = android.os.SystemClock.elapsedRealtime()
        val key = text to html
        if (lastAutoSentClip == key && (now - lastAutoSentAtMs) in 0..1_500L) return
        lastAutoSentClip = key
        lastAutoSentAtMs = now
        PhoneClipboard.recordLocalCopy(text, html)
        host.scope.launch(Dispatchers.IO) {
            if (Build.FINGERPRINT.startsWith("generic") || Build.HARDWARE.contains("ranchu")) {
                delay(80)
            }
            host.awaitStart()
            val currentNode = node ?: return@launch
            var sentAny = false
            for (pc in autoClipboardTargets()) {
                val startedAtMs = System.currentTimeMillis()
                runCatching { currentNode.sendClipboardRich(pc.id, text, html, null) }
                    .onSuccess {
                        noteClipSent(pc.id, startedAtMs)
                        sentAny = true
                    }
                    .onFailure { Log.d(TAG, "auto clipboard not sent: ${it.javaClass.name}") }
            }
            if (sentAny) {
                PhoneClipboard.recordSyncedText(context, text, html, maxOf(System.currentTimeMillis(), timestampMs))
            }
        }
    }

    /**
     * Where a copy goes by itself: connected devices this phone shares its
     * clipboard with, less PCs it's away from with "Clipboard sync only while
     * I'm near" on (#862). Sending it yourself still works.
     */
    private fun autoClipboardTargets(): List<Device> {
        val current = node
        return host.state.value.devices.filter {
            it.online && app.nectarlink.android.clipboard.ClipboardPeers.shares(context, it.id) &&
                !(current != null && runCatching { current.proximityPausesClipboard(it.id) }.getOrDefault(false))
        }
    }

    private val autoImageSendLock = Mutex()
    private val autoClipboardImageTracker = AutoClipboardImage.Tracker()
    private val newestScreenshotAtMs = AtomicLong()

    /**
     * Automatically sends an image copied on the phone while Elevated is running (#1499).
     * Shares [autoImageSendLock] and [autoClipboardImageTracker] with [onScreenshot] so a
     * screenshot synced automatically isn't sent twice, skips PC echoes, enforces the 20 MiB
     * background cap with a notice, and respects per-device clipboard sharing and proximity.
     */
    fun onElevatedClipboardImageChanged(event: Elevated.ClipboardImageEvent) {
        host.scope.launch(Dispatchers.IO) {
            autoImageSendLock.withLock {
                host.awaitStart()
                val currentNode = node ?: return@withLock
                val targets = autoClipboardTargets()
                val nowElapsed = android.os.SystemClock.elapsedRealtime()
                when (event) {
                    is Elevated.ClipboardImageEvent.TooLarge -> {
                        val parsedUri = runCatching { Uri.parse(event.uri) }.getOrNull()
                        val decision = autoClipboardImageTracker.preflight(
                            source = AutoClipboardImage.Source.CLIPBOARD,
                            uri = event.uri,
                            targetIds = targets.map { it.id },
                            sizeBytes = AutoClipboardImage.MAX_BYTES + 1L,
                            timestampMs = event.timestampMs,
                            sensitive = false,
                            own = false,
                            recentUriEcho = parsedUri != null && PhoneClipboard.isRecentUriEcho(parsedUri),
                            nowElapsedMs = nowElapsed,
                        )
                        if (decision is AutoClipboardImage.Decision.NotifyTooLarge && decision.showNotice) {
                            autoClipboardImageTracker.recordTooLargeNotice(event.uri, event.timestampMs, nowElapsed)
                            notifyAutoClipboardImageTooLarge()
                        }
                    }
                    is Elevated.ClipboardImageEvent.Ready -> {
                        val parsedUri = runCatching { Uri.parse(event.uri) }.getOrNull()
                        val preflight = autoClipboardImageTracker.preflight(
                            source = AutoClipboardImage.Source.CLIPBOARD,
                            uri = event.uri,
                            targetIds = targets.map { it.id },
                            sizeBytes = event.size,
                            timestampMs = event.timestampMs,
                            sensitive = false,
                            own = false,
                            recentUriEcho = parsedUri != null && PhoneClipboard.isRecentUriEcho(parsedUri),
                            nowElapsedMs = nowElapsed,
                        )
                        val candidateTargetIds = when (preflight) {
                            is AutoClipboardImage.Decision.Proceed -> preflight.targetIds
                            is AutoClipboardImage.Decision.NotifyTooLarge -> {
                                if (preflight.showNotice) {
                                    autoClipboardImageTracker.recordTooLargeNotice(event.uri, event.timestampMs, nowElapsed)
                                    notifyAutoClipboardImageTooLarge()
                                }
                                return@withLock
                            }
                            is AutoClipboardImage.Decision.Skip -> return@withLock
                        }
                        val rawBytes = Elevated.fetchClipboardImage(event.seq) ?: return@withLock
                        val image = when (
                            val prepared = PhoneClipboard.prepareImageBytes(
                                rawBytes,
                                AutoClipboardImage.MAX_BYTES,
                            )
                        ) {
                            is PhoneClipboard.ImageResult.Ready -> prepared.image
                            PhoneClipboard.ImageResult.TooLarge -> {
                                val tooLargeNow = android.os.SystemClock.elapsedRealtime()
                                val notice = autoClipboardImageTracker.preflight(
                                    source = AutoClipboardImage.Source.CLIPBOARD,
                                    uri = event.uri,
                                    targetIds = candidateTargetIds,
                                    sizeBytes = AutoClipboardImage.MAX_BYTES + 1L,
                                    timestampMs = event.timestampMs,
                                    sensitive = false,
                                    own = false,
                                    recentUriEcho = false,
                                    nowElapsedMs = tooLargeNow,
                                )
                                if (notice is AutoClipboardImage.Decision.NotifyTooLarge && notice.showNotice) {
                                    autoClipboardImageTracker.recordTooLargeNotice(event.uri, event.timestampMs, tooLargeNow)
                                    notifyAutoClipboardImageTooLarge()
                                }
                                return@withLock
                            }
                            PhoneClipboard.ImageResult.Unreadable -> return@withLock
                        }
                        val contentHash = AutoClipboardImage.imageHash(image.bytes)
                        val liveTargetIds = autoClipboardTargets()
                            .map { it.id }
                            .filter { it in candidateTargetIds }
                        val afterElapsed = android.os.SystemClock.elapsedRealtime()
                        val postDecision = autoClipboardImageTracker.decideAfterRead(
                            source = AutoClipboardImage.Source.CLIPBOARD,
                            uri = event.uri,
                            contentHash = contentHash,
                            sizeBytes = image.bytes.size.toLong(),
                            targetIds = liveTargetIds,
                            timestampMs = event.timestampMs,
                            recentImageHashEcho = PhoneClipboard.isRecentImageHashEcho(contentHash),
                            nowElapsedMs = afterElapsed,
                        )
                        val sendTargetIds = when (postDecision) {
                            is AutoClipboardImage.Decision.Proceed -> postDecision.targetIds
                            is AutoClipboardImage.Decision.NotifyTooLarge -> {
                                if (postDecision.showNotice) {
                                    autoClipboardImageTracker.recordTooLargeNotice(event.uri, event.timestampMs, afterElapsed)
                                    notifyAutoClipboardImageTooLarge()
                                }
                                return@withLock
                            }
                            is AutoClipboardImage.Decision.Skip -> return@withLock
                        }
                        startupClipboardGate.onLiveActivity(Elevated.helperGeneration)
                        val sentIds = mutableSetOf<String>()
                        for (pcId in sendTargetIds) {
                            val startedAtMs = System.currentTimeMillis()
                            runCatching { currentNode.sendClipboardImageLive(pcId, image.mime, image.bytes) }
                                .onSuccess {
                                    noteClipSent(pcId, startedAtMs)
                                    sentIds += pcId
                                }
                                .onFailure { Log.d(TAG, "auto clipboard image not sent: ${it.javaClass.name}") }
                        }
                        if (sentIds.isNotEmpty()) {
                            autoClipboardImageTracker.recordSent(
                                uri = event.uri,
                                contentHash = contentHash,
                                targetIds = sentIds,
                                source = AutoClipboardImage.Source.CLIPBOARD,
                                timestampMs = event.timestampMs,
                                nowElapsedMs = android.os.SystemClock.elapsedRealtime(),
                            )
                            PhoneClipboard.recordSyncedNonText(context, maxOf(System.currentTimeMillis(), event.timestampMs))
                        }
                    }
                }
            }
        }
    }

    private fun notifyAutoClipboardImageTooLarge() {
        val message = context.getString(R.string.clip_auto_image_too_large, AutoClipboardImage.MAX_MIB)
        if (!LinkNotifications.showClipImageTooLarge(context, AutoClipboardImage.MAX_MIB)) {
            host.message(message)
        }
    }

    fun onScreenshot(uri: Uri, takenAtMs: Long) {
        if (takenAtMs < PhoneClipboard.screenshotSyncSince(context) || !RecentPhotos.hasImageAccess(context)) return
        val targets = autoClipboardTargets().filter { !it.isAndroid }.map { it.id }.toSet()
        if (targets.isEmpty()) return
        if (takenAtMs <= newestScreenshotAtMs.getAndAccumulate(takenAtMs, ::maxOf)) return
        fun stillAllowed() = takenAtMs == newestScreenshotAtMs.get() &&
            takenAtMs >= PhoneClipboard.screenshotSyncSince(context) && RecentPhotos.hasImageAccess(context)
        // A slow older transfer must complete before a newer one writes the clipboard.
        host.runScope?.launch(Dispatchers.IO) {
            autoImageSendLock.withLock {
                val currentNode = node ?: return@withLock
                if (!stillAllowed()) return@withLock
                val uriString = uri.toString()
                val preflight = autoClipboardImageTracker.preflight(
                    source = AutoClipboardImage.Source.SCREENSHOT,
                    uri = uriString,
                    targetIds = targets.toList(),
                    sizeBytes = null,
                    timestampMs = takenAtMs,
                    sensitive = false,
                    own = false,
                    recentUriEcho = PhoneClipboard.isRecentUriEcho(uri),
                    nowElapsedMs = android.os.SystemClock.elapsedRealtime(),
                )
                val preflightTargets = (preflight as? AutoClipboardImage.Decision.Proceed)?.targetIds?.toSet()
                    ?: return@withLock
                val image = (PhoneClipboard.readImage(context, uri) as? PhoneClipboard.ImageResult.Ready)?.image ?: return@withLock
                val contentHash = AutoClipboardImage.imageHash(image.bytes)
                val liveTargets = autoClipboardTargets()
                    .filter { !it.isAndroid && it.id in preflightTargets }
                    .map { it.id }
                val postDecision = autoClipboardImageTracker.decideAfterRead(
                    source = AutoClipboardImage.Source.SCREENSHOT,
                    uri = uriString,
                    contentHash = contentHash,
                    sizeBytes = image.bytes.size.toLong(),
                    targetIds = liveTargets,
                    timestampMs = takenAtMs,
                    recentImageHashEcho = PhoneClipboard.isRecentImageHashEcho(contentHash),
                    nowElapsedMs = android.os.SystemClock.elapsedRealtime(),
                    maxBytes = Long.MAX_VALUE,
                )
                val sendTargetIds = (postDecision as? AutoClipboardImage.Decision.Proceed)?.targetIds
                    ?: return@withLock
                val sentIds = mutableSetOf<String>()
                for (pcId in sendTargetIds) {
                    if (!stillAllowed()) break
                    val startedAtMs = System.currentTimeMillis()
                    runCatching { currentNode.sendClipboardImageLive(pcId, image.mime, image.bytes) }
                        .onSuccess {
                            noteClipSent(pcId, startedAtMs)
                            sentIds += pcId
                        }
                }
                if (sentIds.isNotEmpty()) {
                    autoClipboardImageTracker.recordSent(
                        uri = uriString,
                        contentHash = contentHash,
                        targetIds = sentIds,
                        source = AutoClipboardImage.Source.SCREENSHOT,
                        timestampMs = takenAtMs,
                        nowElapsedMs = android.os.SystemClock.elapsedRealtime(),
                    )
                    PhoneClipboard.recordSyncedNonText(context)
                    startupClipboardGate.onLiveActivity(Elevated.helperGeneration)
                }
            }
        }
    }

    private fun targetPcsForSend(pcId: String?): List<Device> {
        val all = host.state.value.devices
        if (pcId != null) {
            return all.filter { it.id == pcId }
        }
        val online = all.filter { it.online }
        return if (online.isNotEmpty()) online else all
    }

    /** Sends a copied image to the connected PCs (or to `pcId`, queueing if offline); returns what to tell the user. */
    suspend fun sendClipboardImage(uri: Uri, pcId: String? = null): String {
        host.awaitStart()
        val targets = targetPcsForSend(pcId)
        if (targets.isEmpty()) return context.getString(R.string.clip_no_pc)
        val image = when (val read = withContext(Dispatchers.IO) { PhoneClipboard.readImage(context, uri) }) {
            is PhoneClipboard.ImageResult.Ready -> read.image
            PhoneClipboard.ImageResult.TooLarge -> return context.getString(R.string.clip_image_too_large)
            PhoneClipboard.ImageResult.Unreadable -> return context.getString(R.string.clip_image_unreadable)
        }
        return sendClipboardImage(image, pcId)
    }

    /** Sends an already-read clipboard image to the connected PCs (or to `pcId`, queueing if offline). */
    suspend fun sendClipboardImage(image: PhoneClipboard.ImageData, pcId: String? = null): String =
        sendToPcs(
            image = true,
            pcId = pcId,
            onAccepted = {
                PhoneClipboard.recordSyncedNonText(context)
                startupClipboardGate.onLiveActivity(Elevated.helperGeneration)
            },
        ) { node, pc -> node.sendClipboardImage(pc, image.mime, image.bytes) }

    private suspend fun sendToPcs(
        image: Boolean,
        pcId: String? = null,
        onAccepted: (() -> Unit)? = null,
        send: suspend (NectarlinkNode, String) -> Unit,
    ): String {
        host.awaitStart()
        val node = node ?: return context.getString(R.string.clip_no_pc)
        val pcs = targetPcsForSend(pcId)
        if (pcs.isEmpty()) return context.getString(R.string.clip_no_pc)
        val sentTo = mutableListOf<String>()
        val queuedTo = mutableListOf<Device>()
        var lastQueueId: String? = null
        var failure: String? = null
        for (pc in pcs) {
            val wasOnline = pc.online
            val startedAtMs = System.currentTimeMillis()
            try {
                send(node, pc.id)
                // Went or was queued: a clip still queued from before is old now (#1197).
                noteClipSent(pc.id, startedAtMs)
                if (wasOnline) {
                    sentTo += pc.name
                } else {
                    queuedTo += pc
                    lastQueueId = runCatching { node.latestQueuedIdForPeer(pc.id) }.getOrNull()
                }
            } catch (e: NectarlinkException) {
                if (e is NectarlinkException.QueueFull) {
                    transfers.reportQueueFull(e)
                }
                failure = when (e) {
                    is NectarlinkException.Denied -> context.getString(R.string.clip_off_for, pc.name)
                    is NectarlinkException.TooLarge -> context.getString(
                        if (image) R.string.clip_image_too_large else R.string.clip_too_large,
                    )
                    is NectarlinkException.Unsupported ->
                        if (image) context.getString(R.string.clip_image_unsupported, pc.name) else host.describe(e)
                    else -> host.describe(e)
                }
            }
        }
        if (sentTo.isNotEmpty() || queuedTo.isNotEmpty()) {
            onAccepted?.invoke()
        }
        if (queuedTo.isNotEmpty()) {
            transfers.refreshSendQueue()
            val names = queuedTo.joinToString { it.name }
            val msg = context.getString(R.string.send_queue_offline_toast, names)
            queued(
                Core.OfflineQueuedNotice(
                    message = msg,
                    queueId = if (queuedTo.size == 1) lastQueueId else null,
                    peerId = queuedTo.singleOrNull()?.id,
                ),
            )
            if (sentTo.isEmpty()) {
                return msg
            }
        }
        return if (sentTo.isNotEmpty()) context.getString(R.string.clip_sent_to, sentTo.joinToString()) else failure.orEmpty()
    }

    /** Reloads for a burst of clips, one at a time (#1217). */
    private val clipboardHistoryReload = Coalesced(host.scope, Dispatchers.IO) {
        refreshClipboardHistory()
        timeline.refresh()
    }

    fun refreshClipboardHistory() {
        val currentNode = node ?: return
        val enabled = runCatching { currentNode.clipboardHistoryEnabled() }.getOrDefault(true)
        val items = if (enabled) {
            runCatching { currentNode.clipboardHistory(null) }.getOrDefault(emptyList())
        } else {
            emptyList()
        }
        host.updateState { it.copy(clipboardHistoryEnabled = enabled, clipboardHistory = items) }
        timeline.refreshDataRetention()
    }

    fun setClipboardHistoryEnabled(enabled: Boolean) {
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            val currentNode = node ?: return@launch
            runCatching { currentNode.setClipboardHistoryEnabled(enabled) }
            refreshClipboardHistory()
        }
    }

    fun copyClipboardHistory(id: String) {
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            val currentNode = node ?: return@launch
            try {
                copyingClipboardHistory.set(true)
                try {
                    currentNode.copyClipboardHistory(id)
                } finally {
                    copyingClipboardHistory.remove()
                }
                // Android 13 and later confirm copies themselves.
                if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
                    host.message(context.getString(R.string.clipboard_history_copied))
                }
            } catch (e: NectarlinkException) {
                host.message(host.describe(e))
            }
        }
    }

    fun pinClipboardHistory(id: String, pinned: Boolean) {
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            whileOpen { node?.pinClipboardHistory(id, pinned) }
            refreshClipboardHistory()
        }
    }

    fun deleteClipboardHistory(id: String) {
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            whileOpen { node?.deleteClipboardHistory(id) }
            refreshClipboardHistory()
        }
    }

    fun clearClipboardHistory() {
        host.scope.launch(Dispatchers.IO) {
            host.awaitStart()
            runCatching { node?.clearClipboardHistory() }
            refreshClipboardHistory()
        }
    }

    suspend fun clipboardHistoryImage(id: String): ByteArray? = withContext(Dispatchers.IO) {
        host.awaitStart()
        whileOpen { node?.clipboardHistoryImage(id) }
    }

    /** Saves an image clip from history (or Timeline) into `Pictures/Nectarlink` (#1361). */
    suspend fun saveClipboardHistoryImage(
        id: String,
        mime: String? = null,
        timestampSecs: Long? = null,
    ): ClipboardSaver.SavedItem? = withContext(Dispatchers.IO) {
        host.awaitStart()
        val currentNode = node ?: return@withContext null
        val bytes = runCatching { currentNode.clipboardHistoryImage(id) }.getOrNull() ?: return@withContext null
        val entry = host.state.value.clipboardHistory.firstOrNull { it.id == id }
        val resolvedMime = mime?.takeIf { it.isNotBlank() } ?: entry?.mime
        val tsMs = (timestampSecs ?: entry?.timestamp)?.takeIf { it > 0L }?.times(1000L)
            ?: System.currentTimeMillis()
        ClipboardSaver.saveImage(context, resolvedMime, bytes, tsMs)
    }

    // ---- Clips left in the queue (#1197) ----

    /** When a clip last started on its way to each PC: a clip queued for it before then is old. */
    private val clipSentAtMs = java.util.concurrent.ConcurrentHashMap<String, Long>()

    /**
     * Clips already sent again by themselves, with the connection (session epoch) it was on:
     * once per connection, so another failure waits for Resend or Dismiss, or the next one.
     */
    private val clipsResent = java.util.concurrent.ConcurrentHashMap<String, ULong>()

    /** PCs whose queued clips are being looked at now, so a burst of queue changes looks once. */
    private val clipsSettling: MutableSet<String> = java.util.concurrent.ConcurrentHashMap.newKeySet()

    /** A clip went to [pcId] (or was queued for it), started at [startedAtMs]. */
    private fun noteClipSent(pcId: String, startedAtMs: Long) {
        clipSentAtMs.merge(pcId, startedAtMs, ::maxOf)
        settleQueuedClips(pcId, mayResend = false)
    }

    /** A clip that failed for a PC that's here gets its one more go on this connection. */
    fun resendFailedClips(queue: List<QueueItemUi>) {
        // Sent or gone from the queue: nothing to remember about it.
        val queued = queue.map { it.id }.toSet()
        clipsResent.keys.retainAll(queued)
        val online = host.state.value.devices.filter { it.online }.map { it.id }.toSet()
        queue.filter {
            it.kind.isClipboard() && it.status is FfiQueueStatus.Failed && it.peerId in online &&
                clipsResent[it.id] == null
        }
            .map { it.peerId }
            .distinct()
            .forEach { settleQueuedClips(it, mayResend = true) }
    }

    /**
     * Drops the clips queued for [pcId] that something newer replaced and, when [mayResend],
     * sends a failed one again while [pcId] is connected ([ClipboardResend]).
     */
    fun settleQueuedClips(pcId: String, mayResend: Boolean) {
        if (mayResend && !clipsSettling.add(pcId)) return
        host.scope.launch(Dispatchers.IO) {
            try {
                host.awaitStart()
                if (mayResend) {
                    // A link that just came up, or the try that just failed on it: give it a
                    // moment first.
                    resendSettle()
                }
                val currentNode = node ?: return@launch
                // Which connection this is; none while the PC is away, and then nothing goes again.
                val epoch = if (mayResend) runCatching { currentNode.sessionEpoch(pcId) }.getOrNull() else null
                val queue = runCatching { currentNode.sendQueue(pcId).map { it.toUi() } }.getOrNull() ?: return@launch
                val plan = ClipboardResend.plan(
                    queue = queue,
                    peerId = pcId,
                    nowMs = System.currentTimeMillis(),
                    lastSentAtMs = clipSentAtMs[pcId],
                    resent = clipsResent.filterValues { it == epoch }.keys,
                    mayResend = epoch != null,
                )
                if (plan.isEmpty) return@launch
                for (id in plan.drop) {
                    clipsResent.remove(id)
                    runCatching { currentNode.cancelQueueItem(id) }
                        .onFailure { Log.d(TAG, "old clip not dropped from the queue: ${it.javaClass.name}") }
                }
                if (plan.resend != null && epoch != null) {
                    clipsResent[plan.resend] = epoch
                    runCatching { currentNode.retryQueueItem(plan.resend) }
                        .onFailure { Log.d(TAG, "failed clip not sent again: ${it.javaClass.name}") }
                }
                transfers.refreshSendQueue()
            } finally {
                if (mayResend) clipsSettling.remove(pcId)
            }
        }
    }


    private companion object {
        const val TAG = "Nectarlink"

        /** How long a PC that just connected has before a failed clip is sent to it again (#1197). */
        const val CLIP_RESEND_SETTLE_MS = 2_000L
    }
}
