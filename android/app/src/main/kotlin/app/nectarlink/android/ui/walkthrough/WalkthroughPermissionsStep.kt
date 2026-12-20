// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.walkthrough

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.StringRes
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import app.nectarlink.android.R
import app.nectarlink.android.calls.PhoneCalls
import app.nectarlink.android.core.BackgroundAccess
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.mirror.InputService
import app.nectarlink.android.notifications.NotificationListener
import app.nectarlink.android.photos.RecentPhotos
import app.nectarlink.android.sms.PhoneSms
import app.nectarlink.android.storage.PhoneStorage
import app.nectarlink.android.ui.Disclosures
import app.nectarlink.android.ui.launchDisclosed
import app.nectarlink.services.client.NectarlinkServiceContract
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.theme.liquidGlassCard
import kotlinx.coroutines.launch

private data class WalkthroughPermissionSpec(
    val id: String,
    @StringRes val titleRes: Int,
    @StringRes val whatItDoesRes: Int,
    @StringRes val whatAndroidRequiresRes: Int,
    val optional: Boolean,
    val granted: Boolean,
    val onGrant: () -> Unit,
    /** Opens where the permission can be changed once it's granted. */
    val onManage: () -> Unit,
    /** Android may hold it back as a restricted setting for a sideloaded app. */
    val restrictable: Boolean = false,
)

@Composable
internal fun PermissionsStepContent(
    state: CoreState,
    postNotifGranted: Boolean,
    isGlass: Boolean,
    onAccessChanged: () -> Unit,
) {
    val context = LocalContext.current
    var activeCardIndex by rememberSaveable { mutableIntStateOf(0) }
    // Cards whose Grant was tapped, so restricted-settings help shows only
    // after Android has had its chance (its menu item appears only then).
    var attempted by rememberSaveable { mutableStateOf("") }
    val sideloaded = remember { BackgroundAccess.isSideloaded(context) }
    val appInfo = { runCatching { context.startActivity(BackgroundAccess.appDetailsIntent(context)) } }

    val notifRuntimeLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) {
        onAccessChanged()
        if (!NotificationListener.hasAccess(context)) {
            Disclosures.before(context, Disclosures.Kind.Notifications) { runCatching { context.startActivity(NotificationListener.settingsIntent(context)) } }
        }
    }

    val callsLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions(),
    ) {
        onAccessChanged()
    }

    val smsContactsLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions(),
    ) {
        onAccessChanged()
    }

    val photosLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions(),
    ) {
        onAccessChanged()
    }

    // The accessibility card leaves where the system won't run the service
    // (HarmonyOS 5 and later, #541): there's nothing to ask for.
    val specs = listOf(
        WalkthroughPermissionSpec(
            id = "notifications",
            titleRes = R.string.walkthrough_perm_notif_title,
            whatItDoesRes = R.string.walkthrough_perm_notif_does,
            whatAndroidRequiresRes = R.string.walkthrough_perm_notif_requires,
            optional = false,
            granted = state.notificationAccess && postNotifGranted,
            onGrant = {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
                    ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
                ) {
                    notifRuntimeLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
                } else {
                    Disclosures.before(context, Disclosures.Kind.Notifications) { runCatching { context.startActivity(NotificationListener.settingsIntent(context)) } }
                }
            },
            onManage = { Disclosures.before(context, Disclosures.Kind.Notifications) { runCatching { context.startActivity(NotificationListener.settingsIntent(context)) } } },
            restrictable = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU,
        ),
        WalkthroughPermissionSpec(
            id = "battery",
            titleRes = R.string.walkthrough_perm_battery_title,
            whatItDoesRes = R.string.walkthrough_perm_battery_does,
            whatAndroidRequiresRes = R.string.walkthrough_perm_battery_requires,
            optional = false,
            granted = state.backgroundUnrestricted,
            onGrant = {
                runCatching { context.startActivity(BackgroundAccess.requestIntent(context)) }
            },
            onManage = { appInfo() },
        ),
        WalkthroughPermissionSpec(
            id = "calls",
            titleRes = R.string.walkthrough_perm_calls_title,
            whatItDoesRes = R.string.walkthrough_perm_calls_does,
            whatAndroidRequiresRes = R.string.walkthrough_perm_calls_requires,
            optional = false,
            granted = state.callAccess,
            onGrant = {
                callsLauncher.launchDisclosed(context, PhoneCalls.permissions)
            },
            onManage = { appInfo() },
        ),
        WalkthroughPermissionSpec(
            id = "sms_contacts",
            titleRes = R.string.walkthrough_perm_sms_title,
            whatItDoesRes = R.string.walkthrough_perm_sms_does,
            whatAndroidRequiresRes = R.string.walkthrough_perm_sms_requires,
            optional = false,
            granted = state.smsAccess,
            onGrant = {
                smsContactsLauncher.launchDisclosed(context, PhoneSms.permissions)
            },
            onManage = { appInfo() },
            restrictable = Build.VERSION.SDK_INT >= Build.VERSION_CODES.VANILLA_ICE_CREAM,
        ),
        WalkthroughPermissionSpec(
            id = "photos",
            titleRes = R.string.walkthrough_perm_photos_title,
            whatItDoesRes = R.string.walkthrough_perm_photos_does,
            whatAndroidRequiresRes = R.string.walkthrough_perm_photos_requires,
            optional = false,
            granted = state.photoAccess,
            onGrant = {
                photosLauncher.launchDisclosed(context, RecentPhotos.permissions)
            },
            onManage = { appInfo() },
        ),
        WalkthroughPermissionSpec(
            id = "storage",
            titleRes = R.string.walkthrough_perm_storage_title,
            whatItDoesRes = R.string.walkthrough_perm_storage_does,
            // The Play build, and Android 10, have picked folders only, no All files access.
            whatAndroidRequiresRes = if (!PhoneStorage.offersAllFiles()) R.string.walkthrough_perm_storage_requires_play else R.string.walkthrough_perm_storage_requires,
            optional = true,
            granted = state.storageAllFilesAccess || state.storageSafFolders.isNotEmpty(),
            onGrant = {
                runCatching { context.startActivity(PhoneStorage.allFilesAccessIntent(context)) }
            },
            onManage = { runCatching { context.startActivity(PhoneStorage.allFilesAccessIntent(context)) } },
        ),
        WalkthroughPermissionSpec(
            id = "accessibility",
            titleRes = R.string.walkthrough_perm_access_title,
            whatItDoesRes = R.string.walkthrough_perm_access_does,
            whatAndroidRequiresRes = R.string.walkthrough_perm_access_requires,
            optional = true,
            granted = state.inputAccess || state.hasElevatedCapability(NectarlinkServiceContract.CAP_INPUT_INJECTION),
            onGrant = {
                Disclosures.before(context, Disclosures.Kind.Control) { InputService.openSettings(context) }
            },
            onManage = { Disclosures.before(context, Disclosures.Kind.Control) { InputService.openSettings(context) } },
            restrictable = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU,
        ),
    ).filterNot { it.id == "accessibility" && state.assistBlocked && !it.granted }

    val safeIndex = activeCardIndex.coerceIn(0, specs.lastIndex)
    val currentSpec = specs[safeIndex]
    val grantedCount = specs.count { it.granted }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = stringResource(R.string.walkthrough_permissions_title),
                style = MaterialTheme.typography.headlineSmall,
                modifier = Modifier.weight(1f).padding(end = 12.dp),
            )
            StatusPillBadge(
                label = stringResource(R.string.walkthrough_permissions_granted_badge, grantedCount, specs.size),
                active = grantedCount > 0,
            )
        }
        Text(
            text = stringResource(R.string.walkthrough_permissions_subtitle),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )

        Column(
            modifier = Modifier
                .fillMaxWidth()
                .liquidGlassCard(
                    cornerRadius = 24.dp,
                    isGlass = isGlass,
                    baseColor = MaterialTheme.colorScheme.surfaceContainer,
                    outlineColor = if (isGlass) MaterialTheme.colorScheme.outlineVariant else Color.Transparent,
                )
                .padding(18.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            // Compact horizontal row of 7 interactive permission selector pills
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                specs.forEachIndexed { idx, spec ->
                    val isSelected = idx == safeIndex
                    val statusLabel = stringResource(
                        if (spec.granted) R.string.walkthrough_perm_status_granted else R.string.walkthrough_perm_status_not_granted,
                    )
                    val dotDesc = stringResource(
                        R.string.walkthrough_perm_dot_desc,
                        stringResource(spec.titleRes),
                        statusLabel,
                    )
                    val containerColor = when {
                        isSelected -> MaterialTheme.colorScheme.primary
                        spec.granted -> MaterialTheme.colorScheme.primaryContainer
                        else -> MaterialTheme.colorScheme.surfaceContainerHighest
                    }
                    val contentColor = when {
                        isSelected -> MaterialTheme.colorScheme.onPrimary
                        spec.granted -> MaterialTheme.colorScheme.onPrimaryContainer
                        else -> MaterialTheme.colorScheme.onSurfaceVariant
                    }
                    Surface(
                        shape = CircleShape,
                        color = containerColor,
                        border = if (isSelected) {
                            BorderStroke(1.5.dp, MaterialTheme.colorScheme.primary)
                        } else {
                            null
                        },
                        modifier = Modifier
                            .weight(1f)
                            .height(32.dp)
                            .semantics { contentDescription = dotDesc }
                            .clickable(role = Role.Tab) { activeCardIndex = idx },
                    ) {
                        Box(contentAlignment = Alignment.Center) {
                            if (spec.granted) {
                                Icon(
                                    painter = painterResource(NectarIcons.Check),
                                    contentDescription = null,
                                    tint = contentColor,
                                    modifier = Modifier.size(NectarIconSize.Xs),
                                )
                            } else {
                                Text(
                                    text = stringResource(R.string.walkthrough_perm_pill_number, idx + 1),
                                    style = MaterialTheme.typography.labelMedium,
                                    color = contentColor,
                                )
                            }
                        }
                    }
                }
            }

            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f))

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = stringResource(
                        if (currentSpec.optional) R.string.walkthrough_perm_counter_optional else R.string.walkthrough_perm_counter,
                        safeIndex + 1,
                        specs.size,
                    ),
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.weight(1f).padding(end = 12.dp),
                )
                StatusPillBadge(
                    label = stringResource(
                        if (currentSpec.granted) R.string.walkthrough_perm_status_granted else R.string.walkthrough_perm_status_not_granted,
                    ),
                    active = currentSpec.granted,
                )
            }

            Text(
                text = stringResource(currentSpec.titleRes),
                style = MaterialTheme.typography.titleLarge,
            )
            Text(
                text = stringResource(currentSpec.whatItDoesRes),
                style = MaterialTheme.typography.bodyMedium,
            )
            Text(
                text = stringResource(currentSpec.whatAndroidRequiresRes),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (currentSpec.restrictable &&
                sideloaded &&
                !currentSpec.granted &&
                currentSpec.id in attempted.split(',')
            ) {
                RestrictedSettingsHelp(onOpenAppInfo = { appInfo() })
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Button(
                    onClick = {
                        if (currentSpec.granted) {
                            currentSpec.onManage()
                        } else {
                            if (currentSpec.id !in attempted.split(',')) attempted += ",${currentSpec.id}"
                            currentSpec.onGrant()
                        }
                    },
                    modifier = Modifier.weight(1f),
                ) {
                    Text(
                        stringResource(
                            if (currentSpec.granted) R.string.walkthrough_perm_action_manage else R.string.walkthrough_perm_action_grant,
                        ),
                    )
                }
                if (safeIndex < specs.lastIndex) {
                    FilledTonalButton(
                        onClick = { activeCardIndex = safeIndex + 1 },
                        modifier = Modifier.weight(1f),
                    ) {
                        Text(stringResource(R.string.walkthrough_perm_action_next))
                    }
                }
            }
        }
    }
}

/**
 * Android holds some settings back for apps installed from a file. Steps to
 * allow them from App info (the menu item appears once a grant was tried).
 */
@Composable
private fun RestrictedSettingsHelp(onOpenAppInfo: () -> Unit) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(MaterialTheme.colorScheme.secondaryContainer, RoundedCornerShape(16.dp))
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(
            text = stringResource(R.string.walkthrough_restricted_title),
            style = MaterialTheme.typography.titleSmall,
            color = MaterialTheme.colorScheme.onSecondaryContainer,
        )
        Text(
            text = stringResource(R.string.walkthrough_restricted_body),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSecondaryContainer,
        )
        listOf(
            R.string.walkthrough_restricted_step1,
            R.string.walkthrough_restricted_step2,
            R.string.walkthrough_restricted_step3,
        ).forEachIndexed { i, step ->
            Text(
                text = "${i + 1}. " + stringResource(step),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSecondaryContainer,
            )
        }
        Text(
            text = stringResource(R.string.walkthrough_restricted_note),
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSecondaryContainer.copy(alpha = 0.8f),
        )
        OutlinedButton(onClick = onOpenAppInfo) {
            Text(stringResource(R.string.walkthrough_restricted_open))
        }
    }
}
