// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android

import android.app.Activity
import android.app.Application
import android.os.Bundle
import app.nectarlink.android.clipboard.SendActivity
import app.nectarlink.android.ui.MainActivity
import app.nectarlink.android.widget.WidgetSetupActivity

/**
 * Starts NectarLink again after Quit whenever the user opens it, however they
 * get there: the launcher, an app shortcut, a pairing link, a notification,
 * Recents, the share sheet, or a widget's settings.
 *
 * It runs as the activity is created, so the app is running again before the
 * activity reads its state, and again as it starts, for a return from Recents.
 * Activities that only the PC opens, and the banking shortcut, don't count:
 * they aren't the user asking for NectarLink.
 */
internal class ResumeOnOpen(private val resume: () -> Unit) : Application.ActivityLifecycleCallbacks {
    /** Resumes when [activity] is one the user opens to use NectarLink. */
    fun onOpened(activity: Class<*>) {
        if (activity in USER_OPENED) resume()
    }

    override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) = onOpened(activity.javaClass)

    override fun onActivityStarted(activity: Activity) = onOpened(activity.javaClass)

    override fun onActivityResumed(activity: Activity) {}

    override fun onActivityPaused(activity: Activity) {}

    override fun onActivityStopped(activity: Activity) {}

    override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) {}

    override fun onActivityDestroyed(activity: Activity) {}

    companion object {
        val USER_OPENED: Set<Class<out Activity>> = setOf(MainActivity::class.java, SendActivity::class.java, WidgetSetupActivity::class.java)
    }
}
