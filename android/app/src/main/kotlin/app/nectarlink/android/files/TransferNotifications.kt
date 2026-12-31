// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.files

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import androidx.core.content.edit
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.core.Transfer
import app.nectarlink.core.TransferDirection
import app.nectarlink.core.TransferStatus

/**
 * Transfers in the notification shade: progress with Cancel while one
 * runs, and "Received" (tap to open) when files from a PC are saved.
 */
internal object TransferNotifications {
    internal const val APK_MIME = "application/vnd.android.package-archive"

    private const val CHANNEL_PROGRESS = "transfers"
    internal const val PREFS = "transfers"
    internal const val OPEN_SHARED_FILES = "open_shared_files"

    /** Off, as `open_shared_files` is on the PC. */
    internal const val OPEN_SHARED_FILES_DEFAULT = false
    private const val CHANNEL_RECEIVED = "received"
    private const val SENT_TIMEOUT_MS = 8_000L
    const val ACTION_CANCEL = "app.nectarlink.action.CANCEL_TRANSFER"
    private const val ACTION_SAVE_AGAIN = "app.nectarlink.action.SAVE_RECEIVED_AGAIN"
    const val EXTRA_ID = "transfer"

    fun createChannels(context: Context) {
        createChannels(context, context.getSystemService(NotificationManager::class.java) ?: return)
    }

    private fun createChannels(context: Context, manager: NotificationManager) {
        manager.createNotificationChannel(
            NotificationChannel(CHANNEL_PROGRESS, context.getString(R.string.channel_transfers), NotificationManager.IMPORTANCE_LOW),
        )
        manager.createNotificationChannel(
            NotificationChannel(CHANNEL_RECEIVED, context.getString(R.string.channel_received), NotificationManager.IMPORTANCE_DEFAULT),
        )
    }

    /**
     * Whether a document the PC hands off opens as soon as it arrives. Off by
     * default, like on the PC: the notification's Open button opens it then.
     */
    fun openSharedFiles(context: Context): Boolean =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(OPEN_SHARED_FILES, OPEN_SHARED_FILES_DEFAULT)

    fun setOpenSharedFiles(context: Context, on: Boolean) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { putBoolean(OPEN_SHARED_FILES, on) }
    }

    /**
     * A handed-off document: the PC asked for it to open, it came alone, and
     * its type can't run anything ([app.nectarlink.core.isSafeHandoffDocument]).
     */
    internal fun isHandoffDocument(openOnArrival: Boolean, published: Int, sent: Int, safe: Boolean): Boolean =
        openOnArrival && published == 1 && sent == 1 && safe

    /** What tapping a "files received" notification opens. */
    internal enum class Tap {
        /** Android's installer: an app sent from the PC's Apps page (#442). */
        INSTALL,

        /** The first file, in an app the user picks. */
        OPEN_FILE,

        /** The folder they were saved in, or Android's Downloads list. */
        DOWNLOADS,
    }

    /**
     * What a tap opens, for [published] files saved whose first is of [firstMime],
     * [allNamed] when every file sent has its name in the transfer (no folder came).
     * The Play build doesn't install apps, and Android's installer would only fail
     * there, so an app opens the Downloads list, where it was saved.
     */
    internal fun tapFor(play: Boolean, published: Int, firstMime: String, allNamed: Boolean): Tap = when {
        firstMime == APK_MIME && play -> Tap.DOWNLOADS
        firstMime == APK_MIME && published == 1 -> Tap.INSTALL
        allNamed -> Tap.OPEN_FILE
        else -> Tap.DOWNLOADS
    }

    /** A transfer notification's stage, as far as its look goes. */
    internal enum class Stage { RUNNING, PREPARING, WAITING, PAUSED }

    /** What a transfer's notification last showed, and when. */
    internal data class Posted(val atMs: Long, val stage: Stage, val percent: Int)

    /** A running transfer's progress shows again at most this often while its percent moves. */
    internal const val PROGRESS_EVERY_MS = 1_000L

    /** And this often while its percent doesn't (a large file's size line still moves). */
    internal const val PROGRESS_IDLE_EVERY_MS = 5_000L

    /**
     * Whether a transfer's notification is worth posting again (#1101): each
     * post can wake the status bar on some phones, even silent. A new stage
     * always shows; a waiting or paused one only when its percent changed; a
     * running one at most once a second while its percent moves, and every
     * few seconds while it doesn't.
     */
    internal fun progressDue(last: Posted?, stage: Stage, percent: Int, nowMs: Long): Boolean {
        if (last == null || last.stage != stage) return true
        if (stage != Stage.RUNNING && stage != Stage.PREPARING) return last.percent != percent
        val since = nowMs - last.atMs
        return since >= if (percent != last.percent) PROGRESS_EVERY_MS else PROGRESS_IDLE_EVERY_MS
    }

    private val lastPosted = java.util.concurrent.ConcurrentHashMap<String, Posted>()

    internal fun clearLastPostedForTest() {
        lastPosted.clear()
    }

    private fun idOf(transfer: Transfer) = transfer.id.hashCode()

    /** A PC picks its transfers' IDs, so they're kept apart from the app's other notifications. */
    private const val TAG = "transfer"

    private fun title(context: Context, transfer: Transfer): String = transferTitle(context.resources, transfer)

    /** Shows or updates a running transfer, or removes it once it ended. */
    fun update(context: Context, transfer: Transfer, pcName: String) {
        if (!allowed(context)) return
        val status = transfer.status
        if (status !is TransferStatus.Running && status !is TransferStatus.Waiting && status !is TransferStatus.Paused) {
            lastPosted.remove(transfer.id)
            if (context.getSystemService(NotificationManager::class.java) != null) {
                runCatching { NotificationManagerCompat.from(context).cancel(TAG, idOf(transfer)) }
            }
            if (status is TransferStatus.Failed) failed(context, transfer, pcName)
            if (status is TransferStatus.Done && transfer.direction == TransferDirection.OUTGOING && !transfer.recording) {
                sent(context, transfer, pcName)
            }
            return
        }
        val percent = if (transfer.total == 0uL) {
            if (status is TransferStatus.Paused) 0 else 100
        } else {
            ((transfer.reading ?: transfer.done).toDouble() / transfer.total.toDouble() * 100).toInt().coerceIn(0, 100)
        }
        val now = android.os.SystemClock.elapsedRealtime()
        val stage = when (status) {
            is TransferStatus.Running -> Stage.RUNNING
            is TransferStatus.Waiting -> if (transfer.reading != null) Stage.PREPARING else Stage.WAITING
            else -> Stage.PAUSED
        }
        if (!progressDue(lastPosted[transfer.id], stage, percent, now)) return
        lastPosted[transfer.id] = Posted(now, stage, percent)
        val incoming = transfer.direction == TransferDirection.INCOMING
        val sizeProgress = if (transfer.total > 0uL) {
            "${FileSizes.short(context, transfer.done.toLong())} / ${FileSizes.short(context, transfer.total.toLong())}"
        } else {
            ""
        }
        val preparing = transfer.reading
        val name = context.setApart(pcName)
        val text = when {
            status is TransferStatus.Paused -> context.getString(
                R.string.transfer_paused_progress,
                FileSizes.short(context, transfer.done.toLong()),
                FileSizes.short(context, transfer.total.toLong()),
            )
            preparing != null -> context.getString(
                R.string.transfer_preparing,
                FileSizes.short(context, preparing.toLong()),
                FileSizes.short(context, transfer.total.toLong()),
            )
            status is TransferStatus.Waiting -> context.getString(R.string.transfer_waiting, name)
            incoming -> listOf(context.getString(R.string.transfer_receiving, name), sizeProgress).filter { it.isNotEmpty() }.joinToString(" · ")
            else -> listOf(context.getString(R.string.transfer_sending, name), sizeProgress).filter { it.isNotEmpty() }.joinToString(" · ")
        }
        val openApp = PendingIntent.getActivity(
            context,
            idOf(transfer),
            Intent(context, app.nectarlink.android.ui.MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val cancel = PendingIntent.getBroadcast(
            context,
            idOf(transfer),
            Intent(context, CancelReceiver::class.java).setAction(ACTION_CANCEL).putExtra(EXTRA_ID, transfer.id),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        // In the language's own digits, with the sign where it puts it.
        val percentText = context.getString(R.string.battery_level, percent)
        val builder = NotificationCompat.Builder(context, CHANNEL_PROGRESS)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title(context, transfer))
            .setContentText(text)
            .setSubText(if (status is TransferStatus.Running && transfer.total > 0uL) percentText else pcName)
            .setProgress(100, percent, stage == Stage.WAITING)
            .setContentIntent(openApp)
            .setOngoing(status !is TransferStatus.Paused)
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setCategory(NotificationCompat.CATEGORY_PROGRESS)
            .setRequestPromotedOngoing(status is TransferStatus.Running)
            .addAction(0, context.getString(R.string.action_cancel), cancel)
        if (status is TransferStatus.Running && transfer.total > 0uL) {
            builder.setShortCriticalText(percentText)
        }
        post(context, idOf(transfer), builder.build())
    }

    /**
     * Files from a PC are saved: tap or use the Open button to open the first
     * one, or tap to open their folder when a folder came. A single safe
     * document the PC handed off (`openOnArrival`) opens by itself only with
     * [openSharedFiles] on. Show in folder opens where they are, in the file
     * manager the user picked ([ReceivedFolder]).
     * [into]: the picked folder they were meant for.
     */
    fun received(
        context: Context,
        transfer: Transfer,
        files: List<ReceivedFiles.Published>,
        pcName: String,
        into: ReceiveDestination.Picked?,
        isSafeDocument: (String) -> Boolean = { app.nectarlink.core.isSafeHandoffDocument(it) },
    ) {
        if (files.isEmpty()) return
        val first = files[0]
        val isHandoffDoc = isHandoffDocument(
            openOnArrival = transfer.openOnArrival,
            published = files.size,
            sent = transfer.files.toInt(),
            safe = transfer.openOnArrival && isSafeDocument(first.name),
        )
        val shouldShare = transfer.shareOnArrival && !transfer.recording && !isHandoffDoc
        if (shouldShare) {
            runCatching { context.startActivity(shareChooser(files, useCachedUris = true)) }
        }
        // The user's choice, made before anything opens or is shown.
        if (isHandoffDoc && openSharedFiles(context)) {
            val directView = Intent(Intent.ACTION_VIEW)
                .setDataAndType(first.uri, first.mime)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION)
            runCatching { context.startActivity(directView) }
        }
        if (!allowed(context)) return
        // An app sent from the PC's Apps page (#442): straight to Android's installer,
        // except in the Play build (tapFor).
        val tapTo = tapFor(BuildConfig.PLAY, files.size, first.mime, allNamed = transfer.files.toInt() == transfer.names.size)
        val isApp = tapTo == Tap.INSTALL
        val place = ReceivedFiles.placeOf(files) ?: first.place
        val showFolder = ReceivedFolder.intent(
            context,
            ReceivedFolder.commonFolder(files.filter { it.place == place }.map { it.folder }),
            place,
        )
        val open = when (tapTo) {
            Tap.INSTALL ->
                Intent(Intent.ACTION_VIEW).setDataAndType(first.uri, first.mime).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            Tap.OPEN_FILE -> Intent.createChooser(
                Intent(Intent.ACTION_VIEW).setDataAndType(first.uri, first.mime).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION),
                null,
            )
            Tap.DOWNLOADS -> Intent(showFolder)
        }
        val tap = PendingIntent.getActivity(
            context, idOf(transfer), open.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val from = context.setApart(pcName).ifEmpty { context.getString(R.string.your_pc) }
        val tellFellBack = files.any { it.fellBack } && ReceiveDestination.tellNow(context, into)
        val text = if (tellFellBack) {
            context.getString(R.string.transfer_folder_unreachable, context.setApart(place.label))
        } else if (isApp) {
            context.getString(R.string.transfer_app_received_from, from)
        } else if (isHandoffDoc) {
            context.getString(R.string.handoff_doc_received_from, from)
        } else {
            context.getString(R.string.transfer_received_from, from, context.setApart(place.label))
        }
        val builder = NotificationCompat.Builder(context, CHANNEL_RECEIVED)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title(context, transfer))
            .setContentText(text)
            .setContentIntent(tap)
            .setAutoCancel(true)
        if (tellFellBack) builder.setStyle(NotificationCompat.BigTextStyle().bigText(text))
        if (isHandoffDoc || tapTo == Tap.OPEN_FILE) {
            builder.addAction(0, context.getString(R.string.clip_action_open), tap)
        }
        if (isApp) {
            builder.addAction(0, context.getString(R.string.transfer_install), tap)
        }
        if (shouldShare) {
            // Android may silently block a background launch. The notification
            // can open the same chooser with the permanent Downloads URIs.
            runCatching {
                PendingIntent.getActivity(
                    context, idOf(transfer).inv(), shareChooser(files, useCachedUris = false),
                    PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
                )
            }.getOrNull()?.let { builder.addAction(0, context.getString(R.string.chat_action_share), it) }
        }
        // The tap already shows the folder when that's what it opens.
        if (tapTo != Tap.DOWNLOADS) {
            val folder = PendingIntent.getActivity(
                context, idOf(transfer) + 1, showFolder.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            builder.addAction(0, context.getString(R.string.timeline_action_folder), folder)
        }
        post(context, idOf(transfer), builder.build())
    }

    /**
     * [failed] files of [transfer] arrived but couldn't be copied to Downloads. They're
     * kept, and Try again copies them once more.
     */
    fun unsaved(context: Context, transfer: Transfer, failed: Int, noSpace: Boolean) {
        val again = PendingIntent.getBroadcast(
            context,
            idOf(transfer),
            Intent(context, CancelReceiver::class.java).setAction(ACTION_SAVE_AGAIN).putExtra(EXTRA_ID, transfer.id),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val all = transfer.files.toInt()
        val what = if (failed < all) {
            context.getString(R.string.transfer_unsaved_some, failed, all)
        } else {
            context.getString(R.string.transfer_unsaved)
        }
        val text = if (noSpace) what + " " + context.getString(R.string.transfer_unsaved_no_space) else what
        val notification = NotificationCompat.Builder(context, CHANNEL_RECEIVED)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title(context, transfer))
            .setContentText(text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(text))
            .addAction(0, context.getString(R.string.action_try_again), again)
            .build()
        post(context, idOf(transfer), notification)
    }

    internal fun shareMimeType(types: List<String>): String {
        val first = types.first()
        val category = first.substringBefore('/')
        return when {
            types.all { it == first } -> first
            category != "*" && types.all { it.substringBefore('/') == category } -> "$category/*"
            else -> "*/*"
        }
    }

    private fun shareChooser(files: List<ReceivedFiles.Published>, useCachedUris: Boolean): Intent {
        val mime = shareMimeType(files.map { it.mime })
        val uris = files.mapTo(ArrayList<Uri>(files.size)) { file ->
            if (useCachedUris) file.shareUri ?: file.uri else file.uri
        }
        val send = Intent(if (uris.size == 1) Intent.ACTION_SEND else Intent.ACTION_SEND_MULTIPLE)
            .setType(mime)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        if (uris.size == 1) {
            send.putExtra(Intent.EXTRA_STREAM, uris.first())
        } else {
            send.putParcelableArrayListExtra(Intent.EXTRA_STREAM, uris)
        }
        // Android propagates URI grants from the chooser's clip data.
        send.clipData = ClipData("", arrayOf(mime), ClipData.Item(uris.first())).apply {
            uris.drop(1).forEach { addItem(ClipData.Item(it)) }
        }
        return Intent.createChooser(send, null)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION)
    }

    /** A send was refused because the waiting queue hit a limit: persistent notification. */
    fun queueRefused(context: Context, title: String, message: String) {
        if (!allowed(context)) return
        val launch = context.packageManager.getLaunchIntentForPackage(context.packageName)?.apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        }
        val tap = launch?.let {
            PendingIntent.getActivity(
                context,
                QUEUE_REFUSED_ID,
                it,
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
        }
        val notification = NotificationCompat.Builder(context, CHANNEL_RECEIVED)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(message)
            .setStyle(NotificationCompat.BigTextStyle().bigText(message))
            .setAutoCancel(true)
            .apply { if (tap != null) setContentIntent(tap) }
            .build()
        post(context, QUEUE_REFUSED_ID, notification)
    }

    private const val QUEUE_REFUSED_ID = 0x51554555

    /** A send from the phone arrived: a quiet confirmation that clears itself. */
    private fun sent(context: Context, transfer: Transfer, pcName: String) {
        val to = context.setApart(pcName).ifEmpty { context.getString(R.string.your_pc) }
        val notification = NotificationCompat.Builder(context, CHANNEL_PROGRESS)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title(context, transfer))
            .setContentText(context.getString(R.string.transfer_sent_to, to))
            .setSilent(true)
            .setAutoCancel(true)
            .setTimeoutAfter(SENT_TIMEOUT_MS)
            .build()
        post(context, idOf(transfer), notification)
    }

    /** Why a transfer failed, as it's told. "Denied" speaks of files sent from here, not of [incoming] ones. */
    internal fun shownReason(reason: String?, incoming: Boolean): String? = reason.takeUnless { incoming && it == "denied" }

    private fun failed(context: Context, transfer: Transfer, pcName: String) {
        val reason = (transfer.status as? TransferStatus.Failed)?.reason
        val text = when (shownReason(reason, transfer.direction == TransferDirection.INCOMING)) {
            "denied" -> context.getString(R.string.transfer_denied, context.setApart(pcName))
            "unreachable" -> context.getString(R.string.transfer_unreachable, context.setApart(pcName))
            "noSpace" -> context.getString(R.string.transfer_no_space)
            "integrity" -> context.getString(R.string.transfer_failed_integrity)
            "shareAgain" -> context.getString(R.string.transfer_share_again)
            "noSpaceToWait" -> context.getString(R.string.transfer_no_space_to_wait)
            else -> context.getString(R.string.transfer_failed)
        }
        val notification = NotificationCompat.Builder(context, CHANNEL_RECEIVED)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title(context, transfer))
            .setContentText(text)
            .setAutoCancel(true)
            .build()
        post(context, idOf(transfer), notification)
    }

    private fun allowed(context: Context) =
        android.os.Build.VERSION.SDK_INT < 33 ||
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED

    private fun post(context: Context, id: Int, notification: android.app.Notification) {
        if (android.os.Build.VERSION.SDK_INT >= 33 &&
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            return
        }
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        // Inside runCatching too: a dead system service or an OEM SecurityException
        // drops this one notification instead of crashing.
        runCatching {
            createChannels(context, manager)
            NotificationManagerCompat.from(context).notify(TAG, id, notification)
        }
    }

    /** "Cancel" on a progress notification, and "Try again" where files couldn't be saved. */
    class CancelReceiver : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val id = intent.getStringExtra(EXTRA_ID) ?: return
            val core = (context.applicationContext as NectarlinkApplication).core
            when (intent.action) {
                ACTION_CANCEL -> core.cancelTransfer(id)
                ACTION_SAVE_AGAIN -> core.saveReceivedAgain(id)
            }
        }
    }
}
