// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import android.os.Build
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.layout.layoutId
import androidx.compose.ui.unit.LayoutDirection
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.ui.kit.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import app.nectarlink.android.ui.kit.OutlinedButton
import androidx.compose.material3.Text
import app.nectarlink.android.ui.kit.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.R
import app.nectarlink.android.banking.AssistOnDemand
import app.nectarlink.android.banking.BankingPause
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.elevated.ElevatedMethod
import app.nectarlink.android.elevated.HelperLiveness
import app.nectarlink.android.elevated.PairingCodeActivity
import app.nectarlink.android.elevated.PairingNotification
import app.nectarlink.android.elevated.ShizukuElevated
import app.nectarlink.android.mirror.AssistListing
import app.nectarlink.android.photos.RecentPhotos
import app.nectarlink.android.storage.PhoneStorage
import app.nectarlink.android.ui.Disclosures
import app.nectarlink.android.ui.PermissionPrompts
import app.nectarlink.android.ui.rememberNotificationAction
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.usb.AdbState
import app.nectarlink.services.client.NectarlinkServiceContract
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Power and permissions: the power level as one thing (Standard, Assist, Elevated, each
 * with what it adds and its state), Assist's and Elevated's own settings, Pause for
 * banking apps, and every Android permission the app uses in one list. The permissions
 * here and in each feature's section open the same Android screen, so they agree.
 */
@Composable
internal fun PowerPageContent(env: SettingsEnv) {
    val state = env.state
    val context = LocalContext.current
    val elevatedState by Elevated.state.collectAsStateWithLifecycle()
    // While Elevated says it runs, it asks the helper now and then whether it still answers (#528).
    val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
    val running = elevatedState == Elevated.State.Running
    LaunchedEffect(running, lifecycle) {
        if (!running) return@LaunchedEffect
        lifecycle.repeatOnLifecycle(androidx.lifecycle.Lifecycle.State.RESUMED) {
            while (true) {
                Elevated.checkHelper()
                delay(HelperLiveness.WHILE_SHOWN_MS)
            }
        }
    }

    GroupLabel(stringResource(R.string.settings_power_level))
    SettingsCardColumn {
        // They add up: each step's number, and a line down to the next.
        PowerStep(
            key = SettingRow.POWER_LEVEL.key,
            number = 1,
            title = stringResource(R.string.walkthrough_power_standard_title),
            stateText = stringResource(R.string.settings_power_always_on),
            mark = StepMark.ON,
            description = stringResource(R.string.walkthrough_power_standard_desc),
        )
        AssistStep(env)
        ElevatedStep(env, elevatedState)
    }

    // Assist: kept listed, only on demand, and the banking pause.
    val onDemand by AssistOnDemand.enabled.collectAsStateWithLifecycle()
    val showOnDemand = offersAssistOnDemand(state, onDemand)
    val showKeepListed = !BuildConfig.PLAY
    if (showKeepListed || BuildConfig.BANKING_PAUSE) {
        GroupLabel(stringResource(R.string.walkthrough_power_assist_title))
        SettingsCardColumn {
            if (showKeepListed) {
                val listed by AssistListing.alwaysListed.collectAsStateWithLifecycle()
                SwitchRow(
                    key = SettingRow.KEEP_LISTED.key,
                    title = stringResource(R.string.settings_assist_always_listed),
                    hint = stringResource(R.string.settings_assist_always_listed_hint),
                    checked = listed,
                    onCheckedChange = { AssistListing.setAlwaysListed(context, it) },
                )
            }
            if (showOnDemand) {
                SwitchRow(
                    key = SettingRow.ON_DEMAND.key,
                    title = stringResource(R.string.settings_assist_on_demand),
                    hint = stringResource(R.string.settings_assist_on_demand_hint),
                    checked = onDemand,
                    onCheckedChange = { AssistOnDemand.setEnabled(context, it) },
                )
            }
            if (BuildConfig.BANKING_PAUSE) {
                val chosen = remember(state) { BankingPause.apps(context).size }
                NavRow(
                    key = SettingRow.BANKING.key,
                    title = stringResource(R.string.banking_title),
                    hint = stringResource(R.string.banking_row_hint),
                    value = if (chosen == 0) stringResource(R.string.settings_none) else pluralStringResource(R.plurals.banking_chosen, chosen, chosen),
                    onClick = { env.go(SettingsPage.Sub(SettingsSub.BANKING)) },
                )
            }
        }
    }

    // Elevated: turning Wireless debugging back on, and bringing NectarLink back if the phone closes it (#1165).
    val showElevatedOptions = offersElevatedOptions(state)
    val viaWireless = offersWirelessSwitch(state, elevatedState)
    if (showElevatedOptions) {
        GroupLabel(stringResource(R.string.elevated_title))
        SettingsCardColumn {
            if (viaWireless) {
                var turnsOn by remember { mutableStateOf(Elevated.turnsOnWirelessDebugging()) }
                SwitchRow(
                    key = SettingRow.AUTO_WIRELESS.key,
                    title = stringResource(R.string.elevated_turn_on_wireless),
                    hint = stringResource(R.string.elevated_turn_on_wireless_hint),
                    checked = turnsOn,
                    onCheckedChange = { on ->
                        turnsOn = on
                        Elevated.setTurnsOnWirelessDebugging(on)
                    },
                )
                StayWithoutWifiRow()
            }
            var watchdog by remember { mutableStateOf(Elevated.watchdogEnabled()) }
            SwitchRow(
                key = SettingRow.WATCHDOG.key,
                title = stringResource(R.string.elevated_watchdog_title),
                hint = stringResource(R.string.elevated_watchdog_hint),
                checked = watchdog,
                onCheckedChange = { on ->
                    watchdog = on
                    Elevated.setWatchdogEnabled(on)
                },
            )
        }
    }

    GroupLabel(stringResource(R.string.settings_android_permissions))
    SettingsCardColumn {
        AndroidPermissionRows(env)
    }
}

/**
 * Elevated goes on when the Wi-Fi drops (#1791): USB debugging, which is what the switch shows
 * and changes. Developer options open where NectarLink may not change it, or the phone doesn't
 * let it stay on (Samsung's Auto Blocker).
 */
@Composable
private fun SettingsCardScope.StayWithoutWifiRow() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val on by remember(context) { AdbState.usbDebuggingChanges(context) }
        .collectAsStateWithLifecycle(remember(context) { AdbState.usbDebugging(context) })
    SwitchRow(
        key = SettingRow.STAY_WITHOUT_WIFI.key,
        title = stringResource(R.string.elevated_without_wifi),
        hint = stringResource(R.string.elevated_without_wifi_hint),
        checked = on,
        onCheckedChange = { wanted ->
            scope.launch {
                val written = withContext(Dispatchers.IO) { Elevated.setUsbDebugging(wanted) }
                if (written) delay(USB_DEBUGGING_SETTLE_MS)
                if (AdbState.usbDebugging(context) != wanted) openDeveloperOptionsSettings(context)
            }
        },
    )
}

/** How long a phone that doesn't allow USB debugging may take to turn it off again. */
private const val USB_DEBUGGING_SETTLE_MS = 700L

// Which rows this page has now. Search asks the same, so it never finds one that isn't there.

/** Assist only when needed: with Elevated to do without it, or on already. */
internal fun offersAssistOnDemand(state: CoreState, on: Boolean): Boolean = BuildConfig.BANKING_PAUSE &&
    (on || (!state.hideElevated && (state.hasElevatedCapability(NectarlinkServiceContract.CAP_INPUT_INJECTION) || Elevated.isSetUp())))

/** Elevated's own options, once it's set up. */
internal fun offersElevatedOptions(state: CoreState): Boolean = Elevated.isSetUp() && !state.hideElevated

/** Turning Wireless debugging back on, where that's how Elevated runs. */
internal fun offersWirelessSwitch(state: CoreState, elevated: Elevated.State): Boolean =
    offersElevatedOptions(state) && !Elevated.usesShizuku() && !Elevated.rootActive && elevated != Elevated.State.Starting

/** Every Android permission NectarLink uses, each opening Android's own screen for it. */
@Composable
private fun SettingsCardScope.AndroidPermissionRows(env: SettingsEnv) {
    val state = env.state
    val context = LocalContext.current
    val asks = env.permissions
    NotificationAccessRow(state.notificationAccess, asks)
    PermissionRow(
        key = SettingRow.PERM_CALLS.key,
        title = stringResource(R.string.calls_title),
        granted = state.callAccess,
        offText = stringResource(R.string.calls_off),
        onClick = { if (state.callAccess) asks.appInfo() else asks.calls() },
    )
    PermissionRow(
        key = SettingRow.PERM_CONTACTS.key,
        title = stringResource(R.string.contacts_title),
        granted = state.contactsAccess,
        offText = stringResource(R.string.contacts_off),
        onClick = { if (state.contactsAccess) asks.appInfo() else asks.contacts() },
    )
    PermissionRow(
        key = SettingRow.PERM_SMS.key,
        title = stringResource(R.string.sms_title),
        granted = state.smsAccess,
        offText = stringResource(R.string.sms_off),
        onClick = { if (state.smsAccess) asks.appInfo() else asks.sms() },
    )
    PhotosPermissionRow(state.photoAccess, state.photoPartialAccess, asks)
    if (env.rowContext.allFilesOffered) {
        PermissionRow(
            key = SettingRow.PERM_ALL_FILES.key,
            title = stringResource(R.string.storage_all_files_title),
            granted = state.storageAllFilesAccess,
            offText = stringResource(R.string.storage_all_files_off),
            onClick = { runCatching { context.startActivity(PhoneStorage.allFilesAccessIntent(context)) } },
        )
    }
    PermissionRow(
        key = SettingRow.PERM_DND.key,
        title = stringResource(R.string.dnd_access_title),
        granted = state.dndAccess,
        offText = stringResource(R.string.dnd_access_off),
        onClick = asks::dnd,
    )
    val brightness = state.writeSettingsAccess || state.hasElevatedCapability(NectarlinkServiceContract.CAP_SYSTEM_TOGGLES)
    PermissionRow(
        key = SettingRow.PERM_BRIGHTNESS.key,
        title = stringResource(R.string.write_settings_title),
        granted = brightness,
        offText = stringResource(R.string.write_settings_off),
        onClick = asks::brightness,
    )
    BackgroundPermissionRow(state.backgroundUnrestricted, asks)
    // Not on Play, which doesn't let NectarLink show over other apps.
    if (!BuildConfig.PLAY) {
        PermissionRow(
            key = SettingRow.PERM_OVERLAY.key,
            title = stringResource(R.string.settings_perm_overlay),
            granted = state.overlayAccess,
            offText = stringResource(R.string.unlock_prompt_directly_hint),
            onClick = { openOverlaySettings(context) },
        )
    }
    // The Play build's installed apps list, shared only once allowed.
    if (BuildConfig.PLAY) AppsListRow(env)
}

/**
 * Notification access, which mirroring needs; sideloaded apps on Android 13+ may first need
 * restricted settings allowed (never an install from Google Play, so not in the Play build).
 */
@Composable
internal fun SettingsCardScope.NotificationAccessRow(granted: Boolean, asks: PermissionRequests) {
    PermissionRow(
        key = SettingRow.PERM_NOTIFICATIONS.key,
        title = stringResource(R.string.notifications_title),
        granted = granted,
        offText = stringResource(R.string.notifications_off),
        onClick = asks::notificationAccess,
        extra = if (!granted && !BuildConfig.PLAY && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            { RestrictedNote(asks) }
        } else {
            null
        },
    )
}

/** "Allow restricted settings first" with the app's page in Android's settings. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun RestrictedNote(asks: PermissionRequests) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.Center) {
        Text(
            stringResource(R.string.notifications_restricted),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.align(Alignment.CenterVertically),
        )
        TextButton(onClick = asks::appInfo) { Text(stringResource(R.string.action_app_info)) }
    }
}

/** Photos and videos: all, some picked (Select photos), or none; or all without the place they were taken. */
@Composable
internal fun SettingsCardScope.PhotosPermissionRow(granted: Boolean, partial: Boolean, asks: PermissionRequests) {
    val context = LocalContext.current
    val answers by PermissionPrompts.answers.collectAsStateWithLifecycle()
    val whole = remember(granted, partial, answers) { RecentPhotos.readsPlaces(context) }
    val all = granted && !partial && whole
    PermissionRow(
        key = SettingRow.PERM_PHOTOS.key,
        title = stringResource(R.string.photos_title),
        granted = all,
        offText = stringResource(
            when {
                partial -> R.string.photos_partial
                granted -> R.string.photos_no_place
                else -> R.string.photos_off
            },
        ),
        actionLabel = if (partial) stringResource(R.string.action_select_photos) else null,
        onClick = { if (all) asks.appInfo() else asks.photos() },
    )
}

/** Unrestricted background running, with the phone maker's own battery screen beside it. */
@Composable
internal fun SettingsCardScope.BackgroundPermissionRow(unrestricted: Boolean, asks: PermissionRequests) {
    val context = LocalContext.current
    val oemGuide = app.nectarlink.android.core.BackgroundAccess.oemGuideResId()?.let { stringResource(it) }
    PermissionRow(
        key = SettingRow.PERM_BACKGROUND.key,
        title = stringResource(R.string.background_title),
        granted = unrestricted,
        onText = stringResource(R.string.background_on),
        offText = stringResource(R.string.background_text),
        onClick = { if (unrestricted) app.nectarlink.android.core.BackgroundAccess.openOemSettings(context) else asks.background() },
        actionLabel = if (unrestricted) stringResource(R.string.battery_open_oem_settings) else null,
        extra = {
            if (oemGuide != null) {
                Text(oemGuide, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (!unrestricted) {
                TextButton(onClick = { app.nectarlink.android.core.BackgroundAccess.openOemSettings(context) }) {
                    Text(stringResource(R.string.battery_open_oem_settings))
                }
            }
        },
    )
}

/** The Google Play build's installed apps list for paired PCs: Allow shows its disclosure first. */
@Composable
private fun SettingsCardScope.AppsListRow(env: SettingsEnv) {
    val context = LocalContext.current
    val remembered by Disclosures.rememberedKinds(context).collectAsStateWithLifecycle()
    val shared = remembered?.contains(Disclosures.Kind.Apps) == true
    PermissionRow(
        key = SettingRow.PERM_APPS.key,
        title = stringResource(R.string.disclosure_apps_title),
        granted = shared,
        onText = stringResource(R.string.apps_share_on),
        offText = stringResource(R.string.apps_share_off),
        actionLabel = if (shared) stringResource(R.string.action_stop_service) else null,
        onClick = {
            if (shared) {
                Disclosures.stopSharingApps(context)
                env.onAccessChanged()
            } else {
                Disclosures.shareApps(context) { env.onAccessChanged() }
            }
        },
    )
}

/** Standard, Assist, Elevated. */
private const val POWER_STEPS = 3

/** How a power step's marker looks: done, working on it, needing you, or not yet. */
internal enum class StepMark { ON, BUSY, WARN, OFF }

/**
 * One power level: its marker, name and state, what it adds, and what to tap. The levels add up,
 * so each is a numbered step with a line down to the next, never something to pick one of.
 */
@Composable
private fun SettingsCardScope.PowerStep(
    key: String,
    number: Int,
    title: String,
    stateText: String,
    mark: StepMark,
    description: String,
    detail: String? = null,
    actions: (@Composable () -> Unit)? = null,
) {
    val scheme = MaterialTheme.colorScheme
    val warn = warnColor()
    val reduced = LocalReducedMotion.current
    val line = scheme.outlineVariant
    Row(
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        modifier = Modifier
            .fillMaxWidth()
            .layoutId(LEAD_INSET)
            .settingsRow(key)
            .drawBehind {
                // Through the middle of the markers, from the first to the last.
                val x = 30.dp.toPx().let { if (layoutDirection == LayoutDirection.Rtl) size.width - it else it }
                val gap = 4.dp.toPx()
                val top = 14.dp.toPx()
                if (number > 1) drawLine(line, Offset(x, 0f), Offset(x, top - gap), 2.dp.toPx())
                if (number < POWER_STEPS) drawLine(line, Offset(x, top + 28.dp.toPx() + gap), Offset(x, size.height), 2.dp.toPx())
            }
            .padding(horizontal = 16.dp, vertical = 14.dp),
    ) {
        Box(Modifier.size(28.dp), contentAlignment = Alignment.Center) {
            when (mark) {
                StepMark.ON -> Box(
                    Modifier.size(28.dp).clip(CircleShape).drawBehind { drawRect(scheme.primary) },
                    contentAlignment = Alignment.Center,
                ) { Icon(painterResource(NectarIcons.Check), contentDescription = null, tint = scheme.onPrimary, modifier = Modifier.size(16.dp)) }
                StepMark.BUSY -> if (reduced) {
                    CircularProgressIndicator(progress = { 0.75f }, modifier = Modifier.size(28.dp), strokeWidth = 2.dp)
                } else {
                    CircularProgressIndicator(modifier = Modifier.size(28.dp), strokeWidth = 2.dp)
                }
                StepMark.WARN -> Box(
                    Modifier.size(28.dp).border(BorderStroke(2.dp, warn), CircleShape),
                    contentAlignment = Alignment.Center,
                ) { Icon(painterResource(NectarIcons.Pref.Warning), contentDescription = null, tint = warn, modifier = Modifier.size(16.dp)) }
                StepMark.OFF -> Box(
                    Modifier.size(28.dp).border(BorderStroke(1.dp, scheme.outlineVariant), CircleShape),
                    contentAlignment = Alignment.Center,
                ) { Text("$number", style = MaterialTheme.typography.labelLarge, color = scheme.outline) }
            }
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                modifier = Modifier.semantics(mergeDescendants = true) {},
            ) {
                Text(title, style = MaterialTheme.typography.bodyLarge.copy(fontWeight = FontWeight.SemiBold))
                Text(
                    stateText,
                    style = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.Medium),
                    color = if (mark == StepMark.WARN) warn else scheme.primary,
                )
            }
            Text(description, style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant)
            if (detail != null) {
                Text(detail, style = MaterialTheme.typography.bodyMedium, color = if (mark == StepMark.WARN) warn else scheme.onSurfaceVariant)
            }
            if (actions != null) {
                androidx.compose.foundation.layout.Spacer(Modifier.height(6.dp))
                actions()
            }
        }
    }
}

/**
 * Assist: NectarLink's accessibility service, turned on in Android's settings. Where the
 * system won't run it (HarmonyOS 5 and later, #541) it says so and offers nothing to tap.
 */
@Composable
private fun SettingsCardScope.AssistStep(env: SettingsEnv) {
    val state = env.state
    val on = state.inputAccess
    val blocked = state.assistBlocked && !on
    PowerStep(
        key = SettingRow.POWER_ASSIST.key,
        number = 2,
        title = stringResource(R.string.walkthrough_power_assist_title),
        stateText = stringResource(if (on) R.string.settings_sum_on else R.string.settings_state_off),
        mark = if (on) StepMark.ON else StepMark.OFF,
        description = stringResource(R.string.walkthrough_power_assist_desc),
        detail = when {
            blocked -> stringResource(R.string.control_harmony_blocked)
            // Restricted settings hold back sideloaded apps only, never one from Google Play.
            !on && !BuildConfig.PLAY && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU -> stringResource(R.string.notifications_restricted)
            else -> null
        },
        actions = if (blocked) {
            null
        } else {
            {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (on) {
                        OutlinedButton(onClick = env.permissions::assist) { Text(stringResource(R.string.action_manage)) }
                    } else {
                        FilledTonalButton(onClick = env.permissions::assist) { Text(stringResource(R.string.action_allow)) }
                        TextButton(onClick = env.permissions::appInfo) { Text(stringResource(R.string.action_app_info)) }
                    }
                }
            }
        },
    )
}

private enum class WirelessAction { Retry, OpenDeveloperOptions, SetUp }

/**
 * Elevated, through the phone's own Wireless debugging, Shizuku or root: real touch and
 * every key. Its state, the way to start it, and what to tap next. On HarmonyOS 5 and
 * later none of its ways exist; with the system add-on it's covered already.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun SettingsCardScope.ElevatedStep(env: SettingsEnv, state: Elevated.State) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val requestNotifications = rememberNotificationAction<WirelessAction> { action ->
        if (action == WirelessAction.Retry) {
            scope.launch {
                PairingNotification.show(context)
                if (!Elevated.tryAgain()) openDeveloperOptionsSettings(context)
            }
        } else {
            if (action == WirelessAction.SetUp) Elevated.useWirelessDebugging()
            Disclosures.startingElevated(context)
            PairingNotification.show(context)
            openDeveloperOptionsSettings(context)
        }
    }
    val title = stringResource(R.string.elevated_title)
    val description = stringResource(R.string.walkthrough_power_elevated_desc)
    if (env.state.hideElevated) {
        PowerStep(
            key = SettingRow.POWER_ELEVATED.key,
            number = POWER_STEPS,
            title = title,
            stateText = stringResource(R.string.settings_sum_on),
            mark = StepMark.ON,
            description = description,
            detail = stringResource(R.string.settings_elevated_by_system),
        )
        return
    }
    if (env.state.harmonyNext && state != Elevated.State.Running && state != Elevated.State.Starting) {
        PowerStep(
            key = SettingRow.POWER_ELEVATED.key,
            number = POWER_STEPS,
            title = title,
            stateText = stringResource(R.string.settings_elevated_state_none),
            mark = StepMark.OFF,
            description = description,
            detail = stringResource(R.string.elevated_harmony_unavailable),
        )
        return
    }
    var steps by remember { mutableStateOf(false) }
    // Shizuku or Shevery, whichever this phone has: the texts name it.
    var shizukuApp by remember { mutableStateOf(ShizukuElevated.App.Shizuku) }
    val shizukuName = stringResource(shizukuApp.label)
    val methods by produceState<List<ElevatedMethod>>(emptyList(), context) {
        val (app, available) = withContext(Dispatchers.IO) {
            val app = ShizukuElevated.app(context)
            app to ElevatedMethod.available(app != null, Elevated.isRootAvailable())
        }
        if (app != null) shizukuApp = app
        value = available
    }
    val failure = (state as? Elevated.State.Failed)?.reason
    val shizukuFailure = failure == Elevated.Reason.ShizukuNotRunning ||
        failure == Elevated.Reason.ShizukuDenied || failure == Elevated.Reason.ShizukuRoot
    // Through Shizuku, the way back is in Shizuku's app, not Developer options.
    val viaShizuku = Elevated.usesShizuku() || shizukuFailure
    var method by remember {
        mutableStateOf(if (Elevated.usesShizuku()) ElevatedMethod.Shizuku else ElevatedMethod.WirelessDebugging)
    }
    fun setUp() {
        when (method) {
            ElevatedMethod.WirelessDebugging -> {
                Disclosures.startingElevated(context)
                steps = true
                scope.launch { if (Elevated.setUpOverUsb()) steps = false }
            }
            ElevatedMethod.Shizuku -> scope.launch {
                Disclosures.startingElevated(context)
                if (!Elevated.setUpWithShizuku() && !ShizukuElevated.running()) openShizuku(context, shizukuApp)
            }
            ElevatedMethod.Root -> scope.launch {
                Disclosures.startingElevated(context)
                Elevated.setUpWithRoot()
            }
        }
    }
    val (stateText, mark) = when (state) {
        Elevated.State.NotSetUp -> R.string.settings_elevated_state_none to StepMark.OFF
        Elevated.State.Waiting -> R.string.settings_elevated_state_waiting to StepMark.WARN
        Elevated.State.Starting -> R.string.settings_elevated_state_starting to StepMark.BUSY
        Elevated.State.Running -> R.string.settings_sum_on to StepMark.ON
        is Elevated.State.Failed -> R.string.settings_elevated_state_stopped to StepMark.WARN
    }
    val detail = when (state) {
        Elevated.State.NotSetUp -> stringResource(R.string.elevated_not_set_up)
        Elevated.State.Waiting ->
            if (Elevated.usesShizuku()) stringResource(R.string.elevated_shizuku_waiting, shizukuName) else stringResource(R.string.elevated_waiting)
        Elevated.State.Starting -> stringResource(R.string.elevated_starting)
        Elevated.State.Running -> when {
            Elevated.rootActive -> stringResource(R.string.elevated_running_root)
            Elevated.shizukuActive -> stringResource(R.string.elevated_running_shizuku, shizukuName)
            else -> null // The state says On.
        }
        is Elevated.State.Failed -> when (state.reason) {
            Elevated.Reason.NotPaired -> stringResource(R.string.elevated_not_paired)
            Elevated.Reason.RootDenied -> stringResource(R.string.elevated_root_failed)
            Elevated.Reason.RootNoGroups -> stringResource(R.string.elevated_root_no_groups)
            Elevated.Reason.ShizukuNotRunning -> stringResource(R.string.elevated_shizuku_not_running, shizukuName)
            Elevated.Reason.ShizukuDenied -> stringResource(R.string.elevated_shizuku_denied, shizukuName)
            Elevated.Reason.ShizukuRoot -> stringResource(R.string.elevated_shizuku_root, shizukuName)
            else -> stringResource(R.string.elevated_failed)
        }
    }
    PowerStep(
        key = SettingRow.POWER_ELEVATED.key,
        number = POWER_STEPS,
        title = title,
        stateText = stringResource(stateText),
        mark = mark,
        description = description,
        detail = detail,
        actions = {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                // Shizuku and root show only when the phone has them, and nothing asks for
                // either until the user picks it and taps Set up. To change the way it
                // started, turn it off first.
                if (methods.size > 1 && state != Elevated.State.Running && state != Elevated.State.Starting) {
                    Text(stringResource(R.string.elevated_start_with), style = MaterialTheme.typography.labelLarge)
                    ChoiceChips(
                        options = methods.map { option ->
                            option.name to stringResource(
                                when (option) {
                                    ElevatedMethod.WirelessDebugging -> R.string.elevated_method_wireless
                                    ElevatedMethod.Shizuku -> shizukuApp.label
                                    ElevatedMethod.Root -> R.string.elevated_method_root
                                },
                            )
                        },
                        selected = method.name,
                        contentLabel = stringResource(R.string.elevated_start_with),
                        onSelect = { picked -> method = ElevatedMethod.valueOf(picked) },
                    )
                    when (method) {
                        ElevatedMethod.WirelessDebugging -> null
                        ElevatedMethod.Shizuku -> stringResource(R.string.elevated_shizuku_hint, shizukuName)
                        ElevatedMethod.Root -> stringResource(R.string.elevated_root_hint)
                    }?.let {
                        Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
                // Wraps: the buttons don't fit side by side on every phone.
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    when (state) {
                        Elevated.State.NotSetUp, is Elevated.State.Failed -> FilledTonalButton(onClick = {
                            Disclosures.before(context, Disclosures.Kind.Elevated) { setUp() }
                        }) { Text(stringResource(R.string.elevated_set_up)) }
                        Elevated.State.Waiting -> FilledTonalButton(onClick = {
                            Disclosures.before(context, Disclosures.Kind.Elevated) {
                                // Picked another way while waiting for this one.
                                val waitingFor = if (Elevated.usesShizuku()) ElevatedMethod.Shizuku else ElevatedMethod.WirelessDebugging
                                if (method != waitingFor) {
                                    setUp()
                                    return@before
                                }
                                scope.launch {
                                    Disclosures.startingElevated(context)
                                    if (Elevated.usesShizuku()) {
                                        if (!Elevated.start() && !ShizukuElevated.running()) openShizuku(context, shizukuApp)
                                        return@launch
                                    }
                                    requestNotifications(WirelessAction.Retry)
                                }
                            }
                        }) { Text(stringResource(R.string.elevated_try_again)) }
                        Elevated.State.Running -> OutlinedButton(onClick = { scope.launch { Elevated.forget() } }) {
                            Text(stringResource(R.string.elevated_turn_off))
                        }
                        Elevated.State.Starting -> Unit
                    }
                    if (methods.isNotEmpty() && (state == Elevated.State.Waiting || state is Elevated.State.Failed)) {
                        if (viaShizuku && ElevatedMethod.Shizuku in methods) {
                            OutlinedButton(onClick = { openShizuku(context, shizukuApp) }) { Text(stringResource(R.string.elevated_open_shizuku, shizukuName)) }
                        } else {
                            OutlinedButton(onClick = {
                                Disclosures.before(context, Disclosures.Kind.Elevated) {
                                    requestNotifications(WirelessAction.OpenDeveloperOptions)
                                }
                            }) { Text(stringResource(R.string.elevated_open_developer)) }
                            // Where the notification has no field for the code (#669).
                            TextButton(onClick = { runCatching { context.startActivity(PairingCodeActivity.intent(context)) } }) {
                                Text(stringResource(R.string.elevated_pair_type_code))
                            }
                        }
                    }
                }
            }
        },
    )
    if (steps) {
        AlertDialog(
            onDismissRequest = { steps = false },
            containerColor = app.nectarlink.android.ui.theme.glassModalContainerColor(),
            title = { Text(stringResource(R.string.elevated_steps_title)) },
            // The Play build leaves Android's hidden one-time codes alone: its steps don't promise them.
            text = {
                Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text(stringResource(if (BuildConfig.PLAY) R.string.elevated_steps_play else R.string.elevated_steps))
                    Text(stringResource(R.string.elevated_steps_usb))
                }
            },
            confirmButton = {
                TextButton(onClick = {
                    steps = false
                    requestNotifications(WirelessAction.SetUp)
                }) { Text(stringResource(R.string.elevated_open_developer)) }
            },
            dismissButton = { TextButton(onClick = { steps = false }) { Text(stringResource(R.string.action_cancel)) } },
        )
    }
}
