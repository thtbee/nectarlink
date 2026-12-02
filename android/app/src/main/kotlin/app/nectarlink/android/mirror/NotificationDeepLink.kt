// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.mirror

import android.app.PendingIntent
import android.content.Context
import android.os.Build
import android.os.Bundle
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
        val send: (Bundle?) -> Unit,
    )

    fun open(context: Context, pkg: String, key: String, displayId: Int): Boolean =
        openWith(
            pkg = pkg,
            key = key,
            displayId = displayId,
            lookup = { lookupKey ->
                val sbn = NotificationListener.instance?.find(lookupKey) ?: return@openWith null
                val intent = sbn.notification.contentIntent ?: return@openWith null
                val isActivity = Build.VERSION.SDK_INT < Build.VERSION_CODES.S || intent.isActivity
                Target(
                    packageName = sbn.packageName,
                    isActivity = isActivity,
                    send = { options -> intent.send(context, 0, null, null, null, null, options) },
                )
            },
            buildOptions = { id -> ActionStarts.options(id) },
        )

    internal fun openWith(
        pkg: String,
        key: String,
        displayId: Int,
        lookup: (String) -> Target?,
        buildOptions: (Int) -> Bundle?,
    ): Boolean {
        if (displayId < 0 || key.isEmpty()) return false
        val target = lookup(key) ?: return false
        if (target.packageName != pkg || !target.isActivity) return false
        val options = buildOptions(displayId)
        return try {
            target.send(options)
            true
        } catch (e: PendingIntent.CanceledException) {
            runCatching { Log.d(TAG, "notification target expired; keeping launcher activity", e) }
            false
        } catch (e: SecurityException) {
            runCatching { Log.d(TAG, "notification target blocked; keeping launcher activity", e) }
            false
        } catch (e: RuntimeException) {
            runCatching { Log.d(TAG, "notification target failed; keeping launcher activity", e) }
            false
        }
    }
}
