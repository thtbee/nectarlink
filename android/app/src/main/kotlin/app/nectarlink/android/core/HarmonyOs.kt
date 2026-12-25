// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.annotation.SuppressLint
import android.content.ComponentName
import android.content.Context
import android.view.accessibility.AccessibilityManager
import app.nectarlink.android.mirror.AssistListing
import app.nectarlink.android.mirror.InputService

/**
 * Huawei's HarmonyOS (#541). Versions 4 and older are Android underneath and
 * run NectarLink as Android does. HarmonyOS 5 and later run Android apps in a
 * compatibility layer that shares the screen but doesn't run accessibility
 * services (Assist) or offer Android's Wireless debugging (Elevated), so the
 * phone says so instead of sending people to settings that can't help.
 *
 * The rules are pure functions over what the system reports, so they are
 * tested with made-up reports; the rest reads the real system.
 */
object HarmonyOs {
    /** Announced to PCs on any HarmonyOS (docs/protocol/capabilities.md). */
    const val CAP_HARMONY = CapabilityIds.OS_HARMONY

    /** Announced to PCs while the system won't run Assist. */
    const val CAP_ASSIST_BLOCKED = CapabilityIds.INPUT_ASSIST_BLOCKED

    /** Visits to the accessibility settings that leave Assist off before it counts as refused. */
    const val FAILED_VISITS_TO_BLOCK = 2

    /** What the system says about itself; blank where it says nothing. */
    data class Signals(
        /** `hw_sc.build.platform.version`: the HarmonyOS version on 2 to 4. */
        val platformVersion: String = "",
        /** `com.huawei.system.BuildEx.getOsBrand()`: "harmony" on HarmonyOS. */
        val osBrand: String = "",
        /** `const.ohos.apiversion`: the API level of HarmonyOS 5 and later. */
        val ohosApiVersion: String = "",
        /** `const.ohos.fullname`, such as "OpenHarmony-5.0.0.71". */
        val ohosFullName: String = "",
    )

    enum class Kind {
        /** Not HarmonyOS. */
        NONE,

        /** HarmonyOS 4 and older: Android underneath. */
        ANDROID_BASED,

        /** HarmonyOS 5 and later: Android apps in a compatibility layer. */
        NEXT,
    }

    /** The kind, and the version or API level the system gave ("" when it gave none). */
    data class Detected(val kind: Kind, val version: String = "")

    /**
     * Which HarmonyOS, if any. The Android-based versions report their
     * version; the newer system's own properties mark the compatibility
     * layer. A brand alone (EMUI phones are Huawei too) needs BuildEx to say
     * "harmony", and is taken as the Android-based kind, where nothing changes.
     */
    fun detect(signals: Signals): Detected {
        val platform = signals.platformVersion.trim()
        val api = signals.ohosApiVersion.trim()
        return when {
            platform.isNotEmpty() -> Detected(Kind.ANDROID_BASED, platform)
            api.isNotEmpty() || signals.ohosFullName.isNotBlank() -> Detected(Kind.NEXT, api)
            signals.osBrand.trim().equals("harmony", ignoreCase = true) -> Detected(Kind.ANDROID_BASED)
            else -> Detected(Kind.NONE)
        }
    }

    /**
     * Whether the system won't run Assist. Only on HarmonyOS, and never while
     * the service is on: when Android doesn't list NectarLink's service at
     * all, or, on HarmonyOS 5 and later, when the user came back from the
     * accessibility settings [FAILED_VISITS_TO_BLOCK] times without it
     * turning on. On HarmonyOS 4 a listed service works, so leaving it off
     * there is the user's choice and changes nothing.
     */
    fun assistBlocked(kind: Kind, serviceListed: Boolean, serviceOn: Boolean, failedVisits: Int): Boolean = when {
        kind == Kind.NONE || serviceOn -> false
        !serviceListed -> true
        else -> kind == Kind.NEXT && failedVisits >= FAILED_VISITS_TO_BLOCK
    }

    /** What the phone adds to its capabilities for PCs. */
    fun capabilities(kind: Kind, assistBlocked: Boolean): List<String> = when {
        kind == Kind.NONE -> emptyList()
        assistBlocked -> listOf(CAP_HARMONY, CAP_ASSIST_BLOCKED)
        else -> listOf(CAP_HARMONY)
    }

    /**
     * The problem report's `harmonyos` line: the version, "next container"
     * with its API level, or "not detected" on a Huawei phone where nothing
     * matched (so a report shows a miss). Null elsewhere: no line.
     */
    fun reportValue(detected: Detected, manufacturer: String): String? = when (detected.kind) {
        Kind.ANDROID_BASED -> detected.version.ifEmpty { "yes" }
        Kind.NEXT -> if (detected.version.isEmpty()) "next container" else "next container (api ${detected.version})"
        Kind.NONE -> if (manufacturer.trim().equals("huawei", ignoreCase = true)) "not detected" else null
    }

    /**
     * The failed-visit count after the app comes back to the front: reset
     * once Assist is on, one more when a visit to the settings left it off,
     * unchanged when there was no visit.
     */
    fun visitsAfterResume(failedVisits: Int, visitPending: Boolean, serviceOn: Boolean): Int = when {
        serviceOn -> 0
        visitPending -> failedVisits + 1
        else -> failedVisits
    }

    // ---- The real system ----

    @Volatile private var cached: Detected? = null

    /** This phone, read once per process. */
    fun detected(): Detected = cached ?: detect(readSignals()).also { cached = it }

    val isHarmony: Boolean get() = detected().kind != Kind.NONE

    /** HarmonyOS 5 and later, where Elevated can't be set up either. */
    val isNext: Boolean get() = detected().kind == Kind.NEXT

    /** Whether this phone's system won't run Assist right now. */
    fun assistBlocked(context: Context): Boolean {
        val kind = detected().kind
        if (kind == Kind.NONE) return false
        val serviceOn = InputService.running || InputService.enabled(context)
        return assistBlocked(kind, serviceListed(context), serviceOn, failedVisits(context))
    }

    /** What this phone adds to its capabilities for PCs. */
    fun capabilities(context: Context): List<String> {
        val kind = detected().kind
        return if (kind == Kind.NONE) emptyList() else capabilities(kind, assistBlocked(context))
    }

    /** The user is sent to the accessibility settings to turn Assist on. */
    fun noteSettingsOpened(context: Context) {
        if (!isHarmony) return
        prefs(context).edit().putBoolean(KEY_VISIT_PENDING, true).apply()
    }

    /** The app is in front again, maybe back from the accessibility settings. */
    fun noteResumed(context: Context) {
        if (!isHarmony) return
        val prefs = prefs(context)
        val pending = prefs.getBoolean(KEY_VISIT_PENDING, false)
        val before = prefs.getInt(KEY_FAILED_VISITS, 0)
        val serviceOn = InputService.running || InputService.enabled(context)
        val after = visitsAfterResume(before, pending, serviceOn)
        if (pending || after != before) {
            prefs.edit().putBoolean(KEY_VISIT_PENDING, false).putInt(KEY_FAILED_VISITS, after).apply()
        }
    }

    private fun failedVisits(context: Context): Int = prefs(context).getInt(KEY_FAILED_VISITS, 0)

    /**
     * Whether Android lists NectarLink's accessibility service; true when it
     * can't tell, as while NectarLink hides it itself because it's off (#931).
     */
    private fun serviceListed(context: Context): Boolean {
        if (AssistListing.hidden(context)) return true
        val manager = context.getSystemService(AccessibilityManager::class.java) ?: return true
        val me = ComponentName(context, InputService::class.java)
        return runCatching {
            manager.installedAccessibilityServiceList.any { info ->
                val service = info.resolveInfo?.serviceInfo
                service != null && service.packageName == me.packageName && service.name == me.className
            }
        }.getOrDefault(true)
    }

    private fun readSignals(): Signals = Signals(
        platformVersion = systemProperty("hw_sc.build.platform.version"),
        osBrand = huaweiOsBrand(),
        ohosApiVersion = systemProperty("const.ohos.apiversion"),
        ohosFullName = systemProperty("const.ohos.fullname"),
    )

    @SuppressLint("PrivateApi")
    private fun systemProperty(name: String): String = runCatching {
        Class.forName("android.os.SystemProperties").getMethod("get", String::class.java).invoke(null, name) as? String
    }.getOrNull().orEmpty()

    @SuppressLint("PrivateApi")
    private fun huaweiOsBrand(): String = runCatching {
        Class.forName("com.huawei.system.BuildEx").getMethod("getOsBrand").invoke(null) as? String
    }.getOrNull().orEmpty()

    // Not backed up: the count belongs to this phone's system.
    private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    private const val PREFS = "harmony_os"
    private const val KEY_VISIT_PENDING = "assist_visit_pending"
    private const val KEY_FAILED_VISITS = "assist_failed_visits"
}
