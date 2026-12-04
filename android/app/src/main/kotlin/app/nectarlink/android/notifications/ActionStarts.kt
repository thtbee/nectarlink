// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.notifications

import android.app.ActivityOptions
import android.os.Build
import android.os.Bundle

/** How NectarLink presses another app's notification button for a PC. */
internal object ActionStarts {
    /**
     * Lets the button open its app's screen, as tapping it on the phone would
     * (answering a call in WhatsApp does). Android 14+ asks the sender to say so.
     * When [displayId] is non-negative, targets that virtual display so
     * mirrored app windows receive the deep link instead of the phone screen.
     */
    fun options(displayId: Int? = null): Bundle? {
        val opts = ActivityOptions.makeBasic()
        val targetDisplay = displayId?.takeIf { it >= 0 }
        if (targetDisplay != null) {
            opts.setLaunchDisplayId(targetDisplay)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            @Suppress("DEPRECATION")
            val mode = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.BAKLAVA) {
                ActivityOptions.MODE_BACKGROUND_ACTIVITY_START_ALLOW_ALWAYS
            } else {
                ActivityOptions.MODE_BACKGROUND_ACTIVITY_START_ALLOWED
            }
            opts.setPendingIntentBackgroundActivityStartMode(mode)
            return opts.toBundle()
        }
        return if (targetDisplay != null) opts.toBundle() else null
    }
}
