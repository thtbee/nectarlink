// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.calls.PhoneCalls
import app.nectarlink.android.contacts.PhoneContacts
import app.nectarlink.android.core.BackgroundAccess
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.mirror.InputService
import app.nectarlink.android.notifications.NotificationListener
import app.nectarlink.android.photos.RecentPhotos
import androidx.compose.ui.draw.clip
import app.nectarlink.android.sms.PhoneSms
import app.nectarlink.android.ui.Disclosures
import app.nectarlink.android.ui.rememberNotificationRequest
import app.nectarlink.android.ui.launchDisclosed
import app.nectarlink.android.ui.theme.LocalGlassTheme
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.hiveAmoledEdge
import app.nectarlink.android.ui.theme.liquidGlassCard
import android.content.Intent
import kotlinx.coroutines.launch

internal fun openAppDetailsSettings(context: android.content.Context) {
    runCatching {
        context.startActivity(
            Intent(
                android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                Uri.fromParts("package", context.packageName, null),
            ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }
}

internal fun openDeveloperOptions(context: android.content.Context) {
    val devIntent = Intent(android.provider.Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    if (runCatching { context.startActivity(devIntent) }.isFailure) {
        runCatching {
            context.startActivity(
                Intent(android.provider.Settings.ACTION_SETTINGS)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
        }
    }
}

@Composable
internal fun PermissionsSetupCard(
    state: CoreState,
    missingCount: Int,
    onAccessChanged: () -> Unit,
    appsShared: Boolean = true,
    /** Hides the card until something new needs setting up ([HomeSetupPrompt]). */
    onHide: () -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val requestNotifications = rememberNotificationRequest {
        scope.launch {
            Disclosures.startingElevated(context)
            app.nectarlink.android.elevated.PairingNotification.show(context)
            if (!app.nectarlink.android.elevated.Elevated.start()) openDeveloperOptions(context)
        }
    }
    val isGlass = LocalGlassTheme.current
    var expanded by remember { mutableStateOf(false) }
    val hideLabel = stringResource(R.string.permissions_setup_hide)
    val reducedMotion = LocalReducedMotion.current
    val chevronRotation by animateFloatAsState(
        targetValue = if (expanded) 180f else 0f,
        animationSpec = tween(durationMillis = if (reducedMotion) 0 else 200),
        label = "PermissionsChevron",
    )

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .liquidGlassCard(
                cornerRadius = 28.dp,
                isGlass = isGlass,
                baseColor = MaterialTheme.colorScheme.surfaceContainer,
                outlineColor = if (isGlass) MaterialTheme.colorScheme.outlineVariant else hiveAmoledEdge(),
            )
            // Same insets as Home's cards, so titles and right edges line up.
            .padding(horizontal = 18.dp, vertical = 14.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(
                modifier = Modifier
                    .weight(1f)
                    .clip(RoundedCornerShape(10.dp))
                    .clickable(role = Role.Button) { expanded = !expanded }
                    .semantics {
                        customActions = listOf(
                            CustomAccessibilityAction(hideLabel) {
                                onHide()
                                true
                            },
                        )
                    },
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
                    Text(
                        text = stringResource(R.string.permissions_setup_title, missingCount),
                        style = MaterialTheme.typography.titleMedium,
                    )
                    Spacer(Modifier.height(4.dp))
                    Text(
                        text = stringResource(R.string.permissions_setup_subtitle),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Icon(
                    painter = painterResource(NectarIcons.ExpandMore),
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier
                        .size(NectarIconSize.Xs)
                        .graphicsLayer { rotationZ = chevronRotation },
                )
            }
            // The cross sits where the other cards' chevrons do: on the card's inset edge.
            IconButton(
                onClick = onHide,
                modifier = Modifier
                    .padding(start = 4.dp)
                    .offset(x = 8.dp)
                    .size(32.dp),
            ) {
                Icon(
                    painter = painterResource(NectarIcons.Close),
                    contentDescription = hideLabel,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.size(NectarIconSize.Xs),
                )
            }
        }
        AnimatedVisibility(
            visible = expanded,
            enter = expandVertically(tween(if (reducedMotion) 0 else 220)) + fadeIn(tween(if (reducedMotion) 0 else 180)),
            exit = shrinkVertically(tween(if (reducedMotion) 0 else 180)) + fadeOut(tween(if (reducedMotion) 0 else 140)),
        ) {
            val smsLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { grants ->
                onAccessChanged()
                if (grants.isNotEmpty() && grants.values.none { it }) openAppDetailsSettings(context)
            }
            val callsLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { grants ->
                onAccessChanged()
                if (grants.isNotEmpty() && grants.values.none { it }) openAppDetailsSettings(context)
            }
            val contactsLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { grants ->
                onAccessChanged()
                if (grants.isNotEmpty() && grants.values.none { it }) openAppDetailsSettings(context)
            }
            val photosLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { grants ->
                onAccessChanged()
                if (grants.isNotEmpty() && grants.values.none { it }) openAppDetailsSettings(context)
            }
            Column(
                modifier = Modifier.fillMaxWidth().padding(top = 16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                if (!state.backgroundUnrestricted) {
                    val oemGuide = BackgroundAccess.oemGuideResId()?.let { stringResource(it) }
                    SetupCard(
                        title = stringResource(R.string.background_title),
                        text = stringResource(R.string.background_text),
                        guide = oemGuide,
                        secondaryLabel = stringResource(R.string.battery_open_oem_settings),
                        onSecondary = { BackgroundAccess.openOemSettings(context) },
                    ) {
                        runCatching { context.startActivity(BackgroundAccess.requestIntent(context)) }
                    }
                }
                if (!state.notificationAccess) {
                    SetupCard(
                        stringResource(R.string.notifications_title),
                        stringResource(R.string.notifications_off),
                    ) {
                        Disclosures.before(context, Disclosures.Kind.Notifications) { runCatching { context.startActivity(NotificationListener.settingsIntent(context)) } }
                    }
                }
                if (!state.hasElevatedCapability(app.nectarlink.services.client.NectarlinkServiceContract.CAP_CLIPBOARD_SYNC)) {
                    SetupCard(
                        title = stringResource(R.string.home_background_clipboard_title),
                        text = stringResource(R.string.home_background_clipboard_body),
                        secondaryLabel = stringResource(R.string.elevated_open_developer),
                        onSecondary = {
                            Disclosures.before(context, Disclosures.Kind.Elevated) { openDeveloperOptions(context) }
                        },
                    ) {
                        Disclosures.before(context, Disclosures.Kind.Elevated) {
                            requestNotifications()
                        }
                    }
                }
                if (!state.inputAccess && !state.assistBlocked &&
                    !state.hasElevatedCapability(app.nectarlink.services.client.NectarlinkServiceContract.CAP_INPUT_INJECTION)
                ) {
                    SetupCard(
                        stringResource(R.string.control_title),
                        stringResource(R.string.control_off),
                    ) {
                        Disclosures.before(context, Disclosures.Kind.Control) { InputService.openSettings(context) }
                    }
                }
                if (!state.smsAccess) {
                    SetupCard(
                        stringResource(R.string.sms_title),
                        stringResource(R.string.sms_off),
                    ) { smsLauncher.launchDisclosed(context, PhoneSms.permissions) }
                }
                if (!state.callAccess) {
                    SetupCard(
                        stringResource(R.string.calls_title),
                        stringResource(R.string.calls_off),
                    ) { callsLauncher.launchDisclosed(context, PhoneCalls.permissions) }
                }
                if (!state.contactsAccess) {
                    SetupCard(
                        stringResource(R.string.contacts_title),
                        stringResource(R.string.contacts_off),
                    ) { contactsLauncher.launchDisclosed(context, PhoneContacts.permissions) }
                }
                if (!state.photoAccess) {
                    SetupCard(
                        stringResource(R.string.photos_title),
                        stringResource(R.string.photos_off),
                    ) { photosLauncher.launchDisclosed(context, RecentPhotos.permissions) }
                }
                // Google Play build: the installed apps list goes to PCs once allowed.
                if (!appsShared) {
                    SetupCard(
                        stringResource(R.string.disclosure_apps_title),
                        stringResource(R.string.apps_share_off),
                    ) { Disclosures.shareApps(context) { onAccessChanged() } }
                }
            }
        }
    }
}

/** Something the phone needs before mirroring works, with the button that fixes it. */
@Composable
internal fun SetupCard(
    title: String,
    text: String,
    guide: String? = null,
    buttonLabel: String = stringResource(R.string.action_allow),
    secondaryLabel: String? = null,
    onSecondary: (() -> Unit)? = null,
    onAllow: () -> Unit,
) {
    Surface(shape = MaterialTheme.shapes.extraLarge, color = MaterialTheme.colorScheme.secondaryContainer) {
        Column(Modifier.fillMaxWidth().padding(20.dp)) {
            Text(title, style = MaterialTheme.typography.titleMedium, color = MaterialTheme.colorScheme.onSecondaryContainer)
            Spacer(Modifier.height(4.dp))
            Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSecondaryContainer)
            if (!guide.isNullOrBlank()) {
                Spacer(Modifier.height(8.dp))
                Text(
                    guide,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSecondaryContainer,
                )
            }
            Spacer(Modifier.height(12.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = onAllow) { Text(buttonLabel) }
                if (secondaryLabel != null && onSecondary != null) {
                    OutlinedButton(onClick = onSecondary) { Text(secondaryLabel) }
                }
            }
        }
    }
}
