// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.mirror

import android.app.Notification
import android.app.PendingIntent
import android.content.Context
import android.os.Build
import android.os.Bundle
import android.os.Process
import android.util.Log
import app.nectarlink.android.notifications.ActionStarts
import app.nectarlink.android.notifications.NotificationListener

/**
 * Fires a notification's `contentIntent` into a mirrored app's virtual display
 * so tapping a notification on the PC lands inside that conversation/screen
 * instead of the app's launcher home.
 *
 * Always best-effort: if the notification was dismissed, its `PendingIntent`
 * is null/non-activity/canceled, or an OEM app lock / background-start policy
 * blocks virtual-display launch, it returns false and leaves the launcher
 * activity already running on the virtual display.
 */
internal object NotificationDeepLink {
    private const val TAG = "NotificationDeepLink"

    internal data class Target(
        val packageName: String,
        val isActivity: Boolean,
        val flags: Int = 0,
        val send: (Bundle?) -> Unit,
    )

    fun open(context: Context, pkg: String, userId: Int, key: String, displayId: Int): Boolean {
        val listener = NotificationListener.instance ?: return false
        return openWith(
            pkg = pkg,
            key = key,
            displayId = displayId,
            lookup = { lookupKey ->
                val sbn = listener.find(lookupKey) ?: return@openWith null
                val matchesUser = if (userId == 0) {
                    sbn.user == Process.myUserHandle()
                } else {
                    AppWindows.userIdOf(sbn.user) == userId
                }
                if (!matchesUser) return@openWith null
                val intent = sbn.notification.contentIntent ?: return@openWith null
                val isActivity = Build.VERSION.SDK_INT < Build.VERSION_CODES.S || intent.isActivity
                Target(
                    packageName = sbn.packageName,
                    isActivity = isActivity,
                    flags = sbn.notification.flags,
                    send = { options -> intent.send(context, 0, null, null, null, null, options) },
                )
            },
            dismiss = listener::dismiss,
            buildOptions = { id -> ActionStarts.options(id) },
        )
    }

    internal fun openWith(
        pkg: String,
        key: String,
        displayId: Int,
        lookup: (String) -> Target?,
        dismiss: (String) -> Unit = {},
        buildOptions: (Int) -> Bundle?,
    ): Boolean {
        if (displayId < 0 || key.isEmpty()) return false
        val target = lookup(key) ?: return false
        if (target.packageName != pkg || !target.isActivity) return false
        val options = buildOptions(displayId)
        try {
            target.send(options)
        } catch (_: PendingIntent.CanceledException) {
            runCatching { Log.d(TAG, "notification target expired") }
            return false
        } catch (_: RuntimeException) {
            runCatching { Log.d(TAG, "notification target failed to open") }
            return false
        }
        if ((target.flags and Notification.FLAG_AUTO_CANCEL) != 0) {
            try {
                dismiss(key)
            } catch (_: RuntimeException) {
                runCatching { Log.d(TAG, "opened notification could not be dismissed") }
            }
        }
        return true
    }
}
