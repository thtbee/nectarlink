// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.banking

import android.Manifest
import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.AccessibilityServiceInfo
import android.content.ComponentName
import android.content.Context
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.os.Build
import android.view.accessibility.AccessibilityManager
import app.nectarlink.android.BuildConfig
import org.xmlpull.v1.XmlPullParser

internal data class BankingServiceChoice(val component: String, val label: String)

internal object BankingServiceChoices {
    private const val ANDROID_NAMESPACE = "http://schemas.android.com/apk/res/android"
    private val assistiveNames = listOf(
        "talkback", "screenreader", "selecttospeak", "switchaccess", "universalswitch", "braille", "voiceaccess",
    )

    fun eligible(context: Context): List<BankingServiceChoice> {
        if (!BuildConfig.BANKING_PAUSE_OTHER_ACCESSIBILITY || Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
            return emptyList()
        }
        val manager = context.getSystemService(AccessibilityManager::class.java) ?: return emptyList()
        val enabled = runCatching {
            manager.getEnabledAccessibilityServiceList(AccessibilityServiceInfo.FEEDBACK_ALL_MASK)
        }.getOrElse { return emptyList() }
        return enabled.mapNotNull { info -> runCatching { choice(context, info) }.getOrNull() }
            .distinctBy { it.component }
            .sortedBy { it.label.lowercase() }
    }

    @androidx.annotation.RequiresApi(Build.VERSION_CODES.S)
    private fun choice(context: Context, info: AccessibilityServiceInfo): BankingServiceChoice? {
        if (info.isAccessibilityTool || info.feedbackType != AccessibilityServiceInfo.FEEDBACK_VISUAL) return null
        val assistiveCapabilities = AccessibilityServiceInfo.CAPABILITY_CAN_REQUEST_FILTER_KEY_EVENTS or
            AccessibilityServiceInfo.CAPABILITY_CAN_REQUEST_TOUCH_EXPLORATION
        val assistiveFlags = AccessibilityServiceInfo.FLAG_REQUEST_FILTER_KEY_EVENTS or
            AccessibilityServiceInfo.FLAG_REQUEST_TOUCH_EXPLORATION_MODE
        if ((info.capabilities and assistiveCapabilities) != 0 || (info.flags and assistiveFlags) != 0) return null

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
        val names = listOf(component.flattenToString(), appLabel, serviceLabel)
        if (names.any { name ->
                val normalized = name.lowercase().filter(Char::isLetterOrDigit)
                assistiveNames.any { it in normalized }
            }
        ) return null
        if (!declaresNonAssistive(service, manager)) return null

        val label = if (appLabel == serviceLabel) appLabel else "$appLabel — $serviceLabel"
        return BankingServiceChoice(component.flattenToString(), label)
    }

    private fun declaresNonAssistive(service: ServiceInfo, manager: PackageManager): Boolean {
        // The runtime tool flag also returns false when the app never declared its purpose.
        val metadata = service.loadXmlMetaData(manager, AccessibilityService.SERVICE_META_DATA) ?: return false
        return metadata.use { parser ->
            var event = parser.eventType
            while (event != XmlPullParser.START_TAG && event != XmlPullParser.END_DOCUMENT) {
                event = parser.next()
            }
            event == XmlPullParser.START_TAG && parser.name == "accessibility-service" &&
                parser.getAttributeValue(ANDROID_NAMESPACE, "isAccessibilityTool") == "false" &&
                parser.getAttributeIntValue(ANDROID_NAMESPACE, "accessibilityFeedbackType", 0) ==
                AccessibilityServiceInfo.FEEDBACK_VISUAL
        }
    }
}
