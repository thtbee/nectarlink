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
        var configured = false
        if (displayId != null && displayId >= 0) {
            opts.setLaunchDisplayId(displayId)
            configured = true
        }
        val mode = when {
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.BAKLAVA -> ActivityOptions.MODE_BACKGROUND_ACTIVITY_START_ALLOW_ALWAYS
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE -> {
                @Suppress("DEPRECATION")
                ActivityOptions.MODE_BACKGROUND_ACTIVITY_START_ALLOWED
            }
            else -> null
        }
        if (mode != null) {
            opts.setPendingIntentBackgroundActivityStartMode(mode)
            configured = true
        }
        return if (configured) opts.toBundle() else null
    }
}
