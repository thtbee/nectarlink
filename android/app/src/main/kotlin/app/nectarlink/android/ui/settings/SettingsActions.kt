// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.settings

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.ui.platform.LocalContext
import app.nectarlink.android.calls.PhoneCalls
import app.nectarlink.android.contacts.PhoneContacts
import app.nectarlink.android.core.BackgroundAccess
import app.nectarlink.android.elevated.ShizukuElevated
import app.nectarlink.android.mirror.InputService
import app.nectarlink.android.notifications.NotificationListener
import app.nectarlink.android.photos.RecentPhotos
import app.nectarlink.android.sms.PhoneSms
import app.nectarlink.android.toggles.PhoneToggles
import app.nectarlink.android.ui.Disclosures
import app.nectarlink.android.ui.launchDisclosed

internal tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is android.content.ContextWrapper -> baseContext.findActivity()
    else -> null
}

internal fun openAppInfoSettings(context: Context) {
    runCatching {
        context.startActivity(
            Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null))
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }
}

/** Shizuku's app, where it's started and where NectarLink is allowed. */
internal fun openShizuku(context: Context) {
    context.packageManager.getLaunchIntentForPackage(ShizukuElevated.PACKAGE)
        ?.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        ?.let { runCatching { context.startActivity(it) } }
}

internal fun openDeveloperOptionsSettings(context: Context) {
    val devIntent = Intent(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    if (runCatching { context.startActivity(devIntent) }.isFailure) {
        runCatching {
            context.startActivity(Intent(Settings.ACTION_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        }
    }
}

internal fun openOverlaySettings(context: Context) {
    runCatching {
        context.startActivity(
            Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:${context.packageName}"))
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }
}

/**
 * The ways Settings asks Android for something, each opening Android's own screen (or its
 * prompt) so a permission row and the card at the top can never disagree. The Play build's
 * disclosures come first where it needs them.
 */
@Stable
internal class PermissionRequests(
    private val context: Context,
    private val askRuntime: (Array<String>) -> Unit,
) {
    fun notificationAccess() = Disclosures.before(context, Disclosures.Kind.Notifications) {
        runCatching { context.startActivity(NotificationListener.settingsIntent(context)) }
    }

    fun background() {
        runCatching { context.startActivity(BackgroundAccess.requestIntent(context)) }
    }

    fun assist() = Disclosures.before(context, Disclosures.Kind.Control) { InputService.openSettings(context) }

    fun dnd() {
        runCatching { context.startActivity(PhoneToggles.dndSettingsIntent()) }
    }

    fun brightness() {
        runCatching { context.startActivity(PhoneToggles.writeSettingsIntent(context)) }
    }

    fun sms() = askRuntime(PhoneSms.permissions)
    fun calls() = askRuntime(PhoneCalls.permissions)
    fun contacts() = askRuntime(PhoneContacts.permissions)
    fun photos() = askRuntime(RecentPhotos.permissions)
    fun appInfo() = openAppInfoSettings(context)

    /** The card's button for [item]; Elevated's own steps live on its row. */
    fun fix(item: NeedsYou, openRow: (SettingsLink) -> Unit) = when (item) {
        NeedsYou.NOTIFICATIONS -> notificationAccess()
        NeedsYou.BACKGROUND -> background()
        NeedsYou.SMS -> sms()
        NeedsYou.CALLS -> calls()
        NeedsYou.CONTACTS -> contacts()
        NeedsYou.PHOTOS -> photos()
        NeedsYou.ELEVATED_STOPPED ->
            openRow(SettingsLink(SettingsPage.Section(SettingsSection.POWER), SettingRow.POWER_ELEVATED.key))
    }
}

/**
 * [PermissionRequests] for this screen. A prompt Android won't show again (every answer
 * no) opens the app's own page in Android's settings instead.
 */
@Composable
internal fun rememberPermissionRequests(onAccessChanged: () -> Unit): PermissionRequests {
    val context = LocalContext.current
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { grants ->
        onAccessChanged()
        if (grants.isNotEmpty() && grants.values.none { it }) openAppInfoSettings(context)
    }
    return androidx.compose.runtime.remember(context, launcher) {
        PermissionRequests(context) { permissions -> launcher.launchDisclosed(context, permissions) }
    }
}
