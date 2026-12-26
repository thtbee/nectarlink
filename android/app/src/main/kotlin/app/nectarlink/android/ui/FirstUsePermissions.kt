// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.core.content.edit
import app.nectarlink.android.R
import app.nectarlink.android.core.LocalNetwork

internal enum class StartupPrompt { Disclosure, PairingLink, Notifications }

// Screen-level prompts wait their turn without unregistering an in-flight launcher.
internal val LocalHoldPermissionPrompts = compositionLocalOf { false }

internal fun startupPrompt(
    disclosing: Boolean,
    pairingLink: Boolean,
    notifications: Boolean,
): StartupPrompt? = when {
    disclosing -> StartupPrompt.Disclosure
    pairingLink -> StartupPrompt.PairingLink
    notifications -> StartupPrompt.Notifications
    else -> null
}

/**
 * Asks Android for the local network, and is true until it's answered: discovery and the QR
 * scanner's camera prompt wait for that. The screen says why meanwhile ([NetworkReason]).
 */
@Composable
internal fun askingForNetwork(onGranted: () -> Unit, hold: Boolean = LocalHoldPermissionPrompts.current): Boolean {
    val context = LocalContext.current
    var waiting by rememberSaveable { mutableStateOf(!LocalNetwork.granted(context)) }
    var launched by rememberSaveable { mutableStateOf(false) }
    val request = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        waiting = false
        if (it) onGranted()
    }
    LaunchedEffect(waiting, hold) {
        if (waiting && !launched && !hold) {
            launched = true
            request.launch(LocalNetwork.PERMISSION)
        }
    }
    return waiting
}

/** [NetworkReason] as a whole screen. */
@Composable
internal fun NetworkReasonPage() = NetworkReason(Modifier.windowInsetsPadding(WindowInsets.safeDrawing).padding(24.dp))

/** Why Android asks about devices nearby, at the top of the screen, above its prompt ([askingForNetwork]). */
@Composable
internal fun NetworkReason(modifier: Modifier = Modifier) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp), modifier = modifier.fillMaxSize()) {
        Text(
            stringResource(R.string.local_network_title),
            style = MaterialTheme.typography.headlineSmall,
            modifier = Modifier.semantics { heading() },
        )
        Text(
            stringResource(R.string.local_network_text),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

private const val PREFS = "disclosures"
private const val ASKED_NOTIFICATIONS = "asked_post_notifications"

/** Android's notification prompt was shown: nothing but a tap on its own card asks again. */
internal fun noteNotificationsAsked(context: Context) =
    context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit { putBoolean(ASKED_NOTIFICATIONS, true) }

private fun notificationsAsked(context: Context): Boolean =
    context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(ASKED_NOTIFICATIONS, false)

/** The connection service and Wireless debugging both use a notification: Android asks once, then [onContinue] runs either way. */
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
    LaunchedEffect(pending != null, hold) {
        if (pending != null && !launched && !hold) {
            launched = true
            noteNotificationsAsked(context)
            request.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }
    return request@{ next ->
        if (pending != null) return@request
        if (Build.VERSION.SDK_INT >= 33 &&
            context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED &&
            !notificationsAsked(context)
        ) pending = next else onContinue(next)
    }
}
