// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.walkthrough

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.SystemClock
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.StringRes
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedContentTransitionScope.SlideDirection
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.core.snap
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import app.nectarlink.android.ui.kit.Button
import app.nectarlink.android.ui.kit.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import app.nectarlink.android.ui.kit.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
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
import app.nectarlink.android.ui.PermissionPrompts
import app.nectarlink.android.ui.askFromCard
import app.nectarlink.android.ui.kit.buttonShape
import app.nectarlink.android.ui.noteNotificationsAsked
import app.nectarlink.android.ui.settings.findActivity
import app.nectarlink.services.client.NectarlinkServiceContract
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.Motion
import kotlinx.coroutines.delay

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
    /** What it shares, said on the card itself where that's needed ([Disclosures.onCard]). */
    val disclosure: Disclosures.Kind? = null,
) {
    val said: Disclosures.Kind? get() = disclosure?.takeIf { Disclosures.onCard(it) }
}

@Composable
internal fun PermissionsStepContent(
    state: CoreState,
    postNotifGranted: Boolean,
    onAccessChanged: () -> Unit,
) {
    val context = LocalContext.current
    var activeCardIndex by rememberSaveable { mutableIntStateOf(0) }
    // Cards whose Grant was tapped, so restricted-settings help shows only
    // after Android has had its chance (its menu item appears only then).
    var attempted by rememberSaveable { mutableStateOf("") }
    // The card whose Allow was tapped last: once it's granted, the next one comes ([afterAllow]).
    var asked by rememberSaveable { mutableStateOf<String?>(null) }
    val reducedMotion = LocalReducedMotion.current
    val mayBeRestricted = remember { BackgroundAccess.mayBeRestricted(context) }
    val appInfo = { runCatching { context.startActivity(BackgroundAccess.appDetailsIntent(context)) } }

    val openNotificationAccess = {
        Disclosures.acceptOnCard(context, Disclosures.Kind.Notifications) {
            runCatching { context.startActivity(NotificationListener.settingsIntent(context)) }
        }
    }
    // One Allow for both: Android's prompt, then its notification access page.
    var notifAskedAt by rememberSaveable { mutableLongStateOf(0L) }
    val notifRuntimeLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { allowed ->
        onAccessChanged()
        val unshown = PermissionPrompts.wasNotShown(
            mapOf(Manifest.permission.POST_NOTIFICATIONS to allowed),
            SystemClock.elapsedRealtime() - notifAskedAt,
        ) { context.findActivity()?.shouldShowRequestPermissionRationale(it) == true }
        when (afterNotificationPrompt(allowed, unshown, access = NotificationListener.hasAccess(context))) {
            AfterNotificationPrompt.STAY -> Unit
            AfterNotificationPrompt.OPEN_ACCESS -> openNotificationAccess()
            AfterNotificationPrompt.OPEN_APP_SETTINGS -> PermissionPrompts.openSettings(context)
        }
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
                    noteNotificationsAsked(context)
                    notifAskedAt = SystemClock.elapsedRealtime()
                    notifRuntimeLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
                } else {
                    openNotificationAccess()
                }
            },
            onManage = openNotificationAccess,
            restrictable = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU,
            disclosure = Disclosures.Kind.Notifications,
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
                askFromCard(context, Disclosures.Kind.Calls, PhoneCalls.permissions)
            },
            onManage = { appInfo() },
            disclosure = Disclosures.Kind.Calls,
        ),
        WalkthroughPermissionSpec(
            id = "sms_contacts",
            titleRes = R.string.walkthrough_perm_sms_title,
            whatItDoesRes = R.string.walkthrough_perm_sms_does,
            whatAndroidRequiresRes = R.string.walkthrough_perm_sms_requires,
            optional = false,
            granted = state.smsAccess,
            onGrant = {
                askFromCard(context, Disclosures.Kind.Messages, PhoneSms.permissions)
            },
            onManage = { appInfo() },
            disclosure = Disclosures.Kind.Messages,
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
                askFromCard(context, Disclosures.Kind.Photos, RecentPhotos.permissions)
            },
            onManage = { appInfo() },
            disclosure = Disclosures.Kind.Photos,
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
    fun show(index: Int) {
        activeCardIndex = index
        asked = null
    }

    val cards by rememberUpdatedState(specs.map { PermissionCard(it.id, it.granted) })
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle, safeIndex, asked, currentSpec.granted) {
        if (afterAllow(cards, safeIndex, asked) == AfterAllow.Stay) return@LaunchedEffect
        // Back from Android's prompt or settings first, so the check and the move are seen.
        lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            delay(ALLOWED_SHOWN_MS)
            when (val after = afterAllow(cards, safeIndex, asked)) {
                AfterAllow.Stay -> Unit
                AfterAllow.Finished -> asked = null
                is AfterAllow.MoveTo -> show(after.index)
            }
        }
    }

    StepPage(
        title = stringResource(R.string.walkthrough_permissions_title),
        subtitle = stringResource(R.string.walkthrough_permissions_subtitle),
        badge = {
            StatusPillBadge(
                label = stringResource(R.string.walkthrough_permissions_granted_badge, grantedCount, specs.size),
                active = grantedCount > 0,
            )
        },
        shown = safeIndex,
    ) {
        // One pill for each permission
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
                    shape = buttonShape(),
                    color = containerColor,
                    border = if (isSelected) {
                        BorderStroke(1.5.dp, MaterialTheme.colorScheme.primary)
                    } else {
                        null
                    },
                    modifier = Modifier
                        .weight(1f)
                        .height(40.dp)
                        .semantics { contentDescription = dotDesc }
                        .selectable(selected = isSelected, role = Role.Tab) { show(idx) },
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
            val counter = stringResource(
                if (currentSpec.optional) R.string.walkthrough_perm_counter_optional else R.string.walkthrough_perm_counter,
                safeIndex + 1,
                specs.size,
            )
            // Says which card came, after what TalkBack is reading; its focus stays where it is.
            val announced = stringResource(R.string.walkthrough_perm_dot_desc, counter, stringResource(currentSpec.titleRes))
            Text(
                text = counter,
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.weight(1f).padding(end = 12.dp).semantics {
                    contentDescription = announced
                    liveRegion = LiveRegionMode.Polite
                },
            )
            StatusPillBadge(
                label = stringResource(
                    if (currentSpec.granted) R.string.walkthrough_perm_status_granted else R.string.walkthrough_perm_status_not_granted,
                ),
                active = currentSpec.granted,
            )
        }

        AnimatedContent(
            targetState = safeIndex,
            transitionSpec = {
                val change = if (reducedMotion) {
                    fadeIn(snap()) togetherWith fadeOut(snap())
                } else {
                    val towards = if (targetState >= initialState) SlideDirection.Start else SlideDirection.End
                    (fadeIn(Motion.fade(delayMs = 60)) + slideIntoContainer(towards, Motion.gentle()) { it / 9 }) togetherWith
                        (fadeOut(Motion.fade(90)) + slideOutOfContainer(towards, Motion.gentle()) { it / 9 })
                }
                change using SizeTransform(clip = false) { _, _ -> Motion.orSnap(reducedMotion, Motion.standard()) }
            },
            label = "walkthrough_permission",
        ) { index ->
            val spec = specs.getOrElse(index) { currentSpec }
            Column(modifier = Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(
                        text = stringResource(spec.titleRes),
                        style = MaterialTheme.typography.titleLarge,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                    // The status beside the counter says it in words.
                    AnimatedVisibility(
                        visible = spec.granted,
                        enter = fadeIn(Motion.orSnap(reducedMotion, Motion.fade())) +
                            scaleIn(Motion.orSnap(reducedMotion, Motion.snappy()), initialScale = 0.6f),
                        exit = fadeOut(Motion.orSnap(reducedMotion, Motion.fade(Motion.FAST))) +
                            scaleOut(Motion.orSnap(reducedMotion, Motion.snappy())),
                    ) {
                        Icon(
                            painter = painterResource(NectarIcons.Check),
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.size(NectarIconSize.Md),
                        )
                    }
                }
                Text(
                    text = stringResource(spec.said?.text ?: spec.whatItDoesRes),
                    style = MaterialTheme.typography.bodyMedium,
                )
                if (spec.said?.sharedWithPcs == true) {
                    Text(
                        text = stringResource(R.string.disclosure_private),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Text(
                    text = stringResource(spec.whatAndroidRequiresRes),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                if (spec.restrictable &&
                    mayBeRestricted &&
                    !spec.granted &&
                    spec.id in attempted.split(',')
                ) {
                    RestrictedSettingsHelp(onOpenAppInfo = { appInfo() })
                }
            }
        }

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (currentSpec.granted) {
                // Quiet once allowed, so the way on is what stands out.
                OutlinedButton(
                    onClick = {
                        asked = null
                        currentSpec.onManage()
                    },
                    modifier = Modifier.weight(1f),
                ) {
                    Text(stringResource(R.string.walkthrough_perm_action_manage))
                }
            } else {
                Button(
                    onClick = {
                        if (currentSpec.id !in attempted.split(',')) attempted += ",${currentSpec.id}"
                        asked = currentSpec.id
                        currentSpec.onGrant()
                    },
                    modifier = Modifier.weight(1f),
                ) {
                    Text(stringResource(if (currentSpec.said != null) R.string.action_accept else R.string.walkthrough_perm_action_grant))
                }
            }
            if (safeIndex < specs.lastIndex) {
                FilledTonalButton(
                    onClick = { show(safeIndex + 1) },
                    modifier = Modifier.weight(1f),
                ) {
                    Text(
                        stringResource(
                            if (currentSpec.said != null && !currentSpec.granted) R.string.action_not_now else R.string.walkthrough_perm_action_next,
                        ),
                    )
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
