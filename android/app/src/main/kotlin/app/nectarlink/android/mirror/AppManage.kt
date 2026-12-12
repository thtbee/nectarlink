// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.mirror

import android.accounts.AccountManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import android.provider.Telephony
import android.telecom.TelecomManager
import android.util.Log
import androidx.core.content.edit
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.core.AppManageResult
import app.nectarlink.services.client.NectarlinkServiceContract
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Looking after this phone's apps from a PC (#762): App info, Force stop,
 * Clear storage, Turn off and Turn on, Remove (keeping the data or not) and
 * Restore, run by the Elevated helper, and the list of every app for System
 * apps on the PC.
 *
 * All but App info and Force stop also need Manage apps from this PC, off
 * for every PC until the user turns it on. Some apps are never stopped,
 * cleared, turned off or removed ([NectarlinkServiceContract.isProtectedApp],
 * and the phone's home screen, keyboard, texts and phone apps as they are
 * right now).
 *
 * Package names never go in logs: which apps a phone has is the user's business.
 */
object AppManage {
    private const val TAG = "AppManage"
    private const val PREFS = "app_manage"
    private const val KEY = "pcs"
    /** How long an app turned off or on gets to show its new state to NectarLink. */
    private const val SETTLE_MS = 2_000L
    private const val SETTLE_POLL_MS = 100L

    @Volatile private var loaded = false
    private val _pcs = MutableStateFlow(emptySet<String>())

    /** The PCs that may clear, turn off and turn on this phone's apps. */
    fun pcs(context: Context): StateFlow<Set<String>> {
        load(context)
        return _pcs.asStateFlow()
    }

    fun isOn(context: Context, pcId: String): Boolean = pcId in pcs(context).value

    @Synchronized
    fun set(context: Context, pcId: String, on: Boolean) {
        load(context)
        val next = if (on) _pcs.value + pcId else _pcs.value - pcId
        prefs(context).edit { putStringSet(KEY, next) }
        _pcs.value = next
    }

    @Synchronized
    private fun load(context: Context) {
        if (loaded) return
        _pcs.value = prefs(context).getStringSet(KEY, emptySet()).orEmpty().toSet()
        loaded = true
    }

    private fun prefs(context: Context) =
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /**
     * What the phone answers before running anything, or null to go ahead:
     * an action it doesn't know, not a package, a protected app (App info
     * opens for any), or the switch off for an action that needs it.
     */
    internal fun refusal(
        action: String,
        pkg: String,
        switchOn: Boolean,
        protectedNow: Set<String>,
    ): AppManageResult? = when {
        action !in NectarlinkServiceContract.APP_ACTIONS -> AppManageResult.UNSUPPORTED
        !NectarlinkServiceContract.isValidPackageName(pkg) -> AppManageResult.FAILED
        !NectarlinkServiceContract.appActionAllowsProtected(action) &&
            NectarlinkServiceContract.isProtectedApp(pkg, protectedNow) -> AppManageResult.PROTECTED
        NectarlinkServiceContract.appActionNeedsSwitch(action) && !switchOn -> AppManageResult.SWITCH_OFF
        else -> null
    }

    fun canUninstall(context: Context, pkg: String, protectedApps: Set<String> = protectedNow(context)): Boolean {
        if (!NectarlinkServiceContract.isAllowedUninstallPackage(pkg, context.packageName) || pkg in protectedApps) return false
        return runCatching { AccountManager.get(context).authenticatorTypes.none { it.packageName == pkg } }.getOrDefault(true)
    }

    /** Does [action] to [pkg] for [pcId] and checks it's done. Blocks: the core calls it off its threads. */
    fun run(context: Context, pcId: String, pkg: String, action: String): AppManageResult {
        if (!Elevated.supportsAppManage) return AppManageResult.UNSUPPORTED
        val protectedNow = protectedNow(context)
        refusal(action, pkg, isOn(context, pcId), protectedNow)?.let { return it }
        if ((action == NectarlinkServiceContract.APP_REMOVE || action == NectarlinkServiceContract.APP_REMOVE_KEEP_DATA) &&
            !canUninstall(context, pkg, protectedNow)
        ) return AppManageResult.PROTECTED
        val result = when (Elevated.manageApp(action, pkg)) {
            Elevated.ManageReply.DONE -> if (settled(context, pkg, action)) AppManageResult.DONE else AppManageResult.FAILED
            Elevated.ManageReply.REFUSED -> AppManageResult.PROTECTED
            Elevated.ManageReply.UNAVAILABLE -> AppManageResult.UNSUPPORTED
            Elevated.ManageReply.FAILED -> AppManageResult.FAILED
        }
        Log.i(TAG, "a PC's $action: $result")
        return result
    }

    /**
     * Every app of the phone's main user for a PC's System apps, as the
     * Elevated helper lists them: NectarLink itself left out, as the usual
     * list leaves it. Empty when the helper can't list them.
     */
    fun allApps(context: Context): List<app.nectarlink.core.PhoneApp> {
        if (!Elevated.supportsAppManage) return emptyList()
        val listed = Elevated.listAllApps() ?: return emptyList()
        return listed
            .filter { it.pkg != context.packageName }
            .map {
                app.nectarlink.core.PhoneApp(
                    pkg = it.pkg,
                    label = it.label.ifEmpty { it.pkg },
                    icon = null,
                    userId = null,
                    profileKind = null,
                    off = it.off,
                    system = it.system,
                    removed = it.removed,
                    noLauncher = it.noLauncher,
                )
            }
    }

    /**
     * Whether NectarLink sees the app in the state [action] left it in: off
     * or on. Other actions leave nothing to see (the helper checked them), and
     * an app NectarLink can't see goes by the helper's word.
     */
    private fun settled(context: Context, pkg: String, action: String): Boolean {
        val wanted: (Int) -> Boolean = when (action) {
            NectarlinkServiceContract.APP_OFF -> { state -> state == PackageManager.COMPONENT_ENABLED_STATE_DISABLED_USER || state == PackageManager.COMPONENT_ENABLED_STATE_DISABLED }
            NectarlinkServiceContract.APP_ON -> { state -> state == PackageManager.COMPONENT_ENABLED_STATE_ENABLED || state == PackageManager.COMPONENT_ENABLED_STATE_DEFAULT }
            else -> return true
        }
        val until = SystemClock.elapsedRealtime() + SETTLE_MS
        while (true) {
            val state = runCatching { context.packageManager.getApplicationEnabledSetting(pkg) }.getOrNull() ?: return true
            if (wanted(state)) return true
            if (SystemClock.elapsedRealtime() >= until) return false
            Thread.sleep(SETTLE_POLL_MS)
        }
    }

    /**
     * The apps the phone can't do without right now, read when a PC asks: its
     * home screen, keyboard, texts and phone apps, and the installer a PC's
     * .apk opens in. Each is read on its own, so one Android refusing one
     * still protects the others.
     */
    fun protectedNow(context: Context): Set<String> {
        val manager = context.packageManager
        val found = HashSet<String>()
        // The home screen, or every one there is when none is chosen yet.
        runCatching {
            val home = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME)
            val chosen = resolve(manager, home)
            if (chosen != null && chosen != "android") {
                found += chosen
            } else {
                found += queryActivities(manager, home)
            }
        }
        runCatching {
            Settings.Secure.getString(context.contentResolver, Settings.Secure.DEFAULT_INPUT_METHOD)
                ?.let(ComponentName::unflattenFromString)
                ?.packageName
                ?.let(found::add)
        }
        runCatching { Telephony.Sms.getDefaultSmsPackage(context)?.let(found::add) }
        runCatching { context.getSystemService(TelecomManager::class.java)?.defaultDialerPackage?.let(found::add) }
        runCatching {
            val apk = Intent(Intent.ACTION_VIEW)
                .setDataAndType(Uri.parse("content://app.nectarlink/app.apk"), APK_TYPE)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            resolve(manager, apk)?.takeIf { it != "android" }?.let(found::add)
        }
        return found
    }

    private const val APK_TYPE = "application/vnd.android.package-archive"

    private fun resolve(manager: PackageManager, intent: Intent): String? =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            manager.resolveActivity(intent, PackageManager.ResolveInfoFlags.of(PackageManager.MATCH_DEFAULT_ONLY.toLong()))
        } else {
            @Suppress("DEPRECATION")
            manager.resolveActivity(intent, PackageManager.MATCH_DEFAULT_ONLY)
        }?.activityInfo?.packageName

    private fun queryActivities(manager: PackageManager, intent: Intent): List<String> =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            manager.queryIntentActivities(intent, PackageManager.ResolveInfoFlags.of(0))
        } else {
            @Suppress("DEPRECATION")
            manager.queryIntentActivities(intent, 0)
        }.mapNotNull { it.activityInfo?.packageName }
}
