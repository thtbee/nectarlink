// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.content.ComponentName
import android.content.Context
import android.content.pm.PackageManager
import android.database.ContentObserver
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import android.view.accessibility.AccessibilityManager
import androidx.core.content.edit
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.banking.AccessibilityServices
import app.nectarlink.android.core.HarmonyOs
import app.nectarlink.android.mirror.AssistListingDecider.Listing
import app.nectarlink.android.mirror.AssistListingDecider.Wait
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Keeps Assist's accessibility service hidden from other apps while it's off
 * (#931). Android lists every accessibility service an app declares to every
 * other app, turned on or not, and some banking apps refuse to run while an
 * app from outside the Play Store has one that can tap and read the screen.
 * So [InputService] stays disabled as a component unless it's in Android's
 * enabled accessibility services, and is enabled again before NectarLink puts
 * it there or sends the user to Android's settings to turn it on (which only
 * show a listed service). Disabling it kills nothing: it isn't bound while
 * it's off anyway.
 *
 * Android's accessibility manager drops a service from the enabled ones if it
 * doesn't list it yet, and it catches up with a component enabled again only
 * once the package change reaches it, a moment later. So putting the service
 * back on ([listedFor]) waits until the manager lists it, off the main thread,
 * and the caller tries again then.
 *
 * The manifest still declares it enabled, so an update never takes away a
 * service the user had on; it's hidden the first time NectarLink starts, if
 * it was off.
 *
 * The Play build never hides it: a Play install isn't from outside the Play
 * Store, and Android's settings must always show it. It only puts back the
 * manifest's state if a build from GitHub hid it before the Play one was
 * installed over it, and follows nothing.
 *
 * In the other builds the user can turn the hiding off ([setAlwaysListed]),
 * for phones where it gets in the way of turning Assist on (#892).
 */
object AssistListing {
    private const val TAG = "AssistListing"
    private const val PREFS = "assist_listing"
    /** When the user last set off to turn Assist on in Android's settings (wall clock, ms). */
    private const val SETUP_AT = "setup_at"
    /** When the user last came back to NectarLink, or left it again, with Assist still off during that trip (wall clock, ms). */
    private const val BACK_AT = "back_at"
    /** The user's switch: keep Assist in Android's list even while it's off (#892). */
    private const val ALWAYS_LISTED = "always_listed"

    /** Coming back to NectarLink sooner than this after setting off isn't coming back from the settings. */
    private const val RESUME_GRACE_MS = 2_000L

    private val main = Handler(Looper.getMainLooper())
    private val worker: Handler by lazy { Handler(HandlerThread("assist-listing").apply { start() }.looper) }
    @Volatile private var appContext: Context? = null
    private val recheck = Runnable { appContext?.let { reconcile(it) } }
    private val poll = Runnable { pollListing() }
    private val setupPoll = Runnable { pollSetupListing() }

    /** While waiting for Android to list the service: when to give up ([SystemClock.elapsedRealtime]); 0 when not waiting. */
    private var waitUntil = 0L
    /** Who tries putting the service back on again once Android lists it, by name, so asking twice runs once. */
    private val onListed = LinkedHashMap<String, () -> Unit>()
    /** While waiting to open Android's accessibility settings: when to open anyway; 0 when not waiting. */
    private var setupWaitUntil = 0L
    /** Opens Android's accessibility settings once Android lists Assist (or [setupWaitUntil] elapses). */
    private var pendingOpen: (() -> Unit)? = null

    private val _alwaysListed = MutableStateFlow(false)
    /** Whether the user keeps Assist in Android's list while it's off; never in the Play build, which always lists it. */
    val alwaysListed: StateFlow<Boolean> = _alwaysListed.asStateFlow()

    private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun isAlwaysListed(context: Context): Boolean = prefs(context).getBoolean(ALWAYS_LISTED, false)

    /**
     * The switch in Settings › Power and permissions: on, Assist
     * stays in Android's Accessibility list while it's off, so it can be
     * turned on from there at any time, and banking apps see it installed.
     */
    fun setAlwaysListed(context: Context, on: Boolean) {
        val app = context.applicationContext
        appContext = app
        prefs(app).edit { putBoolean(ALWAYS_LISTED, on) }
        _alwaysListed.value = on
        Log.i(TAG, if (on) "Assist kept listed while it's off" else "Assist hidden again while it's off")
        reconcile(app)
    }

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
        if (BuildConfig.PLAY) {
            reconcile(app)
            return
        }
        _alwaysListed.value = isAlwaysListed(app)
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
        if (BuildConfig.PLAY) {
            reconcile(app)
            return
        }
        startTrip(app)
        synchronized(this) { setListed(app, true) }
        scheduleRecheck(app)
    }

    /**
     * Lists Assist and runs [open] on the main thread once Android's
     * accessibility manager reports it as installed, or after
     * [AssistListingDecider.SETUP_WAIT_MS] so settings always opens. Without
     * waiting, Accessibility settings can open before the package change
     * reaches AccessibilityManager and omit NectarLink (#892).
     */
    fun beforeSetupThen(context: Context, open: () -> Unit) {
        val app = context.applicationContext
        beforeSetup(app)
        if (BuildConfig.PLAY || AssistListingDecider.readyToWrite(componentEnabled(app), androidLists(app))) {
            open()
            return
        }
        synchronized(this) {
            pendingOpen = open
            setupWaitUntil = SystemClock.elapsedRealtime() + AssistListingDecider.SETUP_WAIT_MS
            worker.removeCallbacks(setupPoll)
            worker.postDelayed(setupPoll, AssistListingDecider.SETUP_POLL_MS)
        }
        Log.i(TAG, "waiting for Android to list Assist before opening settings")
    }

    /**
     * NectarLink is in front again: back from Android's settings, whether
     * Assist was turned on or not. If it's still off it stays listed a short
     * while ([AssistListingDecider.RETURN_WINDOW_MS]) rather than hidden at
     * once: on Samsung the way to allow restricted settings passes through
     * App info and back, and the user may come here on the way and then go
     * straight back to Android's Accessibility list (#892).
     */
    fun onAppResumed(context: Context) {
        if (BuildConfig.PLAY) {
            reconcile(context)
            return
        }
        val now = System.currentTimeMillis()
        val setupAt = prefs(context).getLong(SETUP_AT, 0L)
        if (setupAt != 0L && now - setupAt >= RESUME_GRACE_MS) {
            prefs(context).edit(commit = true) { putLong(BACK_AT, now) }
        }
        reconcile(context)
        scheduleRecheck(context)
    }

    /**
     * NectarLink left the front. After coming back during a trip to the
     * settings, leaving again may be going back to them, so the short while
     * starts over from here.
     */
    fun onAppPaused(context: Context) {
        if (BuildConfig.PLAY) return
        val now = System.currentTimeMillis()
        val prefs = prefs(context)
        val setupAt = prefs.getLong(SETUP_AT, 0L)
        val backAt = prefs.getLong(BACK_AT, 0L)
        if (backAt == 0L || !AssistListingDecider.settingUp(setupAt, now, backAt)) return
        prefs.edit(commit = true) { putLong(BACK_AT, now) }
        scheduleRecheck(context)
    }

    /**
     * Runs [write], which puts the service in the enabled services (Assist on
     * demand, Pause for banking apps turning it back on), if Android lists it
     * now, and returns what it returned; hidden again after unless it's on.
     *
     * Otherwise lists it, writes nothing and returns null: once Android lists
     * it, [retry] runs (on a background thread, outside this lock) to try
     * again, under [key] so asking twice runs it once. If Android hasn't
     * listed it within [AssistListingDecider.LIST_WAIT_MS], [retry] doesn't
     * run and it's hidden again unless it's on.
     *
     * In the Play build it's never hidden, so [write] runs straight away.
     */
    @Synchronized
    fun <T> listedFor(context: Context, key: String, retry: () -> Unit, write: () -> T): T? {
        val app = context.applicationContext
        appContext = app
        if (BuildConfig.PLAY) {
            reconcile(app)
            return write()
        }
        if (AssistListingDecider.readyToWrite(componentEnabled(app), androidLists(app))) {
            return try {
                write()
            } finally {
                reconcile(app)
            }
        }
        setListed(app, true)
        onListed[key] = retry
        if (waitUntil == 0L) {
            waitUntil = SystemClock.elapsedRealtime() + AssistListingDecider.LIST_WAIT_MS
            worker.post(poll)
            Log.i(TAG, "waiting for Android to list Assist")
        }
        return null
    }

    /** [key] no longer wants the service back (a banking app is in front again). */
    @Synchronized
    fun cancel(context: Context, key: String) {
        if (onListed.remove(key) == null || onListed.isNotEmpty()) return
        waitUntil = 0L
        worker.removeCallbacks(poll)
        reconcile(context)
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
        val settingUp = AssistListingDecider.settingUp(setupAt, System.currentTimeMillis(), prefs(context).getLong(BACK_AT, 0L))
        // On now, or its time is up: the trip to the settings is over.
        if (setupAt != 0L && (turnedOn == true || !settingUp)) endTrip(context)
        val listing = AssistListingDecider.decide(
            turnedOn = turnedOn,
            settingUp = settingUp,
            waiting = waitUntil != 0L || setupWaitUntil != 0L,
            neverRuns = HarmonyOs.isNext,
            play = BuildConfig.PLAY,
            alwaysListed = isAlwaysListed(context),
        )
        when (listing) {
            Listing.SHOW -> setListed(context, true)
            Listing.HIDE -> setListed(context, false)
            Listing.LEAVE -> Unit
        }
    }

    /** Whether NectarLink hid the service from Android, so Android not listing it says nothing about the system. */
    fun hidden(context: Context): Boolean = !componentEnabled(context)

    /** One look while waiting (worker thread): runs the retries once Android lists the service. */
    private fun pollListing() {
        val context = appContext ?: return
        // Read outside the lock: it asks the system.
        val ready = AssistListingDecider.readyToWrite(componentEnabled(context), androidLists(context))
        val retries = synchronized(this) {
            if (waitUntil == 0L) return
            val step = AssistListingDecider.waitStep(ready, SystemClock.elapsedRealtime(), waitUntil)
            if (step == Wait.KEEP_WAITING) {
                worker.postDelayed(poll, AssistListingDecider.LIST_POLL_MS)
                return
            }
            val run = if (step == Wait.WRITE) {
                Log.i(TAG, "Android lists Assist again")
                onListed.values.toList()
            } else {
                Log.w(TAG, "Android didn't list Assist in time; it stays off")
                emptyList<() -> Unit>()
            }
            waitUntil = 0L
            onListed.clear()
            run
        }
        // Outside this lock: they take Assist on demand's and Pause's locks, which call in here holding theirs.
        retries.forEach { retry -> runCatching(retry).onFailure { Log.w(TAG, "couldn't put Assist back on", it) } }
        reconcile(context)
    }

    /** One look while waiting to open settings (worker thread): opens once Android lists Assist or time is up. */
    private fun pollSetupListing() {
        val context = appContext ?: return
        val ready = AssistListingDecider.readyToWrite(componentEnabled(context), androidLists(context))
        val open = synchronized(this) {
            val callback = pendingOpen ?: return
            val step = AssistListingDecider.waitStep(ready, SystemClock.elapsedRealtime(), setupWaitUntil)
            if (step == Wait.KEEP_WAITING) {
                worker.postDelayed(setupPoll, AssistListingDecider.SETUP_POLL_MS)
                return
            }
            if (step == Wait.WRITE) {
                Log.i(TAG, "Android lists Assist; opening accessibility settings")
            } else {
                Log.w(TAG, "Android didn't list Assist in time; opening accessibility settings anyway")
            }
            setupWaitUntil = 0L
            pendingOpen = null
            callback
        }
        startTrip(context)
        scheduleRecheck(context)
        main.post(open)
    }

    /** The user sets off (again) to turn Assist on in Android's settings. */
    private fun startTrip(context: Context) {
        prefs(context).edit(commit = true) {
            putLong(SETUP_AT, System.currentTimeMillis())
            remove(BACK_AT)
        }
    }

    private fun endTrip(context: Context) {
        prefs(context).edit(commit = true) {
            remove(SETUP_AT)
            remove(BACK_AT)
        }
    }

    /** Looks again once the trip to the settings ends, to hide it then if Assist is still off. */
    private fun scheduleRecheck(context: Context) {
        val setupAt = prefs(context).getLong(SETUP_AT, 0L)
        main.removeCallbacks(recheck)
        if (setupAt == 0L) return
        val end = AssistListingDecider.tripEnd(setupAt, prefs(context).getLong(BACK_AT, 0L))
        val left = end - System.currentTimeMillis()
        main.postDelayed(recheck, left.coerceIn(0L, AssistListingDecider.SETUP_WINDOW_MS) + 1_000L)
    }

    /** Whether the component is enabled; DEFAULT is the manifest's enabled. */
    private fun componentEnabled(context: Context): Boolean = runCatching {
        context.packageManager.getComponentEnabledSetting(component(context)) !=
            PackageManager.COMPONENT_ENABLED_STATE_DISABLED
    }.getOrDefault(true)

    /** Whether Android's accessibility manager lists the service as installed; null when it can't be asked. */
    private fun androidLists(context: Context): Boolean? = runCatching {
        val manager = context.getSystemService(AccessibilityManager::class.java) ?: return null
        val me = component(context)
        manager.installedAccessibilityServiceList.any { info ->
            val service = info.resolveInfo?.serviceInfo
            service != null && service.packageName == me.packageName && service.name == me.className
        }
    }.getOrNull()

    private fun setListed(context: Context, listed: Boolean) {
        if (BuildConfig.PLAY) return restoreManifestState(context)
        val packages = context.packageManager
        val me = component(context)
        runCatching {
            if (componentEnabled(context) == listed) return
            packages.setComponentEnabledSetting(
                me,
                if (listed) PackageManager.COMPONENT_ENABLED_STATE_ENABLED else PackageManager.COMPONENT_ENABLED_STATE_DISABLED,
                PackageManager.DONT_KILL_APP,
            )
            Log.i(TAG, if (listed) "Assist listed with Android" else "Assist hidden while it's off")
        }.onFailure { Log.w(TAG, "couldn't change Assist's listing", it) }
    }

    /**
     * The Play build's only change: a component a build from GitHub disabled
     * goes back to the manifest's state, which is enabled. Never disables it,
     * and leaves an enabled one alone, so a service that's on isn't touched.
     */
    private fun restoreManifestState(context: Context) {
        val me = component(context)
        runCatching {
            if (componentEnabled(context)) return
            context.packageManager.setComponentEnabledSetting(
                me,
                PackageManager.COMPONENT_ENABLED_STATE_DEFAULT,
                PackageManager.DONT_KILL_APP,
            )
            Log.i(TAG, "Assist listed with Android again")
        }.onFailure { Log.w(TAG, "couldn't list Assist with Android again", it) }
    }
}
