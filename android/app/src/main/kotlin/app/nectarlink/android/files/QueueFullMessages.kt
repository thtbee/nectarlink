// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.files

import android.content.Context
import app.nectarlink.android.R
import app.nectarlink.core.NectarlinkException
import app.nectarlink.core.QueueFullKind

/** A persistent send-queue refusal shown in a dialog (and notification when in background). */
@androidx.compose.runtime.Immutable
data class QueueFullNotice(
    val title: String,
    val message: String,
)

/**
 * Formats structured [NectarlinkException.QueueFull] errors into localized
 * user-facing text so English core strings never reach the UI.
 */
internal object QueueFullMessages {
    internal data class Templates(
        val bytesOnly: (requested: String, limit: String) -> String,
        val bytesWithUsed: (requested: String, limit: String, used: String) -> String,
        val tooManyItems: (used: Long, limit: Long) -> String,
        val clipboardImageTooLarge: (requested: String, limit: String) -> String,
    )

    internal fun format(
        kind: QueueFullKind,
        requested: ULong,
        used: ULong,
        limit: ULong,
        formatBytes: (Long) -> String,
        templates: Templates,
    ): String {
        val reqLong = requested.coerceAtMost(Long.MAX_VALUE.toULong()).toLong()
        val usedLong = used.coerceAtMost(Long.MAX_VALUE.toULong()).toLong()
        val limitLong = limit.coerceAtMost(Long.MAX_VALUE.toULong()).toLong()
        return when (kind) {
            QueueFullKind.BYTES_LIMIT -> {
                val reqText = formatBytes(reqLong)
                val limitText = formatBytes(limitLong)
                if (usedLong > 0L) {
                    templates.bytesWithUsed(reqText, limitText, formatBytes(usedLong))
                } else {
                    templates.bytesOnly(reqText, limitText)
                }
            }
            QueueFullKind.TOO_MANY_ITEMS -> templates.tooManyItems(usedLong, limitLong)
            QueueFullKind.CLIPBOARD_IMAGE_TOO_LARGE ->
                templates.clipboardImageTooLarge(formatBytes(reqLong), formatBytes(limitLong))
        }
    }

    fun format(context: Context, error: NectarlinkException.QueueFull): String = format(
        kind = error.kind,
        requested = error.requested,
        used = error.used,
        limit = error.limit,
        formatBytes = { bytes -> FileSizes.short(context, bytes) },
        templates = Templates(
            bytesOnly = { req, lim ->
                context.getString(R.string.send_queue_full_bytes, req, lim)
            },
            bytesWithUsed = { req, lim, used ->
                context.getString(R.string.send_queue_full_bytes_with_used, req, lim, used)
            },
            tooManyItems = { used, lim ->
                context.getString(R.string.send_queue_full_items, used, lim)
            },
            clipboardImageTooLarge = { req, lim ->
                context.getString(R.string.send_queue_full_clipboard_image, req, lim)
            },
        ),
    )

    fun notice(context: Context, error: NectarlinkException.QueueFull): QueueFullNotice =
        QueueFullNotice(
            title = context.getString(R.string.send_queue_full_title),
            message = format(context, error),
        )
}
