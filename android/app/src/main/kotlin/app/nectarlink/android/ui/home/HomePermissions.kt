// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.semantics.collapse
import androidx.compose.ui.semantics.expand
import androidx.compose.ui.semantics.heading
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
import app.nectarlink.android.mirror.InputService
import app.nectarlink.android.notifications.NotificationListener
import app.nectarlink.android.photos.RecentPhotos
import androidx.compose.ui.draw.clip
import app.nectarlink.android.sms.PhoneSms
import app.nectarlink.android.ui.Disclosures
import app.nectarlink.android.ui.rememberNotificationRequest
import app.nectarlink.android.ui.askFromCard
import app.nectarlink.android.ui.theme.LocalGlassTheme
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.Motion
import app.nectarlink.android.ui.theme.hiveAmoledEdge
import app.nectarlink.android.ui.theme.liquidGlassCard
import android.content.Intent
import kotlinx.coroutines.launch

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

/**
 * What isn't allowed yet: what the phone needs first, what some features use under it. The title
 * counts only the first ([HomeSetupPrompt.needed]), as Settings does.
 */
@Composable
internal fun PermissionsSetupCard(
    access: HomeAccessSlice,
    /** Everything that's off, as [HomeSetupPrompt.missing] names it. */
    missing: Set<String>,
    needed: Set<String>,
    onAccessChanged: () -> Unit,
    /** Hides the card until something new is needed ([HomeSetupPrompt]). */
    onHide: () -> Unit,
) {
    var expanded by rememberSaveable { mutableStateOf(false) }
    val hideLabel = stringResource(R.string.permissions_setup_hide)
    val title = if (needed.isEmpty()) {
        stringResource(R.string.permissions_setup_optional_title)
    } else {
        stringResource(R.string.permissions_setup_title, needed.size)
    }
    val chevron = animateFloatAsState(
        targetValue = if (expanded) 180f else 0f,
        animationSpec = Motion.orSnap(LocalReducedMotion.current, Motion.standard()),
        label = "permissions_chevron",
    )
    val isGlass = LocalGlassTheme.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .liquidGlassCard(
                cornerRadius = HOME_CARD_RADIUS,
                isGlass = isGlass,
                baseColor = MaterialTheme.colorScheme.surfaceContainer,
                outlineColor = if (isGlass) MaterialTheme.colorScheme.outlineVariant else hiveAmoledEdge(),
            )
            // Same insets as Home's cards, so titles and right edges line up.
            .padding(horizontal = 18.dp, vertical = 14.dp),
    ) {
        Row(modifier = Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Row(
                modifier = Modifier
                    .weight(1f)
                    .clip(RoundedCornerShape(10.dp))
                    .clickable(role = Role.Button) { expanded = !expanded }
                    .semantics {
                        if (expanded) collapse { expanded = false; true } else expand { expanded = true; true }
                        customActions = listOf(CustomAccessibilityAction(hideLabel) { onHide(); true })
                    },
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
                    Text(title, style = MaterialTheme.typography.titleMedium)
                    Spacer(Modifier.height(4.dp))
                    Text(
                        stringResource(R.string.permissions_setup_subtitle),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Icon(
                    painterResource(NectarIcons.ExpandMore),
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.size(NectarIconSize.Xs).graphicsLayer { rotationZ = chevron.value },
                )
            }
            // The cross sits where the other cards' chevrons do: on the card's inset edge.
            IconButton(onClick = onHide, modifier = Modifier.padding(start = 4.dp).offset(x = 8.dp).size(32.dp)) {
                Icon(
                    painterResource(NectarIcons.Close),
                    contentDescription = hideLabel,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.size(NectarIconSize.Xs),
                )
            }
        }
        AnimatedVisibility(visible = expanded, enter = foldIn(), exit = foldOut()) {
            Column(
                modifier = Modifier.fillMaxWidth().padding(top = 16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                val optional = missing - needed
                val notNow = { expanded = false }
                SetupItems(access, needed, onAccessChanged, notNow)
                if (needed.isNotEmpty() && optional.isNotEmpty()) {
                    Text(
                        stringResource(R.string.permissions_setup_optional),
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.semantics { heading() },
                    )
                }
                SetupItems(access, optional, onAccessChanged, notNow)
            }
        }
    }
}

/** A card for each of [items], the ones the phone needs most first. */
@Composable
private fun SetupItems(
    access: HomeAccessSlice,
    items: Set<String>,
    onAccessChanged: () -> Unit,
    /** Declines a card that says what it shares: the list closes, to open again any time. */
    onNotNow: () -> Unit,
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
    if (HomeSetupPrompt.NOTIFICATIONS in items) {
        DataCard(Disclosures.Kind.Notifications, stringResource(R.string.notifications_title), stringResource(R.string.notifications_off), onNotNow) {
            Disclosures.acceptOnCard(context, Disclosures.Kind.Notifications) {
                runCatching { context.startActivity(NotificationListener.settingsIntent(context)) }
            }
        }
    }
    if (HomeSetupPrompt.BACKGROUND in items) {
        SetupCard(
            title = stringResource(R.string.background_title),
            text = stringResource(R.string.background_text),
            guide = BackgroundAccess.oemGuideResId()?.let { stringResource(it) },
            secondaryLabel = stringResource(R.string.battery_open_oem_settings),
            onSecondary = { BackgroundAccess.openOemSettings(context) },
        ) {
            runCatching { context.startActivity(BackgroundAccess.requestIntent(context)) }
        }
    }
    if (HomeSetupPrompt.CLOSED in items) {
        SetupCard(
            title = stringResource(R.string.closed_often_title),
            text = stringResource(R.string.closed_often_text),
            guide = BackgroundAccess.oemGuideResId()?.let { stringResource(it) },
            buttonLabel = stringResource(R.string.battery_open_oem_settings),
        ) {
            if (BackgroundAccess.openOemSettings(context)) {
                app.nectarlink.android.diag.Crashes.forgetClosings(context)
                onAccessChanged()
            }
        }
    }
    // Google Play build: the installed apps list goes to PCs once allowed.
    if (HomeSetupPrompt.APPS in items) {
        DataCard(Disclosures.Kind.Apps, stringResource(R.string.disclosure_apps_title), stringResource(R.string.apps_share_off), onNotNow) {
            Disclosures.acceptOnCard(context, Disclosures.Kind.Apps, onAccessChanged)
        }
    }
    if (HomeSetupPrompt.CLIPBOARD in items) {
        SetupCard(
            title = stringResource(R.string.home_background_clipboard_title),
            text = stringResource(R.string.home_background_clipboard_body),
            secondaryLabel = stringResource(R.string.elevated_open_developer),
            onSecondary = { Disclosures.before(context, Disclosures.Kind.Elevated) { openDeveloperOptions(context) } },
        ) {
            Disclosures.before(context, Disclosures.Kind.Elevated) { requestNotifications() }
        }
    }
    if (HomeSetupPrompt.CONTROL in items) {
        SetupCard(stringResource(R.string.control_title), stringResource(R.string.control_off)) {
            Disclosures.before(context, Disclosures.Kind.Control) { InputService.openSettings(context) }
        }
    }
    if (HomeSetupPrompt.SMS in items) {
        DataCard(Disclosures.Kind.Messages, stringResource(R.string.sms_title), stringResource(R.string.sms_off), onNotNow) {
            askFromCard(context, Disclosures.Kind.Messages, PhoneSms.permissions)
        }
    }
    if (HomeSetupPrompt.CALLS in items) {
        DataCard(Disclosures.Kind.Calls, stringResource(R.string.calls_title), stringResource(R.string.calls_off), onNotNow) {
            askFromCard(context, Disclosures.Kind.Calls, PhoneCalls.permissions)
        }
    }
    if (HomeSetupPrompt.CONTACTS in items) {
        DataCard(Disclosures.Kind.Contacts, stringResource(R.string.contacts_title), stringResource(R.string.contacts_off), onNotNow) {
            askFromCard(context, Disclosures.Kind.Contacts, PhoneContacts.permissions)
        }
    }
    if (HomeSetupPrompt.PHOTOS in items) {
        DataCard(Disclosures.Kind.Photos, stringResource(R.string.photos_title), stringResource(R.string.photos_off), onNotNow) {
            askFromCard(context, Disclosures.Kind.Photos, RecentPhotos.permissions)
        }
    }
}

/**
 * A [SetupCard] for data that goes to PCs. Where the card has to say so itself
 * ([Disclosures.onCard]) it carries the whole disclosure, with Accept and Not now;
 * elsewhere it says [text], with Allow.
 */
@Composable
private fun DataCard(kind: Disclosures.Kind, title: String, text: String, onNotNow: () -> Unit, onAllow: () -> Unit) {
    if (Disclosures.onCard(kind)) {
        SetupCard(
            title = stringResource(kind.title),
            text = stringResource(kind.text),
            guide = if (kind.sharedWithPcs) stringResource(R.string.disclosure_private) else null,
            buttonLabel = stringResource(R.string.action_accept),
            secondaryLabel = stringResource(R.string.action_not_now),
            onSecondary = onNotNow,
            onAllow = onAllow,
        )
    } else {
        SetupCard(title, text, onAllow = onAllow)
    }
}

/** Something the phone needs before mirroring works, with the button that fixes it. */
@OptIn(ExperimentalLayoutApi::class)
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
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = onAllow) { Text(buttonLabel) }
                if (secondaryLabel != null && onSecondary != null) {
                    OutlinedButton(onClick = onSecondary) { Text(secondaryLabel) }
                }
            }
        }
    }
}
