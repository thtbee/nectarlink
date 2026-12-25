// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.app.Notification
import android.app.PendingIntent
import android.content.Context
import android.os.Build
import android.os.Bundle
import android.util.Log
import android.view.Display
import androidx.annotation.RequiresApi
import app.nectarlink.android.notifications.ActionStarts
import app.nectarlink.android.notifications.NotificationListener

/**
 * Opens a notification clicked on a PC in its app's window (#879): sends
 * its content intent to the window's display, as a tap on the phone sends
 * it to the phone's screen, so the window lands on the conversation or
 * screen the notification is about.
 *
 * Only an activity intent the window's own app made, for a notification of
 * that app and user, on Android 12+ (where Android says what an intent
 * starts), and never on the phone's own screen. When it can't (the
 * notification is gone, its intent was cancelled, Android refuses that
 * display), the window stays on the app as it is.
 */
internal object NotificationDeepLink {
    private const val TAG = "NotificationDeepLink"

    /** What [openWith] needs of a notification in the shade. */
    internal data class Target(
        /** The app that posted it. */
        val packageName: String,
        /** The app that made its content intent. */
        val creatorPackage: String?,
        /** Whether its content intent starts an activity. */
        val isActivity: Boolean,
        /** `Notification.flags`. */
        val flags: Int = 0,
        /** Sends its content intent with these activity options. */
        val send: (Bundle?) -> Unit,
    )

    /**
     * Opens the notification [key] on [displayId], the window of [pkg] for
     * Android user [userId]; true if its intent went.
     */
    fun open(context: Context, pkg: String, userId: Int, key: String, displayId: Int): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return false
        val listener = NotificationListener.instance ?: return false
        return openWith(
            pkg = pkg,
            key = key,
            displayId = displayId,
            lookup = { lookup(context, listener, userId, it) },
            dismiss = listener::dismiss,
            buildOptions = { ActionStarts.options(it) },
        )
    }

    @RequiresApi(Build.VERSION_CODES.S)
    private fun lookup(context: Context, listener: NotificationListener, userId: Int, key: String): Target? {
        val sbn = listener.find(key) ?: return null
        if (AppWindows.userIdOf(sbn.user) != userId) return null
        val intent = sbn.notification.contentIntent ?: return null
        return Target(
            packageName = sbn.packageName,
            creatorPackage = intent.creatorPackage,
            isActivity = intent.isActivity,
            flags = sbn.notification.flags,
            send = { options -> intent.send(context, 0, null, null, null, null, options) },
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
        // Never the phone's own screen: the phone stays as it was.
        if (displayId <= Display.DEFAULT_DISPLAY || key.isEmpty()) return false
        val target = lookup(key) ?: return false
        if (target.packageName != pkg || target.creatorPackage != pkg || !target.isActivity) return false
        try {
            target.send(buildOptions(displayId))
        } catch (_: PendingIntent.CanceledException) {
            runCatching { Log.d(TAG, "the notification's intent was cancelled") }
            return false
        } catch (_: RuntimeException) {
            // Android refused the display (SecurityException) or the start.
            runCatching { Log.d(TAG, "the notification's screen couldn't open in its window") }
            return false
        }
        // As a tap on the phone would: an auto-cancel notification goes once opened.
        if (target.flags and Notification.FLAG_AUTO_CANCEL != 0) {
            try {
                dismiss(key)
            } catch (_: RuntimeException) {
                runCatching { Log.d(TAG, "the opened notification couldn't be cleared") }
            }
        }
        return true
    }
}
