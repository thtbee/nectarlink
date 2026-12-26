// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.banking

import android.Manifest
import android.accessibilityservice.AccessibilityServiceInfo
import android.content.ComponentName
import android.content.Context
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.os.Build
import android.view.accessibility.AccessibilityManager
import app.nectarlink.android.BuildConfig

internal data class BankingServiceChoice(val component: String, val label: String)

internal object BankingServiceChoices {
    /** Output a screen reader or braille display gives: never paused, whatever else the service says. */
    private const val ASSISTIVE_FEEDBACK = AccessibilityServiceInfo.FEEDBACK_SPOKEN or
        AccessibilityServiceInfo.FEEDBACK_AUDIBLE or AccessibilityServiceInfo.FEEDBACK_BRAILLE
    private const val ASSISTIVE_CAPABILITIES = AccessibilityServiceInfo.CAPABILITY_CAN_REQUEST_FILTER_KEY_EVENTS or
        AccessibilityServiceInfo.CAPABILITY_CAN_REQUEST_TOUCH_EXPLORATION
    private const val ASSISTIVE_FLAGS = AccessibilityServiceInfo.FLAG_REQUEST_FILTER_KEY_EVENTS or
        AccessibilityServiceInfo.FLAG_REQUEST_TOUCH_EXPLORATION_MODE
    private val assistiveNames = listOf(
        "talkback", "screenreader", "selecttospeak", "switchaccess", "universalswitch", "braille", "voiceaccess",
    )

    /** Whether this build and Android version offer the option at all. */
    val available: Boolean
        get() = BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S

    /** The services that are on now and may be paused: what a pause turns off. */
    fun eligible(context: Context): List<BankingServiceChoice> {
        if (!available || Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return emptyList()
        val manager = context.getSystemService(AccessibilityManager::class.java) ?: return emptyList()
        val enabled = runCatching {
            manager.getEnabledAccessibilityServiceList(AccessibilityServiceInfo.FEEDBACK_ALL_MASK)
        }.getOrElse { return emptyList() }
        return choices(context, enabled)
    }

    /**
     * Every installed service that may be paused, on or off right now, for the
     * picker: a service that happens to be off can still be chosen, and one
     * already chosen isn't dropped when the picker opens while it's off (#1187).
     */
    fun pickable(context: Context): List<BankingServiceChoice> {
        if (!available || Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return emptyList()
        val manager = context.getSystemService(AccessibilityManager::class.java) ?: return emptyList()
        val installed = runCatching { manager.installedAccessibilityServiceList }.getOrElse { return emptyList() }
        return choices(context, installed)
    }

    /**
     * Of the services the user picked, the ones a pause would still turn off
     * when they're on: installed, and still eligible. For the settings card,
     * which says which services it pauses.
     */
    fun chosen(context: Context, selected: Set<String>): List<BankingServiceChoice> {
        if (selected.isEmpty()) return emptyList()
        return pickable(context).filter { it.component in selected }
    }

    @androidx.annotation.RequiresApi(Build.VERSION_CODES.S)
    private fun choices(context: Context, infos: List<AccessibilityServiceInfo>): List<BankingServiceChoice> =
        infos.mapNotNull { info -> runCatching { choice(context, info) }.getOrNull() }
            .distinctBy { it.component }
            .sortedBy { it.label.lowercase() }

    /**
     * Whether what a service declares marks it as one people rely on to use
     * the phone: an accessibility tool, spoken, audible or braille feedback,
     * touch exploration (how screen readers work), or key filtering (how
     * switch access works). Anything else, such as a dictation, motion
     * sickness, call recording or automation service, may be paused.
     *
     * A service that never says whether it's a tool counts as not one, as it
     * does for Android: before #1187 only services that declared
     * `isAccessibilityTool="false"` and plain visual feedback were offered,
     * which left out nearly every app.
     */
    internal fun declaresAssistive(isAccessibilityTool: Boolean, feedbackType: Int, capabilities: Int, flags: Int): Boolean =
        isAccessibilityTool ||
            (feedbackType and ASSISTIVE_FEEDBACK) != 0 ||
            (capabilities and ASSISTIVE_CAPABILITIES) != 0 ||
            (flags and ASSISTIVE_FLAGS) != 0

    /** Whether a name reads like a screen reader, switch access or another service people rely on. */
    internal fun looksAssistive(name: String): Boolean {
        val normalized = name.lowercase().filter(Char::isLetterOrDigit)
        return assistiveNames.any { it in normalized }
    }

    @androidx.annotation.RequiresApi(Build.VERSION_CODES.S)
    private fun choice(context: Context, info: AccessibilityServiceInfo): BankingServiceChoice? {
        if (declaresAssistive(info.isAccessibilityTool, info.feedbackType, info.capabilities, info.flags)) return null

        val component = ComponentName.unflattenFromString(info.id) ?: return null
        if (component.packageName == context.packageName) return null
        val manager = context.packageManager
        @Suppress("DEPRECATION")
        val service = manager.getServiceInfo(component, PackageManager.GET_META_DATA)
        val app = service.applicationInfo ?: return null
        val systemFlags = ApplicationInfo.FLAG_SYSTEM or ApplicationInfo.FLAG_UPDATED_SYSTEM_APP
        if (service.packageName != component.packageName || service.name != component.className ||
            service.permission != Manifest.permission.BIND_ACCESSIBILITY_SERVICE || (app.flags and systemFlags) != 0
        ) return null

        val appLabel = manager.getApplicationLabel(app).toString().trim()
        val serviceLabel = service.loadLabel(manager).toString().trim()
        if (appLabel.isEmpty() || serviceLabel.isEmpty()) return null
        if (listOf(component.flattenToString(), appLabel, serviceLabel).any(::looksAssistive)) return null

        val label = if (appLabel == serviceLabel) appLabel else "$appLabel ($serviceLabel)"
        return BankingServiceChoice(component.flattenToString(), label)
    }
}
