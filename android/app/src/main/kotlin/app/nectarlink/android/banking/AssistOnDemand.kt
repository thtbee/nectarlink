// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.banking

import android.content.ComponentName
import android.content.Context
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.util.Log
import androidx.core.content.edit
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.mirror.AssistListing
import app.nectarlink.android.mirror.InputService
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Assist only while a PC uses the phone (#400). Some apps (banking ones, say)
 * crash or refuse to open while any accessibility service is on. With Elevated
 * set up, NectarLink needs its accessibility service (Assist) for three things
 * only, pressing Send in chat apps, typing characters outside ASCII and hiding
 * the phone's keyboard while a PC types (#921), and only while a PC shows the
 * phone's screen, an app window, types on it, or has its mouse on it (#892).
 *
 * With this on, the service is turned on when one of those starts and off a
 * little after the last one ends, through the same secure setting Pause for
 * banking apps uses. It's only ever turned back on if this turned it off, so
 * a user who switched Assist off themselves keeps it off. Without Elevated,
 * Assist is how a PC controls the phone at all, so it stays on.
 */
object AssistOnDemand {
    private const val TAG = "AssistOnDemand"
    private const val PREFS = "assist_on_demand"
    private const val ENABLED = "enabled"
    /** Saved while the service is off because of this, to turn it back on. */
    private const val OFF_BY_US = "off_by_us"
    /** Set once the first-banking-app offer has been shown on this device (#931). */
    private const val BANKING_OFFERED = "banking_offered"
    /** True while that one-time offer card is waiting for an answer (#931). */
    private const val BANKING_OFFER_PENDING = "banking_offer_pending"

    /** Its name for [AssistListing.listedFor]'s retry. */
    private const val LISTING_KEY = "assist_on_demand"

    /** How long the service stays on after the last session ends, so switching windows doesn't flap it. */
    private const val OFF_DELAY_MS = 15_000L

    private val main = Handler(Looper.getMainLooper())
    private var streaming = false
    private val typingPcs = HashSet<String>()
    /** PCs whose mouse is on the phone (Beside this PC, #107). */
    private val pointerPcs = HashSet<String>()
    private var appContext: Context? = null

    private val _enabled = MutableStateFlow(false)
    /** Whether the user turned this on. */
    val enabled: StateFlow<Boolean> = _enabled.asStateFlow()

    private val _bankingOfferPending = MutableStateFlow(false)
    /** Whether the one-time offer after adding the first banking app is waiting for an answer. */
    val bankingOfferPending: StateFlow<Boolean> = _bankingOfferPending.asStateFlow()

    /** Whether an off is waiting on [OFF_DELAY_MS], so more calls don't keep pushing it back. */
    private var offPending = false
    private val turnOff = Runnable {
        synchronized(this) { offPending = false }
        appContext?.let { reconcile(it, now = true) }
    }

    private fun cancelOff() {
        main.removeCallbacks(turnOff)
        offPending = false
    }

    private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /** At process start: reads the setting and brings the service in line. */
    fun init(context: Context) {
        appContext = context.applicationContext
        val saved = prefs(context)
        val on = isEnabled(context)
        _enabled.value = on
        _bankingOfferPending.value = BuildConfig.BANKING_PAUSE && !on && saved.getBoolean(BANKING_OFFER_PENDING, false)
        reconcile(context)
    }

    /** The user's switch; always off in a build without it (`BuildConfig.BANKING_PAUSE`). */
    fun isEnabled(context: Context): Boolean = BuildConfig.BANKING_PAUSE && prefs(context).getBoolean(ENABLED, false)

    /** The user's switch. Turning it off gives the service back if this had turned it off. */
    @Synchronized
    fun setEnabled(context: Context, on: Boolean) {
        if (!BuildConfig.BANKING_PAUSE) return
        appContext = context.applicationContext
        prefs(context).edit(commit = true) {
            putBoolean(ENABLED, on)
            if (on) putBoolean(BANKING_OFFER_PENDING, false)
        }
        _enabled.value = on
        if (on) _bankingOfferPending.value = false
        if (!on) {
            cancelOff()
            giveBack(context)
        } else {
            // The Play build's Elevated gives itself the secure settings only for what uses
            // them, so it looks again once they're granted.
            val later = context.applicationContext
            Elevated.grantSecureSettings { reconcile(later) }
            reconcile(context)
        }
    }

    /**
     * Called after the user updates their banking Pause list (#931). Arms the
     * one-time offer when they add their first banking app, never enabling
     * Assist on demand silently.
     */
    @Synchronized
    fun onBankingAppsChanged(
        context: Context,
        hadAppsBefore: Boolean,
        hasAppsNow: Boolean,
        hideElevated: Boolean = false,
    ) {
        val saved = prefs(context)
        if (!hasAppsNow) {
            if (saved.getBoolean(BANKING_OFFER_PENDING, false)) {
                saved.edit(commit = true) { putBoolean(BANKING_OFFER_PENDING, false) }
                _bankingOfferPending.value = false
            }
            return
        }
        val shouldOffer = AssistOffer.shouldOfferOnAdd(
            hadAppsBefore = hadAppsBefore,
            hasAppsNow = hasAppsNow,
            alreadyOffered = saved.getBoolean(BANKING_OFFERED, false),
            assistOnDemandEnabled = isEnabled(context),
            elevatedSetUp = Elevated.isSetUp(),
            canChangeSettings = AssistOffer.settingsReachable(BankingPause.canChangeSettings(context), BuildConfig.PLAY),
            hideElevated = hideElevated,
        )
        if (!shouldOffer) return
        saved.edit(commit = true) {
            putBoolean(BANKING_OFFERED, true)
            putBoolean(BANKING_OFFER_PENDING, true)
        }
        _bankingOfferPending.value = true
    }

    /** User tapped Turn on on the first-banking-app offer card. */
    @Synchronized
    fun acceptBankingOffer(context: Context) {
        prefs(context).edit(commit = true) {
            putBoolean(BANKING_OFFERED, true)
            putBoolean(BANKING_OFFER_PENDING, false)
        }
        _bankingOfferPending.value = false
        setEnabled(context, true)
    }

    /** User tapped Not now on the first-banking-app offer card. */
    @Synchronized
    fun dismissBankingOffer(context: Context) {
        prefs(context).edit(commit = true) {
            putBoolean(BANKING_OFFERED, true)
            putBoolean(BANKING_OFFER_PENDING, false)
        }
        _bankingOfferPending.value = false
    }

    /** Whether the phone streams to a PC: its screen or app windows ([app.nectarlink.android.mirror.StreamPower]). */
    @Synchronized
    fun streaming(context: Context, on: Boolean) {
        if (streaming == on) return
        streaming = on
        reconcile(context)
    }

    /** Whether [pcId] types on this phone without mirroring it. */
    @Synchronized
    fun typing(context: Context, pcId: String, on: Boolean) {
        val changed = if (on) typingPcs.add(pcId) else typingPcs.remove(pcId)
        if (changed) reconcile(context)
    }

    /**
     * Whether [pcId]'s mouse is on this phone (Beside this PC): its keys type
     * on the phone's screen then, so Assist is wanted as for typing (#892).
     */
    @Synchronized
    fun pointer(context: Context, pcId: String, on: Boolean) {
        val changed = if (on) pointerPcs.add(pcId) else pointerPcs.remove(pcId)
        if (changed) reconcile(context)
    }

    /** No PC's mouse is on the phone any more (NectarLink stopped). */
    @Synchronized
    fun noPointers(context: Context) {
        if (pointerPcs.isEmpty()) return
        pointerPcs.clear()
        reconcile(context)
    }

    /**
     * Turns the service on or off for what's going on now. Off waits
     * [OFF_DELAY_MS] unless [now]. Nothing changes while paused for a banking
     * app: Pause turns the service off itself and back to how it found it.
     * With the switch off, it only gives back a service this turned off and
     * couldn't give back yet (Android not listing it again yet, #931, or
     * paused for a banking app then).
     */
    @Synchronized
    fun reconcile(context: Context, now: Boolean = false) {
        if (!BuildConfig.BANKING_PAUSE) return
        appContext = context.applicationContext
        if (!BankingPause.canChangeSettings(context)) return
        if (!isEnabled(context)) {
            if (!BankingPause.isPaused(context)) giveBack(context)
            return
        }
        val action = AssistDecider.decide(
            paused = BankingPause.isPaused(context),
            inUse = AssistDecider.inUse(streaming, typingPcs.size, pointerPcs.size),
            elevatedSetUp = Elevated.isSetUp(),
            on = isOn(context),
            offByUs = prefs(context).getBoolean(OFF_BY_US, false),
            now = now,
        )
        if (action != AssistDecider.Action.SCHEDULE_OFF) cancelOff()
        when (action) {
            AssistDecider.Action.NONE -> Unit
            AssistDecider.Action.TURN_ON -> giveBack(context)
            AssistDecider.Action.SCHEDULE_OFF -> if (!offPending) {
                offPending = true
                main.postDelayed(turnOff, OFF_DELAY_MS)
            }
            AssistDecider.Action.TURN_OFF -> runCatching {
                // Restore the soft keyboard before turning Assist off (#921).
                app.nectarlink.android.mirror.SoftKeyboardHider.onReset()
                // Saved first, so the service comes back even if the app stops right after.
                prefs(context).edit(commit = true) { putBoolean(OFF_BY_US, true) }
                takeOff(context)
                Log.i(TAG, "Assist off until a PC uses the phone")
            }.onFailure { Log.w(TAG, "couldn't turn Assist off", it) }
        }
    }

    /**
     * Turns the service back on if this turned it off. Android takes it only
     * once it lists the service again (#931): until then nothing is written,
     * [OFF_BY_US] stays, and [reconcile] runs again once it does, deciding
     * afresh (the PC may be gone by then).
     */
    private fun giveBack(context: Context) {
        if (!prefs(context).getBoolean(OFF_BY_US, false)) return
        val app = context.applicationContext
        runCatching {
            val written = AssistListing.listedFor(context, LISTING_KEY, retry = { reconcile(app) }) { write(context, true) }
            if (written == null) {
                Log.i(TAG, "Assist on for a PC once Android lists it")
                return
            }
            if (!written) {
                Log.w(TAG, "Android didn't turn Assist back on")
                return
            }
            prefs(context).edit(commit = true) { remove(OFF_BY_US) }
            Log.i(TAG, "Assist on for a PC")
        }.onFailure { Log.w(TAG, "couldn't turn Assist back on", it) }
    }

    private fun component(context: Context): String = ComponentName(context, InputService::class.java).flattenToString()

    private fun isOn(context: Context): Boolean = AccessibilityServices.contains(
        Settings.Secure.getString(context.contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES),
        component(context),
    )

    /** Takes the service out of the enabled ones, and hides it from other apps (#931). */
    private fun takeOff(context: Context) {
        write(context, false)
        AssistListing.reconcile(context)
    }

    /** Whether Android took the change. */
    private fun write(context: Context, on: Boolean): Boolean {
        val resolver = context.contentResolver
        val ours = component(context)
        val others = AccessibilityServices.without(
            Settings.Secure.getString(resolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES),
            ours,
        )
        val services = if (on) others + ours else others
        val taken = Settings.Secure.putString(
            resolver,
            Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES,
            AccessibilityServices.join(services),
        )
        return Settings.Secure.putInt(resolver, Settings.Secure.ACCESSIBILITY_ENABLED, if (services.isEmpty()) 0 else 1) && taken
    }
}
