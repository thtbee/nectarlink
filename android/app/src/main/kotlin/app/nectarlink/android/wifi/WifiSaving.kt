// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.wifi

import android.app.Activity
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.net.wifi.WifiManager
import android.net.wifi.WifiNetworkSuggestion
import android.net.wifi.WifiSsid
import android.os.Build
import android.provider.Settings
import androidx.annotation.RequiresApi
import app.nectarlink.core.WifiNetwork
import app.nectarlink.core.WifiOutcome
import app.nectarlink.core.WifiSecurity
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.StandardCharsets

/**
 * Saving a network with Android's own window for it (Android 11 and newer), which asks the
 * user and then connects. NectarLink has no right to do it by itself, and doesn't want one.
 */
internal object WifiSaving {
    /** Android's window for [network], or null where this phone has none for it. */
    fun intent(context: Context, network: WifiNetwork): Intent? {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return null
        val suggestion = runCatching { suggestion(network) }.getOrNull() ?: return null
        val window = systemWindow(context) ?: return null
        return Intent(Settings.ACTION_WIFI_ADD_NETWORKS)
            .setComponent(window)
            .putParcelableArrayListExtra(Settings.EXTRA_WIFI_NETWORK_LIST, arrayListOf(suggestion))
    }

    /**
     * The phone's own window for it. Any app may offer to handle this action, and the password
     * goes along, so it's only ever the system's, by name.
     */
    private fun systemWindow(context: Context): ComponentName? =
        context.packageManager
            .queryIntentActivities(Intent(Settings.ACTION_WIFI_ADD_NETWORKS), PackageManager.MATCH_SYSTEM_ONLY)
            .mapNotNull { it.activityInfo }
            .firstOrNull { it.exported && it.applicationInfo.flags and ApplicationInfo.FLAG_SYSTEM != 0 }
            ?.let { ComponentName(it.packageName, it.name) }

    /** Whether this phone can join a network that's WPA3 only. */
    fun canJoin(context: Context, security: WifiSecurity): Boolean =
        security != WifiSecurity.SAE || Build.VERSION.SDK_INT < Build.VERSION_CODES.R ||
            context.getSystemService(WifiManager::class.java)?.isWpa3SaeSupported != false

    @RequiresApi(Build.VERSION_CODES.R)
    private fun suggestion(network: WifiNetwork): WifiNetworkSuggestion? {
        val builder = WifiNetworkSuggestion.Builder().setIsHiddenSsid(network.hidden)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            builder.setWifiSsid(WifiSsid.fromBytes(network.ssid))
        } else {
            // Android 11 and 12 take only a name that's text.
            builder.setSsid(text(network.ssid) ?: return null)
        }
        when (network.security) {
            WifiSecurity.PSK -> builder.setWpa2Passphrase(network.password ?: return null)
            WifiSecurity.SAE -> builder.setWpa3Passphrase(network.password ?: return null)
            WifiSecurity.OWE -> builder.setIsEnhancedOpen(true)
            WifiSecurity.OPEN -> Unit
        }
        return builder.build()
    }

    /** [ssid] as text, or null when it isn't UTF-8. */
    internal fun text(ssid: ByteArray): String? = try {
        StandardCharsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(ssid)).toString()
    } catch (_: CharacterCodingException) {
        null
    }

    /** What Android's window came back with, for the PC. */
    fun outcome(resultCode: Int, data: Intent?): WifiOutcome {
        if (resultCode != Activity.RESULT_OK) return WifiOutcome.DECLINED
        val result = data?.getIntegerArrayListExtra(Settings.EXTRA_WIFI_NETWORK_RESULT_LIST)?.firstOrNull()
        return when (result) {
            // Not every maker's window says; it was agreed to.
            null, Settings.ADD_WIFI_RESULT_SUCCESS -> WifiOutcome.SAVED
            Settings.ADD_WIFI_RESULT_ALREADY_EXISTS -> WifiOutcome.EXISTS
            else -> WifiOutcome.FAILED
        }
    }
}
