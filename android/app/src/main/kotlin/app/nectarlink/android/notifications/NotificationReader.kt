// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import android.Manifest
import android.app.KeyguardManager
import android.app.Notification
import android.app.NotificationManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.drawable.BitmapDrawable
import android.graphics.drawable.Icon
import android.media.AudioManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.ParcelFileDescriptor
import android.provider.Settings
import android.provider.Telephony
import android.service.notification.NotificationListenerService.Ranking
import android.service.notification.NotificationListenerService.RankingMap
import android.service.notification.StatusBarNotification
import android.util.LruCache
import androidx.core.app.NotificationCompat
import androidx.core.graphics.drawable.IconCompat
import androidx.core.graphics.drawable.toBitmap
import androidx.core.graphics.scale
import app.nectarlink.android.calls.AppCallRules
import app.nectarlink.android.core.whole
import app.nectarlink.android.files.OutgoingFiles
import java.io.ByteArrayOutputStream
import app.nectarlink.android.sms.PhoneSms
import app.nectarlink.core.LivePoint
import app.nectarlink.core.LiveSegment
import app.nectarlink.core.LockScreen
import app.nectarlink.core.Notification as Mirrored
import app.nectarlink.core.NotificationAction as MirroredAction
import app.nectarlink.core.NotificationChatMessage
import app.nectarlink.core.NotificationConversation
import app.nectarlink.core.NotificationLive

/**
 * Turns Android notifications into what NectarLink mirrors, and decides
 * which ones are worth mirroring at all.
 */
internal class NotificationReader(private val context: Context) {
    private val packages: PackageManager = context.packageManager
    private val icons = LruCache<String, ByteArray>(48)
    private val names = LruCache<String, String>(128)
    /** Pictures already made, by their pixels or by notification and picture (updates repeat them). */
    private val images = LruCache<String, ByteArray>(16)
    /** Avatars already made, by their pixels: chats and calls show the same faces again and again. */
    private val avatars = LruCache<String, ByteArray>(64)

    /** `null` when this notification isn't mirrored. */
    fun read(
        sbn: StatusBarNotification,
        ranking: RankingMap?,
        update: Boolean,
        livePost: Boolean = false,
    ): Mirrored? {
        val n = sbn.notification ?: return null
        val live = extractLive(n)
        if (!shouldMirror(sbn, live)) return null
        val messaging = runCatching {
            NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(n)
        }.getOrNull()
        val content = content(n, messaging) ?: return null
        // What the user wrote, added by the messaging app to the conversation: no news (#1917).
        val ownMessage = messaging != null && messaging.messages.lastOrNull()?.let { isOwn(it, messaging) } == true
        val rank = Ranking().takeIf { ranking?.getRanking(sbn.key, it) == true }
        val silent = ownMessage || (rank != null && rank.importance < NotificationManager.IMPORTANCE_DEFAULT) ||
            (update && (n.flags and Notification.FLAG_ONLY_ALERT_ONCE != 0 || live != null))
        val whenMs = notificationWhenMs(n.`when`, sbn.postTime, chronometer = live?.chronometer == true)
        val conversation = extractConversation(sbn, n, content.title, messaging)
        // Nor does one come up just for that. An app's chat goes on, for Messages on the PC,
        // which sees whose message it is; a text is there already.
        if (ownMessage && livePost && !update && conversation == null) return null
        return Mirrored(
            key = sbn.key,
            app = sbn.packageName,
            appName = appName(sbn.packageName),
            title = content.title,
            text = content.text,
            sub = content.sub,
            `when` = whenMs,
            actions = actions(n),
            silent = silent,
            sounded = livePost && !silent && sounded(sbn, rank),
            // Android won't let a listener dismiss these, so a PC's Clear all leaves them.
            ongoing = !sbn.isClearable,
            lockScreen = onLockScreen(n.visibility, rank?.let(::chosenVisibility), lockScreenHidesSensitive(context), lockScreenShowsNone(context)),
            icon = icon(sbn.packageName),
            image = image(sbn.key, postingUid(sbn), n, content.title, content.text, messaging),
            live = live,
            conversation = conversation,
        ).whole()
    }

    private fun shouldMirror(sbn: StatusBarNotification, live: NotificationLive?): Boolean {
        val n = sbn.notification
        return mirrors(
            own = sbn.packageName == context.packageName,
            flags = n.flags,
            category = n.category,
            mediaSession = (n.extras ?: Bundle.EMPTY).containsKey(Notification.EXTRA_MEDIA_SESSION),
            live = live != null,
            clearable = sbn.isClearable,
        )
    }

    /** A notification's progress or timer alone, without reading the rest of it. */
    fun live(sbn: StatusBarNotification): NotificationLive? = sbn.notification?.let(::extractLive)

    private fun extractLive(n: Notification): NotificationLive? {
        val extras = n.extras ?: Bundle.EMPTY
        var progress = extras.getInt(Notification.EXTRA_PROGRESS, 0).coerceAtLeast(0)
        var progressMax = extras.getInt(Notification.EXTRA_PROGRESS_MAX, 0).coerceAtLeast(0)
        var indeterminate = extras.getBoolean(Notification.EXTRA_PROGRESS_INDETERMINATE, false)
        val chronometer = extras.getBoolean(Notification.EXTRA_SHOW_CHRONOMETER, false) && n.`when` > 0L
        val countdown = chronometer && extras.getBoolean(Notification.EXTRA_CHRONOMETER_COUNT_DOWN, false)
        var chip: String? = null
        var promoted = false
        var segments: List<LiveSegment> = emptyList()
        var points: List<LivePoint> = emptyList()

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.BAKLAVA) {
            try {
                chip = n.shortCriticalText
                promoted = (n.flags and Notification.FLAG_PROMOTED_ONGOING != 0) ||
                    extras.getBoolean("android.requestPromotedOngoing", false)
                val style = Notification.Builder.recoverBuilder(context, n).style as? Notification.ProgressStyle
                if (style != null) {
                    val styleIndeterminate = style.isProgressIndeterminate
                    val styleSegments = style.progressSegments.orEmpty().filterNotNull().mapNotNull { seg ->
                        val len = seg.length.coerceAtLeast(0)
                        if (len > 0) {
                            LiveSegment(
                                length = len.toUInt(),
                                color = seg.color.takeIf { it != 0 }?.toUInt(),
                            )
                        } else {
                            null
                        }
                    }.take(MAX_SEGMENTS)
                    val stylePoints = style.progressPoints.orEmpty().filterNotNull().mapNotNull { pt ->
                        val pos = pt.position.coerceAtLeast(0)
                        LivePoint(
                            position = pos.toUInt(),
                            color = pt.color.takeIf { it != 0 }?.toUInt(),
                        )
                    }.take(MAX_POINTS)
                    val segTotal = styleSegments.sumOf { it.length.toLong() }.coerceAtMost(Int.MAX_VALUE.toLong()).toInt()
                    val styleMax = if (segTotal > 0) segTotal else style.progressMax.coerceAtLeast(0)
                    val styleProgress = if (styleMax > 0) style.progress.coerceIn(0, styleMax) else progress
                    indeterminate = styleIndeterminate
                    segments = styleSegments
                    points = stylePoints
                    if (styleMax > 0) {
                        progressMax = styleMax
                        progress = styleProgress
                    }
                }
            } catch (e: VirtualMachineError) {
                throw e
            } catch (_: Throwable) {
                // Vendor ROMs can return nulls from Java platform getters in ProgressStyle (#1488).
            }
        }

        return buildLive(
            progress = progress,
            progressMax = progressMax,
            indeterminate = indeterminate,
            chip = chip,
            segments = segments,
            points = points,
            chronometer = chronometer,
            countdown = countdown,
            promoted = promoted,
        )
    }

    /** What the user picked for the lock screen. Before Android 12 only the channel says it, which is where Android took it from. */
    private fun chosenVisibility(rank: Ranking): Int? =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) rank.lockscreenVisibilityOverride else rank.channel?.lockscreenVisibility

    private fun sounded(sbn: StatusBarNotification, rank: Ranking?): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q || rank == null ||
            !rank.matchesInterruptionFilter()
        ) return false
        val sound = rank.channel?.sound ?: return false
        if (sound == Uri.EMPTY) return false

        // The timestamp also counts vibration. Require a sound on the channel,
        // an audible ringer, and a fresh alert (not the last post's alert).
        val alertedAt = rank.lastAudiblyAlertedMillis
        if (alertedAt < sbn.postTime || System.currentTimeMillis() - alertedAt !in 0L..2_000L) return false
        val audio = context.getSystemService(AudioManager::class.java) ?: return false
        return audio.ringerMode == AudioManager.RINGER_MODE_NORMAL &&
            !audio.isStreamMute(AudioManager.STREAM_NOTIFICATION) &&
            audio.getStreamVolume(AudioManager.STREAM_NOTIFICATION) > 0
    }

    /** Whether the user wrote [message]: by Android's rule one without a person, or with [style]'s own. */
    private fun isOwn(
        message: NotificationCompat.MessagingStyle.Message,
        style: NotificationCompat.MessagingStyle,
    ): Boolean {
        val person = message.person ?: return true
        val userKey = style.user.key?.takeIf { it.isNotBlank() }
        val personKey = person.key?.takeIf { it.isNotBlank() }
        if (userKey != null && personKey != null) return personKey == userKey
        val userName = style.user.name?.toString()?.trim()
        return !userName.isNullOrEmpty() && person.name?.toString()?.trim() == userName
    }

    private data class Content(val title: String?, val text: String?, val sub: String?)

    /** Title and text, from a conversation's last message when there is one. */
    private fun content(n: Notification, conversation: NotificationCompat.MessagingStyle?): Content? {
        val extras = n.extras ?: Bundle.EMPTY
        val last = conversation?.messages?.lastOrNull()
        if (conversation != null && last != null) {
            val sender = last.person?.name?.toString()
            val group = conversation.isGroupConversation
            val title = conversation.conversationTitle?.toString()?.takeIf { group } ?: sender
            val text = last.text?.toString()?.let { if (group && sender != null) "$sender: $it" else it }
            return Content(title, text, extras.text(Notification.EXTRA_SUB_TEXT)).takeIf { it.hasContent() }
        }
        val lines = extras.getCharSequenceArray(Notification.EXTRA_TEXT_LINES)?.joinToString("\n")
        val text = extras.text(Notification.EXTRA_BIG_TEXT) ?: lines?.ifBlank { null } ?: extras.text(Notification.EXTRA_TEXT)
        val title = extras.text(Notification.EXTRA_TITLE_BIG) ?: extras.text(Notification.EXTRA_TITLE)
        return Content(title, text, extras.text(Notification.EXTRA_SUB_TEXT)).takeIf { it.hasContent() }
    }

    private fun Content.hasContent() = !title.isNullOrBlank() || !text.isNullOrBlank()

    private fun Bundle.text(key: String): String? = getCharSequence(key)?.toString()?.trim()?.ifEmpty { null }

    /** Buttons, with their index (and kind when read/reply) as ID; reply actions take free text. */
    private fun actions(n: Notification): List<MirroredAction> {
        val all = allActions(n)
        val callType = n.extras?.getInt(EXTRA_CALL_TYPE, AppCallRules.CALL_TYPE_NONE) ?: AppCallRules.CALL_TYPE_NONE
        return if (AppCallRules.mayBeCall(n.category, callType)) withoutRepeats(all) else all
    }

    private fun allActions(n: Notification): List<MirroredAction> =
        n.actions.orEmpty().mapIndexedNotNull { index, action ->
            if (action == null) return@mapIndexedNotNull null
            val title = action.title?.toString()?.trim()
            if (title.isNullOrEmpty() || action.actionIntent == null) return@mapIndexedNotNull null
            val reply = action.remoteInputs.orEmpty().filterNotNull().any { it.allowFreeFormInput }
            val semantic = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) action.semanticAction else 0
            MirroredAction(
                id = NotificationActions.actionId(index, semantic, title, reply),
                title = title,
                reply = reply,
            )
        }

    /**
     * The picture a notification shows, as a small JPEG: a big picture, or
     * the last image in a conversation. `null` when there's none or it
     * can't be read (images in messages often aren't shared with listeners).
     */
    private fun image(
        key: String,
        postingUid: Int,
        n: Notification,
        title: String?,
        text: String?,
        messaging: NotificationCompat.MessagingStyle?,
    ): ByteArray? = runCatching {
        val source = pictureSource(n, postingUid, messaging) ?: return null
        val cacheKey = if (source.byPixels) {
            // The same pixels make the same JPEG, whichever post or bitmap they
            // came in: an app that rebuilds its notification for each update
            // hands over a new bitmap every time, with new text.
            "pixels\u0001${source.id}"
        } else {
            // Apps reuse a key for new posts (X does), and a bitmap's size and
            // generation ID can repeat, so the post's text is part of the key too:
            // an update to the same post reuses its picture, a new post never does.
            "$key\u0001${source.id}\u0001${title.orEmpty()}\u0001${text.orEmpty()}"
        }
        images.get(cacheKey)?.let { return it }
        val bitmap = source.load() ?: return null
        jpeg(bitmap).also { bytes ->
            if (bitmap !== source.owned) bitmap.recycle()
            if (bytes != null) images.put(cacheKey, bytes)
        }
    }.getOrNull()

    /**
     * Where a picture comes from: an ID for caching (made from its pixels when
     * [byPixels]), and how to load it.
     */
    private class Picture(
        val id: String,
        val owned: Bitmap?,
        val byPixels: Boolean = false,
        val load: () -> Bitmap?,
    )

    /**
     * An ID for a bitmap's pixels, when reading them costs little next to
     * scaling and encoding them; `null` for a hardware bitmap (its pixels
     * can't be read here), one too large to read cheaply, or a failed read.
     */
    private fun pixelKey(bitmap: Bitmap): String? = runCatching {
        if (bitmap.isRecycled || bitmap.config == Bitmap.Config.HARDWARE) return null
        val size = bitmap.byteCount
        if (size <= 0 || size > MAX_HASHED_PIXEL_BYTES) return null
        val pixels = java.nio.ByteBuffer.allocate(size)
        bitmap.copyPixelsToBuffer(pixels)
        "${bitmap.width}x${bitmap.height}:${bitmap.config}:${pixelsHash(pixels.array())}"
    }.getOrNull()

    private fun canPostingAppReadUri(uri: Uri, postingUid: Int): Boolean {
        val scheme = uri.scheme
        if (scheme.equals("android.resource", ignoreCase = true)) return true
        if (!scheme.equals("content", ignoreCase = true)) return false
        val authority = uri.authority?.takeIf { it.isNotBlank() } ?: return false
        val provider = runCatching { packages.resolveContentProvider(authority, 0) }.getOrNull() ?: return false
        val hasExplicitGrant = context.checkUriPermission(
            uri,
            0,
            postingUid,
            Intent.FLAG_GRANT_READ_URI_PERMISSION,
        ) == PackageManager.PERMISSION_GRANTED
        val readPerm = provider.readPermission
        val holdsReadPerm = !readPerm.isNullOrEmpty() &&
            context.checkPermission(readPerm, 0, postingUid) == PackageManager.PERMISSION_GRANTED
        val mediaPerm = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            Manifest.permission.READ_MEDIA_IMAGES
        } else {
            Manifest.permission.READ_EXTERNAL_STORAGE
        }
        val holdsMediaPerm = context.checkPermission(mediaPerm, 0, postingUid) == PackageManager.PERMISSION_GRANTED
        return canSenderReadUri(
            scheme = scheme,
            authority = authority,
            appPackage = context.packageName,
            appUid = context.applicationInfo.uid,
            postingUid = postingUid,
            providerUid = provider.applicationInfo.uid,
            providerExported = provider.exported,
            providerReadPerm = readPerm,
            hasExplicitUriGrant = hasExplicitGrant,
            holdsReadPerm = holdsReadPerm,
            holdsMediaPerm = holdsMediaPerm,
        )
    }

    private fun isSafeIcon(icon: Icon?, postingUid: Int): Boolean {
        if (icon == null) return false
        val compat = runCatching { IconCompat.createFromIcon(context, icon) }.getOrNull() ?: return false
        return when (compat.type) {
            IconCompat.TYPE_URI, IconCompat.TYPE_URI_ADAPTIVE_BITMAP -> {
                val uri = runCatching { compat.uri }.getOrNull() ?: return false
                canPostingAppReadUri(uri, postingUid)
            }
            else -> true
        }
    }

    private fun pictureSource(
        n: Notification,
        postingUid: Int,
        messaging: NotificationCompat.MessagingStyle?,
    ): Picture? {
        val extras = n.extras ?: Bundle.EMPTY
        val bitmap = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            extras.getParcelable(Notification.EXTRA_PICTURE, Bitmap::class.java)
        } else {
            @Suppress("DEPRECATION")
            extras.getParcelable(Notification.EXTRA_PICTURE) as? Bitmap
        }
        if (bitmap != null) {
            val pixels = pixelKey(bitmap)
            if (pixels != null) return Picture(pixels, bitmap, byPixels = true) { bitmap }
            return Picture("${bitmap.width}x${bitmap.height}:${bitmap.generationId}", bitmap) { bitmap }
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            val icon = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                extras.getParcelable(Notification.EXTRA_PICTURE_ICON, Icon::class.java)
            } else {
                @Suppress("DEPRECATION")
                extras.getParcelable(Notification.EXTRA_PICTURE_ICON) as? Icon
            }
            if (icon != null && isSafeIcon(icon, postingUid)) {
                return Picture("icon:${icon.hashCode()}", null) { icon.loadDrawable(context)?.toBitmap() }
            }
        }
        val message = messaging
            ?.messages
            ?.lastOrNull { it.dataMimeType?.startsWith("image/") == true && it.dataUri != null }
        val uri = message?.dataUri ?: return null
        if (!canPostingAppReadUri(uri, postingUid)) return null
        return Picture(uri.toString(), null) { decode(uri) }
    }

    /** Decodes an image URI at about the size it's sent at (it may be huge). */
    private fun decode(uri: Uri): Bitmap? {
        val resolver = context.contentResolver
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        resolver.openFileDescriptor(uri, "r")?.use { pfd ->
            if (!OutgoingFiles.isSafeOpenedFd(context, pfd)) return null
            ParcelFileDescriptor.AutoCloseInputStream(pfd).use { BitmapFactory.decodeStream(it, null, bounds) }
        } ?: return null
        val longest = maxOf(bounds.outWidth, bounds.outHeight)
        if (longest <= 0) return null
        var sample = 1
        while (longest / (sample * 2) >= IMAGE_PX) sample *= 2
        val options = BitmapFactory.Options().apply { inSampleSize = sample }
        return resolver.openFileDescriptor(uri, "r")?.use { pfd ->
            if (!OutgoingFiles.isSafeOpenedFd(context, pfd)) return null
            ParcelFileDescriptor.AutoCloseInputStream(pfd).use { BitmapFactory.decodeStream(it, null, options) }
        }
    }

    /** A JPEG that fits the protocol's limit, smaller and softer if needed. */
    private fun jpeg(bitmap: Bitmap): ByteArray? {
        for ((side, quality) in listOf(IMAGE_PX to 82, IMAGE_PX to 70, IMAGE_PX to 55, SMALL_IMAGE_PX to 70)) {
            val scale = minOf(1f, side.toFloat() / maxOf(bitmap.width, bitmap.height))
            val sized = if (scale < 1f) {
                bitmap.scale((bitmap.width * scale).toInt().coerceAtLeast(1), (bitmap.height * scale).toInt().coerceAtLeast(1))
            } else {
                bitmap
            }
            val bytes = ByteArrayOutputStream().use { out ->
                sized.compress(Bitmap.CompressFormat.JPEG, quality, out)
                out.toByteArray()
            }
            if (sized !== bitmap) sized.recycle()
            if (bytes.size <= MAX_IMAGE_BYTES) return bytes
        }
        return null
    }

    fun appName(pkg: String): String = names.get(pkg) ?: runCatching {
        packages.getApplicationLabel(packages.getApplicationInfo(pkg, 0)).toString()
    }.getOrDefault(pkg).also { names.put(pkg, it) }

    /** The app's icon as a small PNG (the core sends it once per PC). */
    private fun icon(pkg: String): ByteArray? = icons.get(pkg) ?: runCatching {
        val drawable = packages.getApplicationIcon(pkg)
        val bitmap = drawable.toBitmap(ICON_PX, ICON_PX, Bitmap.Config.ARGB_8888)
        try {
            ByteArrayOutputStream().use { out ->
                bitmap.compress(Bitmap.CompressFormat.PNG, 100, out)
                out.toByteArray()
            }
        } finally {
            if (drawable !is BitmapDrawable || drawable.bitmap !== bitmap) {
                bitmap.recycle()
            }
        }
    }.getOrNull()?.takeIf { it.size <= MAX_ICON_BYTES }?.also { icons.put(pkg, it) }

    /**
     * Extracts `Notification.MessagingStyle` conversation metadata so chat apps
     * (RCS, WhatsApp, Telegram, Signal, etc.) can be shown in the unified
     * Messages inbox alongside SMS. Omits `conversation` when the notification
     * comes from the default SMS app and the message is already in the system
     * SMS provider.
     */
    private fun extractConversation(
        sbn: StatusBarNotification,
        n: Notification,
        fallbackTitle: String?,
        messaging: NotificationCompat.MessagingStyle?,
    ): NotificationConversation? = runCatching {
        val style = messaging ?: return null
        val isGroup = style.isGroupConversation
        val personAvatars = HashMap<String, ByteArray?>()

        val rawMessages = style.messages.mapNotNull { m ->
            val text = m.text?.toString()?.trim().orEmpty()
            if (text.isEmpty()) return@mapNotNull null
            val person = m.person
            val selfSent = person == null || isOwn(m, style)
            val sender = if (selfSent) {
                null
            } else {
                person.name?.toString()?.trim()?.takeIf { it.isNotEmpty() }?.take(MAX_SENDER_CHARS)
            }
            val time = if (m.timestamp > 0L) m.timestamp else sbn.postTime
            val avatar = if (selfSent || person.icon == null) {
                null
            } else {
                val cacheKey = person.key ?: person.name?.toString().orEmpty()
                personAvatars.getOrPut(cacheKey) {
                    runCatching { avatarFromIcon(person.icon?.toIcon(context), postingUid(sbn)) }.getOrNull()
                }
            }
            NotificationChatMessage(
                sender = sender,
                text = text,
                time = time,
                selfSent = selfSent,
                avatar = avatar,
            )
        }.takeLast(MAX_CONVERSATION_MESSAGES)

        if (rawMessages.isEmpty()) return null

        val defaultSmsPkg = runCatching { Telephony.Sms.getDefaultSmsPackage(context) }.getOrNull()
        if (defaultSmsPkg != null && sbn.packageName == defaultSmsPkg && PhoneSms.canRead(context)) {
            val latest = rawMessages.last()
            if (PhoneSms.isRecentSmsInProvider(context, latest.text, latest.time)) {
                return null
            }
        }

        val convAvatar = avatarFromIcon(n.getLargeIcon(), postingUid(sbn))
            ?: rawMessages.lastOrNull { !it.selfSent && it.avatar != null }?.avatar

        buildConversation(
            styleTitle = style.conversationTitle?.toString(),
            fallbackTitle = fallbackTitle,
            isGroup = isGroup,
            convAvatar = convAvatar,
            messages = rawMessages,
            id = conversationId(sbn.key, n.shortcutId),
        )
    }.getOrNull()

    /**
     * The posting app's UID, for checking what it may read. `sbn.uid` is
     * Android 10+; before that the package's UID in our own user, and -1
     * (nothing readable) for another profile's notifications.
     */
    private fun postingUid(sbn: StatusBarNotification): Int =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            sbn.uid
        } else if (sbn.user != android.os.Process.myUserHandle()) {
            -1
        } else {
            runCatching { context.packageManager.getPackageUid(sbn.packageName, 0) }.getOrDefault(-1)
        }

    /** Who's calling, for a call notification (#434): CallStyle's caller, else its title. */
    fun callerName(sbn: StatusBarNotification): String? {
        val n = sbn.notification ?: return null
        val extras = n.extras
        return (if (extras != null) app.nectarlink.android.calls.AppCalls.callerName(n) else null)
            ?: (extras ?: Bundle.EMPTY).text(Notification.EXTRA_TITLE)
    }

    /** The caller's photo for a call notification (#434): CallStyle's caller, else the large icon. */
    fun callerPhoto(sbn: StatusBarNotification): ByteArray? {
        val n = sbn.notification ?: return null
        val icon = (if (n.extras != null) app.nectarlink.android.calls.AppCalls.callerIcon(n) else null)
            ?: n.getLargeIcon()
        return avatarFromIcon(icon, postingUid(sbn))
    }

    /** Scales and compresses a notification or person `Icon` to a `<= 16 KiB` JPEG. */
    private fun avatarFromIcon(icon: Icon?, postingUid: Int): ByteArray? = runCatching {
        if (!isSafeIcon(icon, postingUid)) return null
        val drawable = icon!!.loadDrawable(context) ?: return null
        val w = drawable.intrinsicWidth.takeIf { it > 0 } ?: AVATAR_PX
        val h = drawable.intrinsicHeight.takeIf { it > 0 } ?: AVATAR_PX
        val scale = minOf(1f, AVATAR_PX.toFloat() / maxOf(w, h))
        val targetW = (w * scale).toInt().coerceAtLeast(1)
        val targetH = (h * scale).toInt().coerceAtLeast(1)
        val bitmap = drawable.toBitmap(targetW, targetH, Bitmap.Config.ARGB_8888)
        try {
            // The same face again (each update of a chat or call brings its
            // avatars anew): the JPEG made last time.
            val pixels = pixelKey(bitmap)
            pixels?.let { avatars.get(it) }?.let { return it }
            for (quality in intArrayOf(80, 65, 50)) {
                val bytes = ByteArrayOutputStream().use { out ->
                    bitmap.compress(Bitmap.CompressFormat.JPEG, quality, out)
                    out.toByteArray()
                }
                if (bytes.isNotEmpty() && bytes.size <= MAX_AVATAR_BYTES) {
                    if (pixels != null) avatars.put(pixels, bytes)
                    return bytes
                }
            }
            null
        } finally {
            bitmap.recycle()
        }
    }.getOrNull()

    internal companion object {
        const val ICON_PX = 96
        const val MAX_ICON_BYTES = 64 * 1024
        const val AVATAR_PX = 96
        const val MAX_AVATAR_BYTES = 16 * 1024
        const val MAX_CONVERSATION_MESSAGES = 25
        const val MAX_CONVERSATION_ID_BYTES = 256
        const val MAX_SENDER_CHARS = 128
        const val MAX_TITLE_CHARS = 256
        /** Pictures' longest side, and the fallback for large ones. */
        const val IMAGE_PX = 512
        const val SMALL_IMAGE_PX = 360
        const val MAX_IMAGE_BYTES = 160 * 1024
        /** Most pixel bytes read to tell pictures apart (1024 x 1024 at 4 bytes a pixel). */
        const val MAX_HASHED_PIXEL_BYTES = 4 * 1024 * 1024

        /**
         * A 64-bit fingerprint of a picture's pixels: CRC-32 and Adler-32 side
         * by side, both run natively, so it costs far less than encoding the
         * picture.
         */
        internal fun pixelsHash(pixels: ByteArray): String {
            val crc = java.util.zip.CRC32().apply { update(pixels) }.value
            val adler = java.util.zip.Adler32().apply { update(pixels) }.value
            return "%08x%08x".format(crc, adler)
        }
        const val MAX_CHIP_CHARS = 16
        const val MAX_SEGMENTS = 16
        const val MAX_POINTS = 16

        /**
         * Whether a notification goes to PCs. Group summaries repeat their
         * children, media players have their own feature, and ongoing ones
         * (a download, a running service) only while they're live updates.
         *
         * `FLAG_LOCAL_ONLY` doesn't keep one back (#1216): it asks not to be
         * bridged to a watch, and WeChat marks its messages with it, so none
         * of them reached the PC.
         */
        internal fun mirrors(
            own: Boolean,
            flags: Int,
            category: String?,
            mediaSession: Boolean,
            live: Boolean,
            clearable: Boolean,
        ): Boolean {
            if (own) return false
            if (flags and Notification.FLAG_GROUP_SUMMARY != 0) return false
            if (category == Notification.CATEGORY_TRANSPORT || mediaSession) return false
            if (live) return true
            val ongoingSkipped = Notification.FLAG_ONGOING_EVENT or Notification.FLAG_FOREGROUND_SERVICE
            return clearable && flags and ongoingSkipped == 0 && category != Notification.CATEGORY_PROGRESS
        }

        /** `Notification.EXTRA_CALL_TYPE` (CallStyle, Android 12+). */
        private const val EXTRA_CALL_TYPE = "android.callType"

        /**
         * A call's buttons, each name once: Android's CallStyle puts its own Hang up in front
         * of the phone app's, and some of those (Xiaomi's) bring one too (#1857). Both end
         * the call; the first is Android's.
         */
        internal fun withoutRepeats(actions: List<MirroredAction>): List<MirroredAction> =
            actions.filterIndexed { at, action ->
                action.reply || actions.take(at).none { !it.reply && it.title == action.title }
            }

        internal fun canSenderReadUri(
            scheme: String?,
            authority: String?,
            appPackage: String,
            appUid: Int,
            postingUid: Int,
            providerUid: Int?,
            providerExported: Boolean,
            providerReadPerm: String?,
            hasExplicitUriGrant: Boolean,
            holdsReadPerm: Boolean,
            holdsMediaPerm: Boolean,
        ): Boolean {
            if (scheme.equals("android.resource", ignoreCase = true)) return true
            if (!scheme.equals("content", ignoreCase = true)) return false
            val cleanAuth = OutgoingFiles.stripAuthorityUserInfo(authority) ?: return false
            if (!OutgoingFiles.isAllowedShareUri(scheme, cleanAuth, appPackage)) return false
            if (cleanAuth == "${appPackage.lowercase()}.files") return false
            if (providerUid == null || providerUid == appUid) return false
            if (providerUid == postingUid) return true
            if (hasExplicitUriGrant) return true
            if (cleanAuth == "media") return holdsMediaPerm
            return providerExported && !providerReadPerm.isNullOrEmpty() && holdsReadPerm
        }

        internal fun buildConversation(
            styleTitle: String?,
            fallbackTitle: String?,
            isGroup: Boolean,
            convAvatar: ByteArray?,
            messages: List<NotificationChatMessage>,
            id: String? = null,
        ): NotificationConversation? {
            val cleanMessages = messages
                .filter { it.text.isNotBlank() }
                .takeLast(MAX_CONVERSATION_MESSAGES)
                .map { msg ->
                    val cleanSender = if (msg.selfSent) {
                        null
                    } else {
                        msg.sender?.trim()?.takeIf { it.isNotEmpty() }?.take(MAX_SENDER_CHARS)
                    }
                    val cleanAvatar = msg.avatar?.takeIf { it.isNotEmpty() && it.size <= MAX_AVATAR_BYTES }
                    msg.copy(
                        sender = cleanSender,
                        text = msg.text.trim(),
                        avatar = cleanAvatar,
                    )
                }
            if (cleanMessages.isEmpty()) return null
            val trimmedStyleTitle = styleTitle?.trim()?.takeIf { it.isNotEmpty() }
            val latestNonSelfSender = cleanMessages.lastOrNull { !it.selfSent && !it.sender.isNullOrEmpty() }?.sender
            val trimmedFallback = fallbackTitle?.trim()?.takeIf { it.isNotEmpty() }
            val title = (if (isGroup) trimmedStyleTitle ?: latestNonSelfSender else latestNonSelfSender ?: trimmedStyleTitle)
                ?: trimmedFallback
                ?: return null
            return NotificationConversation(
                v = 1u,
                title = title.take(MAX_TITLE_CHARS),
                group = isGroup,
                avatar = convAvatar?.takeIf { it.isNotEmpty() && it.size <= MAX_AVATAR_BYTES },
                messages = cleanMessages,
                id = id,
                unnamed = isGroup && trimmedStyleTitle == null,
            )
        }

        /**
         * A lasting ID for the chat of the notification [key]: the app's own shortcut for it, with
         * the Android user, since an app cloned for a second account uses the same ones. `null`
         * when the app names none; a PC then goes by the notification's key and title.
         */
        internal fun conversationId(key: String, shortcutId: String?): String? {
            val shortcut = shortcutId?.takeIf { it.isNotBlank() } ?: return null
            return "${key.substringBefore('|')}|$shortcut"
                .takeIf { it.toByteArray().size <= MAX_CONVERSATION_ID_BYTES }
        }

        internal fun buildLive(
            progress: Int,
            progressMax: Int,
            indeterminate: Boolean,
            chip: String?,
            segments: List<LiveSegment>,
            points: List<LivePoint>,
            chronometer: Boolean,
            countdown: Boolean,
            promoted: Boolean,
        ): NotificationLive? {
            val cleanSegments = segments.filter { it.length > 0u }.take(MAX_SEGMENTS)
            val segTotal = cleanSegments.sumOf { it.length.toLong() }.coerceAtMost(Int.MAX_VALUE.toLong()).toInt()
            val effectiveMax = when {
                progressMax > 0 -> progressMax
                segTotal > 0 -> segTotal
                else -> 0
            }
            val cleanChip = chip?.trim()?.takeIf { it.isNotEmpty() }?.take(MAX_CHIP_CHARS)
            val hasProgress = effectiveMax > 0 || indeterminate
            val isLive = hasProgress || chronometer || cleanSegments.isNotEmpty() || cleanChip != null || promoted
            if (!isLive) return null
            val clampedProgress = if (effectiveMax > 0) progress.coerceIn(0, effectiveMax) else 0
            val cleanPoints = if (effectiveMax > 0) {
                points.filter { it.position <= effectiveMax.toUInt() }.take(MAX_POINTS)
            } else {
                emptyList()
            }
            val determinate = !indeterminate && effectiveMax > 0
            return NotificationLive(
                progress = if (determinate) clampedProgress.toUInt() else null,
                max = if (determinate) effectiveMax.toUInt() else null,
                indeterminate = indeterminate,
                chip = cleanChip,
                segments = cleanSegments,
                points = cleanPoints,
                chronometer = chronometer,
                countdown = chronometer && countdown,
            )
        }

        /**
         * When the notification happened. Apps like Telegram re-post unread
         * `FLAG_ONLY_ALERT_ONCE` notifications hours later with a new `sbn.postTime`
         * while keeping `notification.when` at the message's time (#1124), so the
         * app's own time is preferred, but only when it isn't in the future: a
         * calendar or reminder can set `when` to an event still to come, which would
         * sort it above newer posts. A chronometer's `when` is its start or end and
         * is kept whatever it is.
         */
        internal fun notificationWhenMs(notificationWhen: Long, postTime: Long, chronometer: Boolean = false): Long =
            when {
                notificationWhen <= 0L -> postTime
                chronometer -> notificationWhen
                notificationWhen <= postTime + WHEN_SLACK_MS -> notificationWhen
                else -> postTime
            }

        /** How far ahead of its post time an app's own time may be (clock skew between app and system). */
        private const val WHEN_SLACK_MS = 60_000L
    }
}

/**
 * What the lock screen shows of a notification, as Android's own works it out: [visibility] is what
 * its app asked for, [chosen] what the user picked for its channel (`VISIBILITY_NO_OVERRIDE` for
 * nothing, null when Android doesn't say), [hidesSensitive] whether they hide sensitive content of
 * all apps, and [showsNone] whether the lock screen shows no notifications at all.
 */
internal fun onLockScreen(visibility: Int, chosen: Int?, hidesSensitive: Boolean, showsNone: Boolean): LockScreen = when {
    showsNone -> LockScreen.SECRET
    chosen == Notification.VISIBILITY_SECRET || visibility == Notification.VISIBILITY_SECRET -> LockScreen.SECRET
    chosen == Notification.VISIBILITY_PRIVATE || chosen == null -> LockScreen.PRIVATE
    hidesSensitive && visibility == Notification.VISIBILITY_PRIVATE -> LockScreen.PRIVATE
    else -> LockScreen.SHOWN
}

/** The lock screen shows no notifications at all. Android shows them until the user says so; when it can't be read, it doesn't. */
internal fun lockScreenShowsNone(context: Context): Boolean = runCatching {
    Settings.Secure.getInt(context.contentResolver, "lock_screen_show_notifications", 1) == 0
}.getOrDefault(true)

/**
 * Android's "Show sensitive content" for the lock screen is off. When it can't be read, it counts
 * as off, and so does a phone with a screen lock that has no answer to it yet.
 */
internal fun lockScreenHidesSensitive(context: Context): Boolean = runCatching {
    when (Settings.Secure.getInt(context.contentResolver, "lock_screen_allow_private_notifications", -1)) {
        0 -> true
        -1 -> context.getSystemService(KeyguardManager::class.java)?.isDeviceSecure != false
        else -> false
    }
}.getOrDefault(true)

/** All its text [whole]: one notification with half an emoji would keep the whole list from PCs. */
private fun Mirrored.whole(): Mirrored = copy(
    key = key.whole(),
    app = app.whole(),
    appName = appName.whole(),
    title = title?.whole(),
    text = text?.whole(),
    sub = sub?.whole(),
    actions = actions.map { it.copy(id = it.id.whole(), title = it.title.whole()) },
    live = live?.let { it.copy(chip = it.chip?.whole()) },
    conversation = conversation?.let { chat ->
        chat.copy(
            title = chat.title.whole(),
            id = chat.id?.whole(),
            messages = chat.messages.map { it.copy(sender = it.sender?.whole(), text = it.text.whole()) },
        )
    },
)
