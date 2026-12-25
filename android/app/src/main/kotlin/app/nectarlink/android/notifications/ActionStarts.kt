// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import android.app.ActivityOptions
import android.os.Build
import android.os.Bundle
import android.view.Display

/** How NectarLink presses another app's notification button for a PC. */
internal object ActionStarts {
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
