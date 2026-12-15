// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import app.nectarlink.android.R
import app.nectarlink.android.core.LocalNetwork

internal enum class StartupPrompt { Disclosure, PairingLink, DailyCount, Clipboard, Notifications }

// Screen-level prompts wait their turn without unregistering an in-flight launcher.
internal val LocalHoldPermissionPrompts = compositionLocalOf { false }

internal fun startupPrompt(
    disclosing: Boolean,
    pairingLink: Boolean,
    dailyCount: Boolean,
    clipboard: Boolean,
    notifications: Boolean,
): StartupPrompt? = when {
    disclosing -> StartupPrompt.Disclosure
    pairingLink -> StartupPrompt.PairingLink
    dailyCount -> StartupPrompt.DailyCount
    clipboard -> StartupPrompt.Clipboard
    notifications -> StartupPrompt.Notifications
    else -> null
}

/** Wait for the answer before starting discovery or the QR scanner's camera prompt. */
@Composable
internal fun askingForNetwork(onGranted: () -> Unit, hold: Boolean = LocalHoldPermissionPrompts.current): Boolean {
    val context = LocalContext.current
    var waiting by rememberSaveable { mutableStateOf(!LocalNetwork.granted(context)) }
    var launched by rememberSaveable { mutableStateOf(false) }
    val request = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        waiting = false
        if (it) onGranted()
    }
    if (waiting && !launched && !hold) {
        PrivacyChoice(R.string.local_network_title, R.string.local_network_text) {
            if (it) {
                launched = true
                request.launch(LocalNetwork.PERMISSION)
            } else waiting = false
        }
    }
    return waiting
}

/** The connection service and Wireless debugging both use a notification. */
@Composable
internal fun rememberNotificationRequest(hold: Boolean = LocalHoldPermissionPrompts.current, onContinue: () -> Unit): () -> Unit {
    val request = rememberNotificationAction<Boolean>(hold) { onContinue() }
    return { request(true) }
}

/** Save the action, not the callback that captures the old Activity and coroutine scope. */
@Composable
internal fun <T : Any> rememberNotificationAction(
    hold: Boolean = LocalHoldPermissionPrompts.current,
    onContinue: (T) -> Unit,
): (T) -> Unit {
    val context = LocalContext.current
    var pending by rememberSaveable { mutableStateOf<T?>(null) }
    var launched by rememberSaveable { mutableStateOf(false) }
    fun finish() {
        val next = pending
        pending = null
        launched = false
        next?.let(onContinue)
    }
    val request = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { finish() }
    val prefs = remember { context.getSharedPreferences("disclosures", Context.MODE_PRIVATE) }
    if (pending != null && !launched && !hold) {
        PrivacyChoice(R.string.settings_notifications, R.string.connection_notifications_text) {
            prefs.edit().putBoolean("asked_post_notifications", true).apply()
            if (it) {
                launched = true
                request.launch(Manifest.permission.POST_NOTIFICATIONS)
            } else finish()
        }
    }
    return request@{ next ->
        if (pending != null) return@request
        if (Build.VERSION.SDK_INT >= 33 &&
            context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED &&
            !prefs.getBoolean("asked_post_notifications", false)
        ) pending = next else onContinue(next)
    }
}
