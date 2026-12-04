// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.mirror

import android.content.ComponentName
import android.content.Context
import android.content.pm.PackageManager
import android.database.ContentObserver
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.util.Log
import androidx.core.content.edit
import app.nectarlink.android.banking.AccessibilityServices
import app.nectarlink.android.core.HarmonyOs
import app.nectarlink.android.mirror.AssistListingDecider.Listing

/**
 * Keeps Assist's accessibility service hidden from other apps while it's off
 * (#931). Android lists every accessibility service an app declares to every
 * other app, turned on or not, and some banking apps refuse to run while an
 * app from outside the Play Store has one that can tap and read the screen.
 * So [InputService] stays disabled as a component unless it's in Android's
 * enabled accessibility services, and is enabled again just before NectarLink
 * puts it there or sends the user to Android's settings to turn it on (which
 * only show a listed service). Disabling it kills nothing: it isn't bound
 * while it's off anyway.
 *
 * The manifest still declares it enabled, so an update never takes away a
 * service the user had on; it's hidden the first time NectarLink starts, if
 * it was off.
 */
object AssistListing {
    private const val TAG = "AssistListing"
    private const val PREFS = "assist_listing"
    /** When the user last set off to turn Assist on in Android's settings (wall clock, ms). */
    private const val SETUP_AT = "setup_at"

    /** Coming back to NectarLink sooner than this after setting off isn't coming back from the settings. */
    private const val RESUME_GRACE_MS = 2_000L

    private val main = Handler(Looper.getMainLooper())
    @Volatile private var appContext: Context? = null
    private val recheck = Runnable { appContext?.let { reconcile(it) } }

    private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    private fun component(context: Context) = ComponentName(context, InputService::class.java)

    /**
     * At process start (an update and a reboot start it too): brings the
     * listing in line with what the user chose, and follows the enabled
     * services from then on, so turning Assist off in Android's settings
     * hides it again.
     */
    fun init(context: Context) {
        val app = context.applicationContext
        appContext = app
        runCatching {
            app.contentResolver.registerContentObserver(
                Settings.Secure.getUriFor(Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES),
                false,
                object : ContentObserver(main) {
                    override fun onChange(selfChange: Boolean) {
                        reconcile(app)
                    }
                },
            )
        }.onFailure { Log.w(TAG, "can't follow the enabled accessibility services", it) }
        reconcile(app)
        // A trip to the settings from before the process stopped still ends.
        scheduleRecheck(app)
    }

    /** Just before the user is sent to Android's accessibility settings to turn Assist on. */
    fun beforeSetup(context: Context) {
        val app = context.applicationContext
        appContext = app
        prefs(app).edit(commit = true) { putLong(SETUP_AT, System.currentTimeMillis()) }
        synchronized(this) { setListed(app, true) }
        scheduleRecheck(app)
    }

    /** NectarLink is in front again: back from Android's settings, whether Assist was turned on or not. */
    fun onAppResumed(context: Context) {
        val setupAt = prefs(context).getLong(SETUP_AT, 0L)
        if (setupAt != 0L && System.currentTimeMillis() - setupAt >= RESUME_GRACE_MS) {
            prefs(context).edit(commit = true) { remove(SETUP_AT) }
        }
        reconcile(context)
    }

    /**
     * Lists the service, then runs [write], which puts it in the enabled
     * services (Assist on demand, Pause for banking apps turning it back on).
     * Android only turns on a listed service. Hidden again if [write] didn't
     * leave it on.
     */
    @Synchronized
    fun <T> listedFor(context: Context, write: () -> T): T {
        setListed(context, true)
        return try {
            write()
        } finally {
            reconcile(context)
        }
    }

    /** Hides or lists the service for what the user chose now. Call after taking it out of the enabled services. */
    @Synchronized
    fun reconcile(context: Context) {
        val turnedOn = runCatching {
            AccessibilityServices.contains(
                Settings.Secure.getString(context.contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES),
                component(context).flattenToString(),
            )
        }.getOrNull()
        val setupAt = prefs(context).getLong(SETUP_AT, 0L)
        // On now: the trip to the settings is over.
        if (turnedOn == true && setupAt != 0L) prefs(context).edit(commit = true) { remove(SETUP_AT) }
        val listing = AssistListingDecider.decide(
            turnedOn = turnedOn,
            settingUp = AssistListingDecider.settingUp(setupAt, System.currentTimeMillis()),
            neverRuns = HarmonyOs.isNext,
        )
        when (listing) {
            Listing.SHOW -> setListed(context, true)
            Listing.HIDE -> setListed(context, false)
            Listing.LEAVE -> Unit
        }
    }

    /** Whether NectarLink hid the service from Android, so Android not listing it says nothing about the system. */
    fun hidden(context: Context): Boolean = runCatching {
        context.packageManager.getComponentEnabledSetting(component(context)) ==
            PackageManager.COMPONENT_ENABLED_STATE_DISABLED
    }.getOrDefault(false)

    private fun scheduleRecheck(context: Context) {
        val setupAt = prefs(context).getLong(SETUP_AT, 0L)
        main.removeCallbacks(recheck)
        if (setupAt == 0L) return
        val left = setupAt + AssistListingDecider.SETUP_WINDOW_MS - System.currentTimeMillis()
        main.postDelayed(recheck, left.coerceIn(0L, AssistListingDecider.SETUP_WINDOW_MS) + 1_000L)
    }

    private fun setListed(context: Context, listed: Boolean) {
        val packages = context.packageManager
        val me = component(context)
        runCatching {
            val now = packages.getComponentEnabledSetting(me)
            // DEFAULT is the manifest's enabled.
            val isListed = now != PackageManager.COMPONENT_ENABLED_STATE_DISABLED
            if (isListed == listed) return
            packages.setComponentEnabledSetting(
                me,
                if (listed) PackageManager.COMPONENT_ENABLED_STATE_ENABLED else PackageManager.COMPONENT_ENABLED_STATE_DISABLED,
                PackageManager.DONT_KILL_APP,
            )
            Log.i(TAG, if (listed) "Assist listed with Android" else "Assist hidden while it's off")
        }.onFailure { Log.w(TAG, "couldn't change Assist's listing", it) }
    }
}
