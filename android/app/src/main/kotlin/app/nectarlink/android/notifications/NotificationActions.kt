// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import android.app.PendingIntent
import android.app.RemoteInput
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.service.notification.StatusBarNotification
import app.nectarlink.android.sms.SmsNotificationMatch
import app.nectarlink.core.NotificationFailure

/**
 * How phone notification buttons (including "Mark as read" and inline reply)
 * are identified for PCs and executed back on the phone.
 */
internal object NotificationActions {
    /** Android's `Notification.Action.SEMANTIC_ACTION_MARK_AS_READ` (API 28). */
    internal const val SEMANTIC_MARK_AS_READ = 2

    /**
     * Wait before dismissing a clearable notification whose "Mark as read"
     * action didn't cancel it itself. Leaves room for async BroadcastReceivers
     * and Services (WhatsApp, Telegram, Messages, Gmail) to finish and cancel
     * normally without racing their handlers or firing `deleteIntent` early.
     */
    internal const val MARK_READ_DISMISS_DELAY_MS = 800L

    internal enum class Kind { READ, REPLY }

    internal data class ParsedId(val index: Int, val kind: Kind?)

    /** What [resolve] and [runWith] need of one `Notification.Action`. */
    internal data class Entry(
        val index: Int,
        val title: CharSequence?,
        val semanticAction: Int,
        val hasFreeFormInput: Boolean,
        val hasIntent: Boolean,
        val send: (reply: String?, options: Bundle?) -> Unit,
    ) {
        val marksRead: Boolean
            get() = !hasFreeFormInput && isMarkAsRead(semanticAction, title)
    }

    /** What [runWith] needs of a notification in the shade. */
    internal data class Target(
        val key: String,
        val postTime: Long,
        val clearable: Boolean,
        val actions: List<Entry>,
    )

    internal fun isMarkAsRead(semanticAction: Int, title: CharSequence?): Boolean =
        SmsNotificationMatch.marksRead(semanticAction, title, SEMANTIC_MARK_AS_READ)

    /**
     * Stable wire ID for action [index]. Carries a `:read` or `:reply` hint
     * inside the opaque ID so the phone can still find the right button if the
     * app reorders or rebuilds its notification actions before the PC clicks.
     */
    internal fun actionId(
        index: Int,
        semanticAction: Int,
        title: CharSequence?,
        hasFreeFormInput: Boolean,
    ): String = when {
        hasFreeFormInput -> "$index:reply"
        isMarkAsRead(semanticAction, title) -> "$index:read"
        else -> index.toString()
    }

    internal fun parseId(action: String): ParsedId? {
        val sep = action.indexOf(':')
        if (sep < 0) {
            val index = action.toIntOrNull() ?: return null
            return if (index >= 0) ParsedId(index, null) else null
        }
        val index = action.substring(0, sep).toIntOrNull() ?: return null
        if (index < 0) return null
        val kind = when (action.substring(sep + 1)) {
            "read" -> Kind.READ
            "reply" -> Kind.REPLY
            else -> return null
        }
        return ParsedId(index, kind)
    }

    /**
     * Picks the action [action] refers to, guarding against index drift and
     * never firing a free-form `RemoteInput` action without reply text.
     */
    internal fun resolve(actions: List<Entry>, action: String, reply: String?): Entry? {
        val parsed = parseId(action) ?: return null
        val atIndex = actions.firstOrNull { it.index == parsed.index }?.takeIf { it.hasIntent }
        if (reply != null) {
            return when (parsed.kind) {
                Kind.READ -> null
                Kind.REPLY -> atIndex?.takeIf { it.hasFreeFormInput }
                    ?: actions.firstOrNull { it.hasIntent && it.hasFreeFormInput }
                null -> atIndex?.takeIf { it.hasFreeFormInput }
            }
        }
        return when (parsed.kind) {
            Kind.REPLY -> null
            Kind.READ -> atIndex?.takeIf { it.marksRead }
                ?: actions.firstOrNull {
                    it.hasIntent && !it.hasFreeFormInput && it.semanticAction == SEMANTIC_MARK_AS_READ
                }
                ?: actions.firstOrNull { it.hasIntent && it.marksRead }
            null -> atIndex?.takeIf { !it.hasFreeFormInput }
        }
    }

    /**
     * Runs [action] on the phone's notification [key]. Throws
     * [NotificationFailure.NotFound] when the notification, action, or
     * pending intent is gone.
     */
    fun run(context: Context, listener: NotificationListener, key: String, action: String, reply: String?) {
        runWith(
            key = key,
            action = action,
            reply = reply,
            lookup = { lookup(context, listener, it) },
            dismiss = listener::dismiss,
            scheduleAfter = listener::scheduleAfter,
            buildOptions = { ActionStarts.options() },
        )
    }

    internal fun runWith(
        key: String,
        action: String,
        reply: String?,
        lookup: (String) -> Target?,
        dismiss: (String) -> Unit,
        scheduleAfter: (Long, () -> Unit) -> Unit,
        buildOptions: () -> Bundle?,
    ) {
        val target = lookup(key) ?: throw NotificationFailure.NotFound()
        val chosen = resolve(target.actions, action, reply) ?: throw NotificationFailure.NotFound()
        try {
            chosen.send(reply, buildOptions())
        } catch (_: PendingIntent.CanceledException) {
            throw NotificationFailure.NotFound()
        }
        if (reply == null && chosen.marksRead && target.clearable) {
            val originalPostTime = target.postTime
            scheduleAfter(MARK_READ_DISMISS_DELAY_MS) {
                val current = lookup(key)
                if (current != null && current.clearable && current.postTime == originalPostTime) {
                    try {
                        dismiss(key)
                    } catch (_: RuntimeException) {
                    }
                }
            }
        }
    }

    /**
     * Whether [key] is one of [ownPackage]'s own notifications. Those ask this phone's
     * owner, so only a tap on the phone answers them. A key reads `user|package|id|tag|uid`.
     */
    internal fun isOwn(ownPackage: String, key: String): Boolean = key.split('|', limit = 3).getOrNull(1) == ownPackage

    private fun lookup(context: Context, listener: NotificationListener, key: String): Target? {
        if (isOwn(context.packageName, key)) return null
        val sbn = listener.find(key) ?: return null
        return targetFrom(context, sbn)
    }

    internal fun targetFrom(context: Context, sbn: StatusBarNotification): Target? {
        val notification = sbn.notification ?: return null
        val entries = notification.actions.orEmpty().mapIndexedNotNull { index, action ->
            if (action == null) return@mapIndexedNotNull null
            val intent = action.actionIntent
            val freeFormInputs = action.remoteInputs.orEmpty().filterNotNull().filter { it.allowFreeFormInput }
            val semantic = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) action.semanticAction else 0
            Entry(
                index = index,
                title = action.title,
                semanticAction = semantic,
                hasFreeFormInput = freeFormInputs.isNotEmpty(),
                hasIntent = intent != null,
                send = { reply, options ->
                    if (intent == null) throw NotificationFailure.NotFound()
                    val fillIn = if (reply != null) {
                        if (freeFormInputs.isEmpty()) throw NotificationFailure.NotFound()
                        Intent().also { fill ->
                            val results = Bundle().apply {
                                freeFormInputs.forEach { putCharSequence(it.resultKey, reply) }
                            }
                            RemoteInput.addResultsToIntent(freeFormInputs.toTypedArray(), fill, results)
                            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                                RemoteInput.setResultsSource(fill, RemoteInput.SOURCE_FREE_FORM_INPUT)
                            }
                        }
                    } else {
                        null
                    }
                    intent.send(context, 0, fillIn, null, null, null, options)
                },
            )
        }
        return Target(
            key = sbn.key,
            postTime = sbn.postTime,
            clearable = sbn.isClearable,
            actions = entries,
        )
    }
}
