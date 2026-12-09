// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.notifications

import android.app.ActivityOptions
import android.app.PendingIntent
import android.os.Build
import android.os.Bundle
import android.view.Display

/** How NectarLink presses another app's notification button for a PC. */
internal object ActionStarts {
    /**
     * Whether sending a notification button's [PendingIntent] needs activity
     * launch options. On Android 12+ (`PendingIntent.isActivity`), Broadcast
     * and Service actions (such as "Mark as read" in WhatsApp, Telegram,
     * Messages and Gmail) are sent without `ActivityOptions`.
     */
    internal fun needsActivityOptions(sdkInt: Int, isActivity: Boolean): Boolean =
        sdkInt < Build.VERSION_CODES.S || isActivity

    /** Options for sending [intent]: activity launch options only when it starts an activity. */
    fun forIntent(intent: PendingIntent, displayId: Int? = null): Bundle? {
        val isActivity = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) intent.isActivity else true
        return if (needsActivityOptions(Build.VERSION.SDK_INT, isActivity)) options(displayId) else null
    }

    /**
     * Lets the button open its app's screen, as tapping it on the phone would
     * (answering a call in WhatsApp does). Android 14+ asks the sender to say so.
     * With [displayId], an app window's own display (never the phone's
     * screen), the screen opens there instead (#879).
     */
    fun options(displayId: Int? = null): Bundle? {
        val options = ActivityOptions.makeBasic()
        val display = displayId?.takeIf { it > Display.DEFAULT_DISPLAY }
        display?.let { options.setLaunchDisplayId(it) }
        val mode = when {
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.BAKLAVA -> ActivityOptions.MODE_BACKGROUND_ACTIVITY_START_ALLOW_ALWAYS
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE -> {
                @Suppress("DEPRECATION")
                ActivityOptions.MODE_BACKGROUND_ACTIVITY_START_ALLOWED
            }
            else -> return display?.let { options.toBundle() }
        }
        return options.setPendingIntentBackgroundActivityStartMode(mode).toBundle()
    }
}
