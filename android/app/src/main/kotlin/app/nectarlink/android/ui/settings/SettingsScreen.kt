// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.settings

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.annotation.StringRes
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.painterResource
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import app.nectarlink.android.BuildConfig
import androidx.compose.runtime.rememberCoroutineScope
import app.nectarlink.android.service.PcAutoStart
import kotlinx.coroutines.launch
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import app.nectarlink.android.ui.AppLanguage
import app.nectarlink.android.ui.Disclosures
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import androidx.compose.material3.RadioButton
import androidx.compose.foundation.selection.selectable
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.IntentSenderRequest
import androidx.activity.result.contract.ActivityResultContracts
import android.app.Activity
import app.nectarlink.android.R
import app.nectarlink.android.calls.PhoneCalls
import app.nectarlink.android.companion.PcCompanion
import app.nectarlink.android.contacts.PhoneContacts
import app.nectarlink.android.clipboard.PhoneClipboard
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.elevated.HelperLiveness
import app.nectarlink.android.elevated.PairingCodeActivity
import app.nectarlink.android.elevated.PairingNotification
import app.nectarlink.android.elevated.ElevatedMethod
import app.nectarlink.android.elevated.ShizukuElevated
import app.nectarlink.services.client.NectarlinkServiceContract
import app.nectarlink.android.mirror.InputService
import app.nectarlink.android.photos.RecentPhotos
import app.nectarlink.android.sms.PhoneSms
import app.nectarlink.android.storage.PhoneStorage
import app.nectarlink.android.toggles.PhoneToggles
import app.nectarlink.android.update.AppUpdater
import app.nectarlink.android.update.CheckForUpdates
import app.nectarlink.android.core.BackgroundAccess
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.Device
import androidx.compose.ui.draw.drawBehind
import app.nectarlink.android.notifications.NotificationListener
import app.nectarlink.android.ui.guide.GuideHighlightTarget
import app.nectarlink.android.ui.launchDisclosed
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.remote.PcMirrorFrameRateChoices
import app.nectarlink.android.ui.remote.PcPenPrefs
import app.nectarlink.android.ui.remote.PressureFeel
import app.nectarlink.android.ui.remote.StylusSideButton
import app.nectarlink.android.ui.remote.hasAirCommand
import app.nectarlink.android.ui.remote.hasStylus
import app.nectarlink.android.ui.remote.PcMirrorResolutionChoices
import app.nectarlink.android.ui.theme.LocalGlassTheme
import app.nectarlink.android.ui.theme.Tokens
import app.nectarlink.android.ui.theme.glassModalContainerColor
import app.nectarlink.android.ui.theme.liquidGlassCard
import app.nectarlink.android.ui.theme.customHomeCardColors
import app.nectarlink.android.ui.theme.normalizeHomeCardHex
import kotlinx.coroutines.delay

@Composable
fun SettingsScreen(
    state: CoreState,
    appearance: Appearance,
    onAppearance: ((Appearance) -> Appearance) -> Unit,
    touchpadSensitivity: Float,
    onTouchpadSensitivity: (Float) -> Unit,
    screenResolution: Int,
    onScreenResolution: (Int) -> Unit,
    screenFrameRate: Int,
    onScreenFrameRate: (Int) -> Unit,
    onUnpair: (String) -> Unit,
    onPairNew: () -> Unit,
    onAccessChanged: () -> Unit,
    updater: AppUpdater,
    onSetStorageEnabled: (pcId: String, enabled: Boolean) -> Unit = { _, _ -> },
    onSetMicEnabled: (pcId: String, enabled: Boolean) -> Unit = { _, _ -> },
    onSetUnlockEnabled: (pcId: String, enabled: Boolean) -> Unit = { _, _ -> },
    onSetClipboardAccepted: (deviceId: String, on: Boolean) -> Unit = { _, _ -> },
    startWithoutAsking: Set<String> = emptySet(),
    onSetStartWithoutAsking: (pcId: String, on: Boolean) -> Unit = { _, _ -> },
    onAddSafFolder: (Uri) -> Unit = {},
    onRemoveSafFolder: (String) -> Unit = {},
    onSetClipboardHistoryEnabled: (Boolean) -> Unit = {},
    onClearClipboardHistory: () -> Unit = {},
    suggestClipboardActions: Boolean = true,
    onSetSuggestClipboardActions: (Boolean) -> Unit = {},
    showNowPlaying: Boolean,
    onShowNowPlaying: (Boolean) -> Unit,
    onResetHomeAll: () -> Unit = {},
    pcMediaNotification: Boolean = true,
    onSetPcMediaNotification: (Boolean) -> Unit = {},
    volumeKeysControlPc: Boolean = true,
    onSetVolumeKeysControlPc: (Boolean) -> Unit = {},
    pcSoundBufferMs: Int = 40,
    onSetPcSoundBufferMs: (Int) -> Unit = {},
    quietWhileUsingPc: Boolean = false,
    onSetQuietWhileUsingPc: (Boolean) -> Unit = {},
    hideFromRecents: Boolean = false,
    onSetHideFromRecents: (Boolean) -> Unit = {},
    backgroundServiceEnabled: Boolean = true,
    onToggleBackgroundService: (Boolean) -> Unit = {},
    onSetTimelineRetentionDays: (UInt) -> Unit = {},
    onClearTimeline: () -> Unit = {},
    onClearMessageCache: () -> Unit = {},
    onClearPhotoCache: () -> Unit = {},
    onClearReceivedFileHistory: () -> Unit = {},
    onClearEverything: () -> Unit = {},
    onToggleLocalSend: (Boolean) -> Unit = {},
    onToggleAwayMode: (Boolean) -> Unit = {},
    onToggleUsbOnly: (Boolean) -> Unit = {},
    onToggleBluetoothLink: (Boolean) -> Unit = {},
    onOpenRelaySettings: () -> Unit = {},
    onOpenWalkthrough: () -> Unit = {},
    onOpenFeaturesGuide: () -> Unit = {},
    onReportProblem: () -> Unit = {},
    onQuitApp: () -> Unit = {},
    highlightTarget: GuideHighlightTarget? = null,
    onHighlightConsumed: () -> Unit = {},
    /** A PC whose "When you're away" section to scroll to (its "Ask on phone", #862). */
    proximityFocusPc: String? = null,
    onProximityFocused: () -> Unit = {},
    modifier: Modifier = Modifier,
) {
    var confirmUnpair by remember { mutableStateOf<Device?>(null) }
    var confirmClearEverything by remember { mutableStateOf(false) }
    var confirmQuit by remember { mutableStateOf(false) }
    var pickLanguage by remember { mutableStateOf(false) }
    var activeCategory by androidx.compose.runtime.saveable.rememberSaveable { mutableStateOf("all") }
    var pulsingSectionKey by remember { mutableStateOf<String?>(null) }
    var jumpToControl by remember { mutableStateOf(0) }
    // Search (#522): a found setting opens its section and pulses it.
    var settingsQuery by rememberSaveable { mutableStateOf("") }
    var searchJump by remember { mutableStateOf<Pair<String, Int>?>(null) }
    val isGlass = LocalGlassTheme.current

    val categories = remember {
        listOf(
            "all" to R.string.timeline_filter_all,
            "appearance" to R.string.settings_appearance,
            "devices" to R.string.settings_category_devices,
            "permissions" to R.string.walkthrough_permissions_title,
            "features" to R.string.settings_category_features,
        )
    }

    val showAppearance = activeCategory == "all" || activeCategory == "appearance"
    val showDevices = activeCategory == "all" || activeCategory == "devices"
    val showPermissions = activeCategory == "all" || activeCategory == "permissions"
    val showFeatures = activeCategory == "all" || activeCategory == "features"

    // Keep a screen of cards composed on each side, so scrolling back does not rebuild them.
    @OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
    val listState = androidx.compose.foundation.lazy.rememberLazyListState(
        cacheWindow = androidx.compose.foundation.lazy.layout.LazyLayoutCacheWindow(aheadFraction = 1f, behindFraction = 1f),
    )

    androidx.compose.runtime.LaunchedEffect(jumpToControl) {
        if (jumpToControl == 0) return@LaunchedEffect
        activeCategory = "permissions"
        pulsingSectionKey = "control"
        delay(60)
        runCatching { listState.animateScrollToItem(2) }
        delay(2200)
        if (pulsingSectionKey == "control") pulsingSectionKey = null
    }

    androidx.compose.runtime.LaunchedEffect(searchJump) {
        val (section, _) = searchJump ?: return@LaunchedEffect
        val (category, indexInCat) = settingsSectionPlace(section)
        activeCategory = category
        pulsingSectionKey = section
        delay(60)
        runCatching { listState.animateScrollToItem(indexInCat) }
        delay(2200)
        if (pulsingSectionKey == section) pulsingSectionKey = null
    }

    androidx.compose.runtime.LaunchedEffect(proximityFocusPc) {
        if (proximityFocusPc == null) return@LaunchedEffect
        activeCategory = "devices"
        delay(60)
        // The PCs; that PC's section then brings itself into view.
        runCatching { listState.animateScrollToItem(1) }
    }

    androidx.compose.runtime.LaunchedEffect(highlightTarget) {
        val target = highlightTarget ?: return@LaunchedEffect
        val mapping = when (target) {
            GuideHighlightTarget.SETTINGS_DEVICES -> Triple("devices", "devices", 1)
            GuideHighlightTarget.SETTINGS_NOTIFICATIONS -> Triple("permissions", "notifications", 1)
            GuideHighlightTarget.SETTINGS_CONTROL -> Triple("permissions", "control", 2)
            GuideHighlightTarget.SETTINGS_BACKGROUND -> Triple("permissions", "background", 3)
            GuideHighlightTarget.SETTINGS_CALLS_CONTACTS -> Triple("permissions", "calls_contacts", 4)
            GuideHighlightTarget.SETTINGS_PHOTOS_STORAGE -> Triple("permissions", "photos", 5)
            GuideHighlightTarget.SETTINGS_CLIPBOARD -> Triple("features", "clipboard", 1)
            GuideHighlightTarget.SETTINGS_LOCALSEND -> Triple("features", "localsend", 3)
            GuideHighlightTarget.SETTINGS_DATA_STORAGE -> Triple("features", "data_storage", 4)
            else -> null
        }
        if (mapping != null) {
            val (category, sectionKey, indexInCat) = mapping
            activeCategory = category
            pulsingSectionKey = sectionKey
            onHighlightConsumed()
            delay(60)
            runCatching { listState.animateScrollToItem(indexInCat) }
            delay(2200)
            if (pulsingSectionKey == sectionKey) {
                pulsingSectionKey = null
            }
        } else {
            onHighlightConsumed()
        }
    }

    LazyColumn(
        state = listState,
        modifier = modifier,
        contentPadding = PaddingValues(start = 16.dp, top = 16.dp, end = 16.dp, bottom = 104.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        item(key = "header", contentType = "header") {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(
                        stringResource(R.string.settings_title),
                        style = MaterialTheme.typography.headlineMedium,
                    )
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        FilledTonalButton(onClick = onOpenFeaturesGuide) {
                            Text(stringResource(R.string.guide_title))
                        }
                        run {
                            var expanded by remember { mutableStateOf(false) }
                            Box {
                                IconButton(onClick = { expanded = true }) {
                                    Icon(painterResource(NectarIcons.MoreVertical), contentDescription = stringResource(R.string.app_menu))
                                }
                                DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
                                    DropdownMenuItem(
                                        text = { Text(stringResource(R.string.app_quit)) },
                                        onClick = {
                                            expanded = false
                                            confirmQuit = true
                                        },
                                    )
                                }
                            }
                        }
                    }
                }
                val resources = androidx.compose.ui.platform.LocalResources.current
                val searchLabel = stringResource(R.string.settings_search)
                OutlinedTextField(
                    value = settingsQuery,
                    onValueChange = { settingsQuery = it },
                    placeholder = { Text(searchLabel) },
                    singleLine = true,
                    modifier = Modifier
                        .fillMaxWidth()
                        .semantics { contentDescription = searchLabel },
                )
                if (settingsQuery.isNotBlank()) {
                    val sectionTitles = remember(resources) {
                        SETTINGS_SEARCH_INDEX.groupBy { it.section }
                            .mapValues { (_, entries) -> resources.getString(entries.first().title) }
                    }
                    val found = remember(settingsQuery, resources) {
                        searchSettings(
                            settingsQuery,
                            SETTINGS_SEARCH_INDEX,
                            sectionTitle = { sectionTitles[it].orEmpty() },
                            label = { resources.getString(it) },
                        )
                    }
                    Surface(
                        shape = RoundedCornerShape(16.dp),
                        color = MaterialTheme.colorScheme.surfaceContainer,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Column(Modifier.padding(vertical = 4.dp)) {
                            if (found.isEmpty()) {
                                Text(
                                    stringResource(R.string.settings_search_none),
                                    style = MaterialTheme.typography.bodyMedium,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
                                )
                            }
                            found.forEach { entry ->
                                Column(
                                    Modifier
                                        .fillMaxWidth()
                                        .clickable {
                                            settingsQuery = ""
                                            // The count makes the same section twice in a row still jump.
                                            searchJump = entry.section to (searchJump?.second ?: 0) + 1
                                        }
                                        .padding(horizontal = 16.dp, vertical = 10.dp),
                                ) {
                                    Text(stringResource(entry.title), style = MaterialTheme.typography.titleSmall)
                                    Text(
                                        sectionTitles[entry.section].orEmpty(),
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                            }
                        }
                    }
                }
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    categories.forEach { (id, label) ->
                        val selected = activeCategory == id
                        FilterChip(
                            selected = selected,
                            onClick = { activeCategory = id },
                            label = { Text(stringResource(label)) },
                            // Solid like the cards: the row sits right on the
                            // background (Hive's comb showed through).
                            colors = FilterChipDefaults.filterChipColors(
                                containerColor = MaterialTheme.colorScheme.surfaceContainer,
                                selectedContainerColor = MaterialTheme.colorScheme.primaryContainer,
                                selectedLabelColor = MaterialTheme.colorScheme.onPrimaryContainer,
                            ),
                        )
                    }
                }
            }
        }

        if (showAppearance) {
            item(key = "appearance", contentType = "section") {
                Section(stringResource(R.string.settings_appearance)) {
                    Label(stringResource(R.string.settings_theme))
                    Choice(
                        listOf(
                            "hive" to stringResource(R.string.theme_hive),
                            "bloom" to stringResource(R.string.theme_bloom),
                            "glass" to "Glass",
                            "graphite" to stringResource(R.string.theme_graphite),
                        ),
                        appearance.theme,
                    ) { value -> onAppearance { it.copy(theme = value) } }
                    Label(stringResource(R.string.settings_mode))
                    Choice(
                        listOf(
                            "system" to stringResource(R.string.mode_system),
                            "light" to stringResource(R.string.mode_light),
                            "dark" to stringResource(R.string.mode_dark),
                        ),
                        appearance.mode,
                    ) { value -> onAppearance { it.copy(mode = value) } }
                    SettingRowDivider()
                    HomeCardColorSetting(appearance.homeCardSeed) { seed ->
                        onAppearance { it.copy(homeCardSeed = seed) }
                    }
                    SettingRowDivider()
                    val nowPlayingTitle = stringResource(R.string.settings_show_now_playing)
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                        Text(
                            nowPlayingTitle,
                            style = MaterialTheme.typography.titleSmall,
                            modifier = Modifier.weight(1f).padding(end = 12.dp),
                        )
                        Switch(
                            checked = showNowPlaying,
                            onCheckedChange = onShowNowPlaying,
                            colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                            modifier = Modifier.semantics { contentDescription = nowPlayingTitle },
                        )
                    }
                    SettingRowDivider()
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                        Column(Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(
                                stringResource(R.string.settings_reset_home_all),
                                style = MaterialTheme.typography.titleSmall,
                            )
                            Text(
                                stringResource(R.string.settings_reset_home_all_hint),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        OutlinedButton(onClick = onResetHomeAll) {
                            Text(stringResource(R.string.home_reset))
                        }
                    }
                    if (AppLanguage.supported) {
                        // System and English, plus the language picked from the list (or More).
                        val context = LocalContext.current
                        val language = remember { AppLanguage.current(context) }
                        val other = AppLanguage.languages.firstOrNull { it.first == language && it.first != "en" }
                        Label(stringResource(R.string.settings_language))
                        Choice(
                            listOf(
                                "" to stringResource(R.string.mode_system),
                                "en" to "English",
                                (other ?: (MORE_LANGUAGES to stringResource(R.string.settings_language_more))),
                            ),
                            language,
                        ) { value ->
                            if (value == "" || value == "en") AppLanguage.set(context, value) else pickLanguage = true
                        }
                    }
                    if (appearance.theme == "hive") {
                        SettingRowDivider()
                        val combTitle = stringResource(R.string.settings_comb_motion)
                        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                            Column(Modifier.weight(1f).padding(end = 12.dp)) {
                                Text(combTitle, style = MaterialTheme.typography.titleSmall)
                                Text(
                                    stringResource(R.string.settings_comb_motion_hint),
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            Switch(
                                checked = appearance.combMotion,
                                onCheckedChange = { on -> onAppearance { it.copy(combMotion = on) } },
                                colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                                modifier = Modifier.semantics { contentDescription = combTitle },
                            )
                        }
                    }
                    if (appearance.theme == "graphite" && appearance.mode != "light") {
                        SettingRowDivider()
                        val amoledTitle = stringResource(R.string.settings_amoled)
                        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                            Column(Modifier.weight(1f).padding(end = 12.dp)) {
                                Text(amoledTitle, style = MaterialTheme.typography.titleSmall)
                                Text(
                                    stringResource(R.string.settings_amoled_hint),
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            Switch(
                                checked = appearance.amoled,
                                onCheckedChange = { on -> onAppearance { it.copy(amoled = on) } },
                                colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                                modifier = Modifier.semantics { contentDescription = amoledTitle },
                            )
                        }
                    }
                    if (appearance.theme == "bloom" || appearance.theme == "glass") {
                        SettingRowDivider()
                        val artworkSync = appearance.seed == "artwork"
                        val artworkColorLabel = stringResource(R.string.settings_theme_artwork_color)
                        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                            Column(Modifier.weight(1f).padding(end = 12.dp)) {
                                Text(stringResource(R.string.settings_theme_artwork_color), style = MaterialTheme.typography.titleSmall)
                                Text(
                                    stringResource(R.string.settings_theme_artwork_body),
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            Switch(
                                checked = artworkSync,
                                onCheckedChange = { on ->
                                    onAppearance {
                                        it.copy(seed = if (on) "artwork" else Tokens.DEFAULT_SEED)
                                    }
                                },
                                colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                                modifier = Modifier.semantics { contentDescription = artworkColorLabel },
                            )
                        }
                        if (!artworkSync && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                            SettingRowDivider()
                            val dynamicColorTitle = stringResource(R.string.settings_dynamic_color)
                            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                                Column(Modifier.weight(1f).padding(end = 12.dp)) {
                                    Text(dynamicColorTitle, style = MaterialTheme.typography.titleSmall)
                                    Text(
                                        stringResource(R.string.settings_dynamic_color_hint),
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                                Switch(
                                    checked = appearance.dynamicColor,
                                    onCheckedChange = { on -> onAppearance { it.copy(dynamicColor = on) } },
                                    colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                                    modifier = Modifier.semantics { contentDescription = dynamicColorTitle },
                                )
                            }
                        }
                        if (!artworkSync) {
                            SettingRowDivider()
                            val blackSwatchSelected = (!appearance.dynamicColor || Build.VERSION.SDK_INT < Build.VERSION_CODES.S) && appearance.seed == "black"
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .horizontalScroll(rememberScrollState()),
                                horizontalArrangement = Arrangement.spacedBy(10.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Tokens.bloomSeeds.forEach { (name, seed) ->
                                    val isSelected = (!appearance.dynamicColor || Build.VERSION.SDK_INT < Build.VERSION_CODES.S) && appearance.seed == name
                                    val seedLabel = stringResource(bloomSeedLabel(name))
                                    val isBlackSeed = name == "black"
                                    val borderColor = when {
                                        isSelected -> MaterialTheme.colorScheme.onSurface
                                        isBlackSeed -> androidx.compose.ui.graphics.Color.White.copy(alpha = 0.28f)
                                        else -> MaterialTheme.colorScheme.outlineVariant
                                    }
                                    val borderWidth = when {
                                        isSelected -> 2.5.dp
                                        isBlackSeed -> 1.2.dp
                                        else -> 1.dp
                                    }
                                    androidx.compose.foundation.layout.Box(
                                        contentAlignment = Alignment.Center,
                                        modifier = Modifier
                                            .size(38.dp)
                                            .drawBehind {
                                                drawCircle(color = seed.color)
                                                val strokePx = borderWidth.toPx()
                                                drawCircle(
                                                    color = borderColor,
                                                    radius = (size.minDimension - strokePx) * 0.5f,
                                                    style = androidx.compose.ui.graphics.drawscope.Stroke(width = strokePx),
                                                )
                                            }
                                            .clickable {
                                                onAppearance {
                                                    it.copy(dynamicColor = false, seed = name)
                                                }
                                            }
                                            .semantics {
                                                role = Role.RadioButton
                                                selected = isSelected
                                                contentDescription = seedLabel
                                            },
                                    ) {
                                        if (isSelected) {
                                            Icon(
                                                painter = painterResource(NectarIcons.CheckLight),
                                                contentDescription = null,
                                                tint = if (isBlackSeed) androidx.compose.ui.graphics.Color.White else androidx.compose.ui.graphics.Color.Black,
                                                modifier = Modifier.size(NectarIconSize.Sm),
                                            )
                                        }
                                    }
                                }

                                // Compact inline AMOLED toggle pill inside the swatch row when Black seed is selected
                                if (blackSwatchSelected) {
                                    val amoledLabel = stringResource(R.string.settings_amoled)
                                    Surface(
                                        shape = RoundedCornerShape(20.dp),
                                        color = MaterialTheme.colorScheme.surfaceContainerHigh,
                                        border = BorderStroke(
                                            1.dp,
                                            if (appearance.amoled) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant,
                                        ),
                                        modifier = Modifier.height(38.dp),
                                    ) {
                                        Row(
                                            modifier = Modifier.padding(start = 12.dp, end = 6.dp),
                                            verticalAlignment = Alignment.CenterVertically,
                                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                                        ) {
                                            Text(
                                                text = "AMOLED",
                                                style = MaterialTheme.typography.labelMedium,
                                                color = if (appearance.amoled) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                                            )
                                            Switch(
                                                checked = appearance.amoled,
                                                onCheckedChange = { on -> onAppearance { it.copy(amoled = on) } },
                                                colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                                                modifier = Modifier
                                                    .graphicsLayer {
                                                        scaleX = 0.76f
                                                        scaleY = 0.76f
                                                    }
                                                    .semantics { contentDescription = amoledLabel },
                                            )
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        if (showDevices) {
            item(key = "devices", contentType = "section") {
                Section(
                    title = stringResource(R.string.settings_devices),
                    highlighted = pulsingSectionKey == "devices",
                ) {
                    val context = LocalContext.current
                    OwnNameSetting()
                    state.devices.forEachIndexed { index, device ->
                        SettingRowDivider()
                        Column(verticalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
                            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                                Column(Modifier.weight(1f).padding(end = 12.dp)) {
                                    Text(device.name, style = MaterialTheme.typography.titleSmall)
                                    val dotColor = if (device.online) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outline
                                    Row(
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                                    ) {
                                        Spacer(
                                            modifier = Modifier
                                                .size(8.dp)
                                                .drawBehind { drawCircle(dotColor) },
                                        )
                                        Text(
                                            stringResource(if (device.online) R.string.connected else R.string.not_connected),
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                    }
                                }
                                OutlinedButton(onClick = { confirmUnpair = device }) { Text(stringResource(R.string.action_unpair)) }
                            }
                            val storageToggleTitle = stringResource(R.string.storage_pc_toggle)
                            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                                Column(Modifier.weight(1f).padding(end = 12.dp)) {
                                    Text(storageToggleTitle, style = MaterialTheme.typography.bodyMedium)
                                    Text(
                                        stringResource(R.string.storage_pc_toggle_hint),
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                                Switch(
                                    checked = device.storageEnabled,
                                    onCheckedChange = { enabled ->
                                        onSetStorageEnabled(device.id, enabled)
                                        if (enabled && !state.storageAllFilesAccess && state.storageSafFolders.isEmpty()) {
                                            runCatching { context.startActivity(PhoneStorage.allFilesAccessIntent(context)) }
                                        }
                                    },
                                    colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                                    modifier = Modifier.semantics { contentDescription = storageToggleTitle },
                                )
                            }
                            // Another phone using this one as its touchpad target (#651): off until allowed.
                            if (device.isAndroid) {
                                val controlTitle = stringResource(R.string.device_control_toggle)
                                val controlCore = (context.applicationContext as app.nectarlink.android.NectarlinkApplication).core
                                Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                                    Column(Modifier.weight(1f).padding(end = 12.dp)) {
                                        Text(controlTitle, style = MaterialTheme.typography.bodyMedium)
                                        Text(
                                            stringResource(R.string.device_control_toggle_hint, device.name),
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                    }
                                    Switch(
                                        checked = device.controlAllowed,
                                        onCheckedChange = { controlCore.setControlAllowed(device.id, it) },
                                        colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                                        modifier = Modifier.semantics { contentDescription = controlTitle },
                                    )
                                }
                            }
                            if (!device.isAndroid) {
                                val micToggleTitle = stringResource(R.string.mic_pc_toggle)
                                Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                                    Column(Modifier.weight(1f).padding(end = 12.dp)) {
                                        Text(micToggleTitle, style = MaterialTheme.typography.bodyMedium)
                                        Text(
                                            stringResource(
                                                if (device.id in startWithoutAsking) R.string.mic_pc_toggle_hint_auto else R.string.mic_pc_toggle_hint,
                                            ),
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                    }
                                    Switch(
                                        checked = device.micEnabled,
                                        onCheckedChange = { enabled -> onSetMicEnabled(device.id, enabled) },
                                        colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                                        modifier = Modifier.semantics { contentDescription = micToggleTitle },
                                    )
                                }
                                if (app.nectarlink.android.unlock.UnlockKeys.supported(context)) {
                                    val unlockTitle = stringResource(R.string.unlock_pc_toggle)
                                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                                        Column(Modifier.weight(1f).padding(end = 12.dp)) {
                                            Text(unlockTitle, style = MaterialTheme.typography.bodyMedium)
                                            Text(
                                                stringResource(R.string.unlock_pc_toggle_hint),
                                                style = MaterialTheme.typography.bodySmall,
                                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                            )
                                        }
                                        Switch(
                                            checked = device.unlockEnabled,
                                            onCheckedChange = { enabled -> onSetUnlockEnabled(device.id, enabled) },
                                            colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                                            modifier = Modifier.semantics { contentDescription = unlockTitle },
                                        )
                                    }
                                    // Android opens the fingerprint prompt from the background only for
                                    // apps that may show over other apps; without it, a notification to tap.
                                    var promptsDirectly by remember { mutableStateOf(Settings.canDrawOverlays(context)) }
                                    androidx.lifecycle.compose.LifecycleResumeEffect(Unit) {
                                        promptsDirectly = Settings.canDrawOverlays(context)
                                        onPauseOrDispose { }
                                    }
                                    // Not on Play, which doesn't let it show over other apps.
                                    if (device.unlockEnabled && !promptsDirectly && !BuildConfig.PLAY) {
                                        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                                            Text(
                                                stringResource(R.string.unlock_prompt_directly_hint),
                                                style = MaterialTheme.typography.bodySmall,
                                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                                modifier = Modifier.weight(1f).padding(end = 12.dp),
                                            )
                                            TextButton(onClick = {
                                                runCatching {
                                                    context.startActivity(
                                                        Intent(
                                                            Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
                                                            Uri.parse("package:${context.packageName}"),
                                                        ),
                                                    )
                                                }
                                            }) { Text(stringResource(R.string.unlock_prompt_directly_action)) }
                                        }
                                    }
                                }
                                val autoStartTitle = stringResource(R.string.start_without_asking_toggle)
                                // Not in the Play build: the camera and microphone wait for a tap on the phone there.
                                if (PcAutoStart.available) Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                                    Column(Modifier.weight(1f).padding(end = 12.dp)) {
                                        Text(autoStartTitle, style = MaterialTheme.typography.bodyMedium)
                                        Text(
                                            stringResource(R.string.start_without_asking_hint),
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                    }
                                    Switch(
                                        checked = device.id in startWithoutAsking,
                                        onCheckedChange = { on -> onSetStartWithoutAsking(device.id, on) },
                                        colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                                        modifier = Modifier.semantics { contentDescription = autoStartTitle },
                                    )
                                }
                                val mirrorAsk by app.nectarlink.android.mirror.MirrorAsk.pcs(context).collectAsStateWithLifecycle()
                                val mirrorAskTitle = stringResource(R.string.mirror_ask_toggle)
                                Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                                    Column(Modifier.weight(1f).padding(end = 12.dp)) {
                                        Text(mirrorAskTitle, style = MaterialTheme.typography.bodyMedium)
                                        Text(
                                            stringResource(R.string.mirror_ask_hint),
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                    }
                                    Switch(
                                        checked = device.id in mirrorAsk,
                                        onCheckedChange = { on -> app.nectarlink.android.mirror.MirrorAsk.set(context, device.id, on) },
                                        colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                                        modifier = Modifier.semantics { contentDescription = mirrorAskTitle },
                                    )
                                }
                                // Clearing and turning apps off from this PC (#762): off until the user says.
                                // Not in the Play build, where a PC doesn't look after other apps.
                                val manageApps by app.nectarlink.android.mirror.AppManage.pcs(context).collectAsStateWithLifecycle()
                                val manageAppsTitle = stringResource(R.string.manage_apps_toggle)
                                if (!BuildConfig.PLAY) Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                                    Column(Modifier.weight(1f).padding(end = 12.dp)) {
                                        Text(manageAppsTitle, style = MaterialTheme.typography.bodyMedium)
                                        Text(
                                            stringResource(R.string.manage_apps_hint),
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                    }
                                    Switch(
                                        checked = device.id in manageApps,
                                        onCheckedChange = { on -> app.nectarlink.android.mirror.AppManage.set(context, device.id, on) },
                                        colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                                        modifier = Modifier.semantics { contentDescription = manageAppsTitle },
                                    )
                                }
                                ProximitySection(
                                    device = device,
                                    settings = state.proximitySettings[device.id] ?: app.nectarlink.android.proximity.PROXIMITY_OFF,
                                    view = state.proximity[device.id],
                                    focused = proximityFocusPc == device.id,
                                    onFocused = onProximityFocused,
                                )
                            }
                            val linksTitle = stringResource(R.string.links_device_toggle)
                            val linksCore = (context.applicationContext as app.nectarlink.android.NectarlinkApplication).core
                            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                                Column(Modifier.weight(1f).padding(end = 12.dp)) {
                                    Text(linksTitle, style = MaterialTheme.typography.bodyMedium)
                                    Text(
                                        stringResource(R.string.links_device_toggle_hint, device.name),
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                                Switch(
                                    checked = device.linksAllowed,
                                    onCheckedChange = { linksCore.setLinksAllowed(device.id, it) },
                                    colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                                    modifier = Modifier.semantics { contentDescription = linksTitle },
                                )
                            }
                            val notShared by app.nectarlink.android.clipboard.ClipboardPeers.notShared(context).collectAsStateWithLifecycle()
                            val notAccepted by app.nectarlink.android.clipboard.ClipboardPeers.notAccepted(context).collectAsStateWithLifecycle()
                            val clipShareTitle = stringResource(R.string.clip_share_toggle)
                            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                                Column(Modifier.weight(1f).padding(end = 12.dp)) {
                                    Text(clipShareTitle, style = MaterialTheme.typography.bodyMedium)
                                    Text(
                                        stringResource(R.string.clip_share_hint),
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                                Switch(
                                    checked = device.id !in notShared,
                                    onCheckedChange = { on -> app.nectarlink.android.clipboard.ClipboardPeers.setShared(context, device.id, on) },
                                    colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                                    modifier = Modifier.semantics { contentDescription = clipShareTitle },
                                )
                            }
                            val clipAcceptTitle = stringResource(R.string.clip_accept_toggle)
                            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                                Column(Modifier.weight(1f).padding(end = 12.dp)) {
                                    Text(clipAcceptTitle, style = MaterialTheme.typography.bodyMedium)
                                    Text(
                                        stringResource(R.string.clip_accept_hint),
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                                Switch(
                                    checked = device.id !in notAccepted,
                                    onCheckedChange = { on -> onSetClipboardAccepted(device.id, on) },
                                    colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                                    modifier = Modifier.semantics { contentDescription = clipAcceptTitle },
                                )
                            }
                        }
                    }
                    FilledTonalButton(onClick = onPairNew) { Text(stringResource(R.string.action_pair_new)) }
                    SettingRowDivider()
                    val mobileDataTitle = stringResource(R.string.guide_away_title)
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                        Column(Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(mobileDataTitle, style = MaterialTheme.typography.titleSmall)
                            Text(
                                stringResource(R.string.settings_mobile_data_body),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Switch(
                            checked = state.awayMode,
                            onCheckedChange = onToggleAwayMode,
                            colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                            modifier = Modifier.semantics { contentDescription = mobileDataTitle },
                        )
                    }
                    FilledTonalButton(onClick = onOpenRelaySettings) {
                        Text(stringResource(R.string.relay_settings_title))
                    }
                    SettingRowDivider()
                    val usbOnlyTitle = stringResource(R.string.settings_usb_only_title)
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                        Column(Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(usbOnlyTitle, style = MaterialTheme.typography.titleSmall)
                            Text(
                                stringResource(R.string.settings_usb_only_body),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Switch(
                            checked = state.usbOnly,
                            onCheckedChange = onToggleUsbOnly,
                            colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                            modifier = Modifier.semantics { contentDescription = usbOnlyTitle },
                        )
                    }
                    SettingRowDivider()
                    // A PC reaches the phone over Bluetooth when nothing else does (#313).
                    val bluetoothTitle = stringResource(R.string.settings_bluetooth_link_title)
                    val askBluetooth = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
                        if (granted) onToggleBluetoothLink(true)
                    }
                    val bluetoothContext = LocalContext.current
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                        Column(Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(bluetoothTitle, style = MaterialTheme.typography.titleSmall)
                            Text(
                                stringResource(R.string.settings_bluetooth_link_body),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Switch(
                            checked = state.bluetoothLink,
                            onCheckedChange = { on ->
                                val permission = app.nectarlink.android.bluetooth.BluetoothLink.permission
                                if (on && permission != null &&
                                    !app.nectarlink.android.bluetooth.BluetoothLink.hasPermission(bluetoothContext)
                                ) {
                                    askBluetooth.launch(permission)
                                } else {
                                    onToggleBluetoothLink(on)
                                }
                            },
                            colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                            modifier = Modifier.semantics { contentDescription = bluetoothTitle },
                        )
                    }
                    SettingRowDivider()
                    ReconnectSettings()
                }
            }
        }

        if (showPermissions) {
            item(key = "notifications", contentType = "section") {
                Section(
                    title = stringResource(R.string.settings_notifications),
                    highlighted = pulsingSectionKey == "notifications",
                ) {
                    NotificationAccess(state.notificationAccess)
                    SettingRowDivider()
                    val quietTitle = stringResource(R.string.settings_quiet_while_using_pc)
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                        Column(Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(quietTitle, style = MaterialTheme.typography.titleSmall)
                            Text(
                                stringResource(R.string.settings_quiet_while_using_pc_hint),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Switch(
                            checked = quietWhileUsingPc,
                            onCheckedChange = onSetQuietWhileUsingPc,
                            colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                            modifier = Modifier.semantics { contentDescription = quietTitle },
                        )
                    }
                    SettingRowDivider()
                    RingSoundSetting()
                }
            }

            item(key = "control", contentType = "section") {
                Section(
                    title = stringResource(R.string.settings_control),
                    highlighted = pulsingSectionKey == "control",
                ) {
                    ControlAccess(state.inputAccess, state.assistBlocked)
                    // Builds that hide Assist while it's off (not Play, which always lists it).
                    if (!BuildConfig.PLAY) {
                        SettingRowDivider()
                        AssistAlwaysListedSetting()
                    }
                    SettingRowDivider()
                    HidePhoneKeyboardSetting()
                    if (!state.hideElevated) {
                        SettingRowDivider()
                        ElevatedAccess(state.harmonyNext)
                    }
                    // Google Play build: whether paired PCs get the installed apps list (asked first).
                    if (BuildConfig.PLAY) {
                        SettingRowDivider()
                        AppsListAccess(onAccessChanged)
                    }
                    // Not in the Play build made without them (BuildConfig.BANKING_PAUSE).
                    if (BuildConfig.BANKING_PAUSE) {
                        AssistOnDemandAccess(
                            state.hasElevatedCapability(NectarlinkServiceContract.CAP_INPUT_INJECTION),
                            state.hideElevated,
                        )
                        SettingRowDivider()
                        BankingPauseAccess(hideElevated = state.hideElevated)
                    }
                    SettingRowDivider()
                    DndAccess(state.dndAccess)
                    SettingRowDivider()
                    WriteSettingsAccess(
                        state.writeSettingsAccess ||
                            state.hasElevatedCapability(NectarlinkServiceContract.CAP_SYSTEM_TOGGLES),
                    )
                }
            }

            item(key = "background", contentType = "section") {
                Section(
                    title = stringResource(R.string.settings_background_title),
                    highlighted = pulsingSectionKey == "background",
                ) {
                    val runInBackgroundTitle = stringResource(R.string.settings_run_in_background)
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                        Column(Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(runInBackgroundTitle, style = MaterialTheme.typography.titleSmall)
                            Text(
                                stringResource(R.string.settings_run_in_background_hint),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Switch(
                            checked = backgroundServiceEnabled,
                            onCheckedChange = onToggleBackgroundService,
                            colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                            modifier = Modifier.semantics { contentDescription = runInBackgroundTitle },
                        )
                    }
                    SettingRowDivider()
                    val hideRecentsTitle = stringResource(R.string.settings_hide_from_recents)
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                        Column(Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(hideRecentsTitle, style = MaterialTheme.typography.titleSmall)
                            Text(
                                stringResource(R.string.settings_hide_from_recents_hint),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Switch(
                            checked = hideFromRecents,
                            onCheckedChange = onSetHideFromRecents,
                            colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                            modifier = Modifier.semantics { contentDescription = hideRecentsTitle },
                        )
                    }
                    SettingRowDivider()
                    BackgroundBatteryAccess(state.backgroundUnrestricted)
                    SettingRowDivider()
                    BatteryLimitsSetting()
                    SettingRowDivider()
                    CompanionWakeAccess(
                        associated = state.companionAssociated,
                        devices = state.devices,
                        onAccessChanged = onAccessChanged,
                    )
                }
            }

            item(key = "calls_contacts", contentType = "section") {
                Section(
                    title = stringResource(R.string.settings_calls_and_contacts),
                    highlighted = pulsingSectionKey == "calls_contacts",
                ) {
                    RuntimePermissionAccess(
                        title = stringResource(R.string.calls_title),
                        textOn = stringResource(R.string.calls_on),
                        textOff = stringResource(R.string.calls_off),
                        granted = state.callAccess,
                        permissions = PhoneCalls.permissions,
                        onAccessChanged = onAccessChanged,
                    )
                    SettingRowDivider()
                    RuntimePermissionAccess(
                        title = stringResource(R.string.contacts_title),
                        textOn = stringResource(R.string.contacts_on),
                        textOff = stringResource(R.string.contacts_off),
                        granted = state.contactsAccess,
                        permissions = PhoneContacts.permissions,
                        onAccessChanged = onAccessChanged,
                    )
                    SettingRowDivider()
                    RuntimePermissionAccess(
                        title = stringResource(R.string.sms_title),
                        textOn = stringResource(R.string.sms_on),
                        textOff = stringResource(R.string.sms_off),
                        granted = state.smsAccess,
                        permissions = PhoneSms.permissions,
                        onAccessChanged = onAccessChanged,
                    )
                }
            }

            item(key = "photos", contentType = "section") {
                Section(
                    title = stringResource(R.string.settings_photos),
                    highlighted = pulsingSectionKey == "photos",
                ) {
                    PhotosAccess(
                        granted = state.photoAccess,
                        partial = state.photoPartialAccess,
                        onAccessChanged = onAccessChanged,
                    )
                    SettingRowDivider()
                    StorageAccess(
                        allFiles = state.storageAllFilesAccess,
                        safFolders = state.storageSafFolders,
                        onAddSafFolder = onAddSafFolder,
                        onRemoveSafFolder = onRemoveSafFolder,
                    )
                    SettingRowDivider()
                    OpenSharedFilesSetting()
                    SettingRowDivider()
                    ReceivedFolderSetting()
                }
            }
        }

        if (showFeatures) {
            item(key = "clipboard", contentType = "section") {
                Section(
                    title = stringResource(R.string.settings_clipboard_title),
                    highlighted = pulsingSectionKey == "clipboard",
                ) {
                    val context = LocalContext.current
                    // Hidden only when the add-on covers Elevated; with Elevated on it says so here.
                    if (!state.hideElevated) {
                        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                            Column(Modifier.weight(1f).padding(end = 12.dp)) {
                                Text(stringResource(R.string.settings_background_clipboard_title), style = MaterialTheme.typography.titleSmall)
                                Text(
                                    if (state.elevated) {
                                        stringResource(R.string.settings_wireless_debugging_active)
                                    } else {
                                        stringResource(R.string.settings_wireless_debugging_hint)
                                    },
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            // Elevated's own section knows every way to start it.
                            if (state.elevated) {
                                OutlinedButton(onClick = { jumpToControl++ }) {
                                    Text(stringResource(R.string.action_manage))
                                }
                            } else {
                                Button(onClick = { jumpToControl++ }) {
                                    Text(stringResource(R.string.elevated_set_up))
                                }
                            }
                        }
                        SettingRowDivider()
                    }
                    var syncPasswords by remember { mutableStateOf(PhoneClipboard.syncPasswords(context)) }
                    val syncPasswordsTitle = stringResource(R.string.settings_clipboard_passwords)
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                        Column(Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(syncPasswordsTitle, style = MaterialTheme.typography.titleSmall)
                            Text(
                                stringResource(R.string.settings_clipboard_passwords_hint),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Switch(
                            checked = syncPasswords,
                            onCheckedChange = {
                                syncPasswords = it
                                PhoneClipboard.setSyncPasswords(context, it)
                            },
                            modifier = Modifier.semantics { contentDescription = syncPasswordsTitle },
                        )
                    }
                    SettingRowDivider()
                    ScreenshotClipboardSetting(onAccessChanged)
                    SettingRowDivider()
                    val suggestionsTitle = stringResource(R.string.settings_clipboard_suggestions)
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                        Column(Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(suggestionsTitle, style = MaterialTheme.typography.titleSmall)
                            Text(
                                stringResource(R.string.settings_clipboard_suggestions_hint),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Switch(
                            checked = suggestClipboardActions,
                            onCheckedChange = onSetSuggestClipboardActions,
                            colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                            modifier = Modifier.semantics { contentDescription = suggestionsTitle },
                        )
                    }
                }
            }

            item(key = "remote", contentType = "section") {
                Section(stringResource(R.string.settings_remote)) {
                    val sensitivityTitle = stringResource(R.string.settings_touchpad_sensitivity)
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                        Text(
                            sensitivityTitle,
                            style = MaterialTheme.typography.titleSmall,
                            modifier = Modifier.weight(1f),
                        )
                        Text(
                            stringResource(R.string.settings_touchpad_sensitivity_value, touchpadSensitivity),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Slider(
                        value = touchpadSensitivity,
                        onValueChange = onTouchpadSensitivity,
                        valueRange = 0.5f..2.5f,
                        modifier = Modifier.semantics { contentDescription = sensitivityTitle },
                    )
                    StylusSettings()
                    SettingRowDivider()
                    val pcMediaNotificationTitle = stringResource(R.string.settings_pc_media_notification)
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                        Column(Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(pcMediaNotificationTitle, style = MaterialTheme.typography.titleSmall)
                            Text(
                                stringResource(R.string.settings_pc_media_notification_hint),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Switch(
                            checked = pcMediaNotification,
                            onCheckedChange = onSetPcMediaNotification,
                            colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                            modifier = Modifier.semantics { contentDescription = pcMediaNotificationTitle },
                        )
                    }
                    SettingRowDivider()
                    val volumeKeysTitle = stringResource(R.string.settings_volume_keys_control_pc)
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                        Column(Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(
                                volumeKeysTitle,
                                style = MaterialTheme.typography.titleSmall,
                                color = if (pcMediaNotification) {
                                    MaterialTheme.colorScheme.onSurface
                                } else {
                                    MaterialTheme.colorScheme.onSurface.copy(alpha = 0.38f)
                                },
                            )
                            Text(
                                stringResource(R.string.settings_volume_keys_control_pc_hint),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant.copy(
                                    alpha = if (pcMediaNotification) 1f else 0.38f,
                                ),
                            )
                        }
                        Switch(
                            checked = volumeKeysControlPc && pcMediaNotification,
                            enabled = pcMediaNotification,
                            onCheckedChange = onSetVolumeKeysControlPc,
                            colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                            modifier = Modifier.semantics { contentDescription = volumeKeysTitle },
                        )
                    }
                    SettingRowDivider()
                    // #321: more buffer survives a busy Wi-Fi, less is closer to live.
                    Text(stringResource(R.string.settings_pc_sound_buffer), style = MaterialTheme.typography.titleSmall)
                    Text(
                        stringResource(R.string.settings_pc_sound_buffer_hint),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Choice(
                        options = listOf(
                            "40" to stringResource(R.string.settings_buffer_low),
                            "100" to stringResource(R.string.settings_buffer_medium),
                            "200" to stringResource(R.string.settings_buffer_high),
                        ),
                        selected = pcSoundBufferMs.toString(),
                        onSelect = { onSetPcSoundBufferMs(it.toInt()) },
                    )
                }
            }

            item(key = "screen", contentType = "section") {
                Section(
                    title = stringResource(R.string.remote_mode_screen),
                    highlighted = pulsingSectionKey == "screen",
                ) {
                    PcMirrorResolutionChoices(screenResolution, onScreenResolution)
                    SettingRowDivider()
                    PcMirrorFrameRateChoices(screenFrameRate, onScreenFrameRate)
                }
            }

            item(key = "localsend", contentType = "section") {
                Section(
                    title = stringResource(R.string.settings_localsend_title),
                    highlighted = pulsingSectionKey == "localsend",
                ) {
                    val localsendTitle = stringResource(R.string.settings_localsend_title)
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                        Column(Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(localsendTitle, style = MaterialTheme.typography.titleSmall)
                            Text(
                                stringResource(R.string.settings_localsend_subtitle),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Switch(
                            checked = state.localsendEnabled,
                            onCheckedChange = onToggleLocalSend,
                            colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                            modifier = Modifier.semantics { contentDescription = localsendTitle },
                        )
                    }
                }
            }

            item(key = "data_storage", contentType = "section") {
                Section(
                    title = stringResource(R.string.settings_data_storage_title),
                    highlighted = pulsingSectionKey == "data_storage",
                ) {
                    // 1. Notification history
                    Column(Modifier.fillMaxWidth()) {
                        Text(stringResource(R.string.data_notifications_title), style = MaterialTheme.typography.titleSmall)
                        Text(
                            stringResource(R.string.data_notifications_subtitle),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    SettingRowDivider()

                    // 2. Clipboard history
                    val clipboardHistoryTitle = stringResource(R.string.data_clipboard_title)
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                        Column(Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(clipboardHistoryTitle, style = MaterialTheme.typography.titleSmall)
                            Text(
                                stringResource(R.string.data_clipboard_subtitle),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                            if (state.clipboardHistory.isNotEmpty()) {
                                Text(
                                    pluralStringResource(
                                        R.plurals.data_clipboard_count,
                                        state.clipboardHistory.size,
                                        state.clipboardHistory.size,
                                    ),
                                    style = MaterialTheme.typography.labelMedium,
                                    color = MaterialTheme.colorScheme.primary,
                                    modifier = Modifier.padding(top = 2.dp),
                                )
                            }
                        }
                        Switch(
                            checked = state.clipboardHistoryEnabled,
                            onCheckedChange = onSetClipboardHistoryEnabled,
                            colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                            modifier = Modifier.semantics { contentDescription = clipboardHistoryTitle },
                        )
                    }
                    if (state.clipboardHistory.isNotEmpty()) {
                        OutlinedButton(onClick = onClearClipboardHistory) {
                            Text(stringResource(R.string.data_action_clear))
                        }
                    }
                    SettingRowDivider()

                    // 3. Timeline
                    Text(stringResource(R.string.data_timeline_title), style = MaterialTheme.typography.titleSmall)
                    Text(
                        stringResource(R.string.data_timeline_subtitle),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Choice(
                        listOf(
                            "30" to stringResource(R.string.timeline_retention_30d),
                            "90" to stringResource(R.string.timeline_retention_90d),
                            "365" to stringResource(R.string.timeline_retention_1y),
                            "0" to stringResource(R.string.timeline_retention_all),
                        ),
                        state.timelineRetentionDays.toString(),
                    ) { value -> value.toUIntOrNull()?.let(onSetTimelineRetentionDays) }
                    if (state.timeline.isNotEmpty() || state.timelineTotal > 0u) {
                        OutlinedButton(onClick = onClearTimeline) {
                            Text(stringResource(R.string.data_action_clear))
                        }
                    }
                    SettingRowDivider()

                    // 4. Message cache
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                        Column(Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(stringResource(R.string.data_messages_title), style = MaterialTheme.typography.titleSmall)
                            Text(
                                stringResource(R.string.data_messages_subtitle),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        if (state.cachedMmsFiles > 0) {
                            OutlinedButton(onClick = onClearMessageCache) {
                                Text(stringResource(R.string.data_action_clear))
                            }
                        }
                    }
                    SettingRowDivider()

                    // 5. Photo thumbnails & camera cache
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                        Column(Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(stringResource(R.string.data_photos_title), style = MaterialTheme.typography.titleSmall)
                            Text(
                                stringResource(R.string.data_photos_subtitle),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        if (state.cachedPhotoFiles > 0) {
                            OutlinedButton(onClick = onClearPhotoCache) {
                                Text(stringResource(R.string.data_action_clear))
                            }
                        }
                    }
                    SettingRowDivider()

                    // 6. Received-file history
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                        Column(Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(stringResource(R.string.data_received_files_title), style = MaterialTheme.typography.titleSmall)
                            Text(
                                stringResource(R.string.data_received_files_subtitle),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        if (state.receivedFileRecords > 0 || state.transfers.isNotEmpty()) {
                            OutlinedButton(onClick = onClearReceivedFileHistory) {
                                Text(stringResource(R.string.data_action_clear))
                            }
                        }
                    }
                    SettingRowDivider()

                    // 7. Clear everything
                    Text(
                        stringResource(R.string.data_clear_everything_hint),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    OutlinedButton(onClick = { confirmClearEverything = true }) {
                        Text(stringResource(R.string.data_clear_everything_button))
                    }
                }
            }
        }

        if (showFeatures) {
            item(key = "about", contentType = "section") {
                Section(stringResource(R.string.settings_about)) {
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                        Column(Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(stringResource(R.string.guide_title), style = MaterialTheme.typography.titleSmall)
                            Text(
                                stringResource(R.string.settings_guide_card_body),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        FilledTonalButton(onClick = onOpenFeaturesGuide) {
                            Text(stringResource(R.string.clip_action_open))
                        }
                    }
                    SettingRowDivider()
                    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                        Column(Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(stringResource(R.string.guide_open_walkthrough), style = MaterialTheme.typography.titleSmall)
                            Text(
                                stringResource(R.string.settings_walkthrough_body),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        OutlinedButton(onClick = onOpenWalkthrough) {
                            Text(stringResource(R.string.clip_action_open))
                        }
                    }
                    SettingRowDivider()
                    Text(stringResource(R.string.about_version, BuildConfig.VERSION_NAME), style = MaterialTheme.typography.bodyMedium)
                    CheckForUpdates(updater)
                    SettingRowDivider()
                    DailyCountRow()
                    // The website's privacy page: the Google Play build links it (Play asks for it in the app).
                    if (app.nectarlink.android.ui.Link.PRIVACY.url.isNotEmpty()) {
                        val context = LocalContext.current
                        SettingRowDivider()
                        CommunityRow(
                            title = stringResource(R.string.disclosure_privacy_policy),
                            body = stringResource(R.string.settings_privacy_body),
                            action = stringResource(R.string.clip_action_open),
                        ) { app.nectarlink.android.ui.Link.open(context, app.nectarlink.android.ui.Link.PRIVACY) }
                    }
                }
            }
            // Community: Discord, news, the code and support, side by side.
            item(key = "support", contentType = "section") {
                val context = LocalContext.current
                Section(stringResource(R.string.community_title)) {
                    CommunityRow(
                        title = stringResource(R.string.community_discord_title),
                        // The Play build's doesn't promise early builds (they're GitHub's).
                        body = stringResource(if (BuildConfig.PLAY) R.string.community_discord_body_play else R.string.community_discord_body),
                        action = stringResource(R.string.clip_action_open),
                    ) { app.nectarlink.android.ui.Link.open(context, app.nectarlink.android.ui.Link.DISCORD) }
                    SettingRowDivider()
                    CommunityRow(
                        title = stringResource(R.string.community_x_title),
                        body = stringResource(R.string.community_x_body),
                        action = stringResource(R.string.clip_action_open),
                    ) { app.nectarlink.android.ui.Link.open(context, app.nectarlink.android.ui.Link.X) }
                    // The code (with its APKs) and donations aren't linked from the Play build.
                    if (!BuildConfig.PLAY) {
                        SettingRowDivider()
                        CommunityRow(
                            title = stringResource(R.string.community_github_title),
                            body = stringResource(R.string.community_github_body),
                            action = stringResource(R.string.clip_action_open),
                        ) { app.nectarlink.android.ui.Link.open(context, app.nectarlink.android.ui.Link.REPO) }
                        SettingRowDivider()
                        CommunityRow(
                            title = stringResource(R.string.support_title),
                            body = stringResource(R.string.support_body),
                            action = stringResource(R.string.support_action),
                        ) { app.nectarlink.android.ui.Link.open(context, app.nectarlink.android.ui.Link.DONATE) }
                    }
                    SettingRowDivider()
                    CommunityRow(
                        title = stringResource(R.string.report_title),
                        body = stringResource(R.string.report_entry_body),
                        action = stringResource(R.string.clip_action_open),
                    ) { onReportProblem() }
                }
            }
        }
    }

    if (confirmQuit) {
        AlertDialog(
            onDismissRequest = { confirmQuit = false },
            containerColor = glassModalContainerColor(),
            title = { Text(stringResource(R.string.app_quit_confirm_title)) },
            text = { Text(stringResource(R.string.app_quit_confirm_text)) },
            confirmButton = {
                TextButton(onClick = { confirmQuit = false; onQuitApp() }) {
                    Text(stringResource(R.string.app_quit_confirm_action))
                }
            },
            dismissButton = {
                TextButton(onClick = { confirmQuit = false }) { Text(stringResource(R.string.action_cancel)) }
            },
        )
    }

    confirmUnpair?.let { device ->
        AlertDialog(
            onDismissRequest = { confirmUnpair = null },
            containerColor = glassModalContainerColor(),
            title = { Text(stringResource(R.string.unpair_title, device.name)) },
            text = { Text(stringResource(R.string.unpair_text)) },
            confirmButton = {
                TextButton(onClick = { onUnpair(device.id); confirmUnpair = null }) {
                    Text(stringResource(R.string.action_unpair))
                }
            },
            dismissButton = {
                TextButton(onClick = { confirmUnpair = null }) { Text(stringResource(R.string.action_cancel)) }
            },
        )
    }

    if (pickLanguage && AppLanguage.supported) {
        val context = LocalContext.current
        val language = remember { AppLanguage.current(context) }
        AlertDialog(
            onDismissRequest = { pickLanguage = false },
            containerColor = glassModalContainerColor(),
            title = { Text(stringResource(R.string.settings_language)) },
            text = {
                Column {
                    AppLanguage.languages.forEach { (tag, name) ->
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            modifier = Modifier
                                .fillMaxWidth()
                                .selectable(selected = tag == language, role = Role.RadioButton) {
                                    pickLanguage = false
                                    AppLanguage.set(context, tag)
                                }
                                .padding(vertical = 12.dp),
                        ) {
                            RadioButton(selected = tag == language, onClick = null)
                            Spacer(Modifier.width(12.dp))
                            Text(name, style = MaterialTheme.typography.bodyLarge)
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { pickLanguage = false }) { Text(stringResource(R.string.action_cancel)) }
            },
        )
    }

    if (confirmClearEverything) {
        AlertDialog(
            onDismissRequest = { confirmClearEverything = false },
            containerColor = glassModalContainerColor(),
            title = { Text(stringResource(R.string.data_clear_everything_dialog_title)) },
            text = { Text(stringResource(R.string.data_clear_everything_dialog_body)) },
            confirmButton = {
                TextButton(onClick = {
                    onClearEverything()
                    confirmClearEverything = false
                }) {
                    Text(stringResource(R.string.data_clear_everything_confirm))
                }
            },
            dismissButton = {
                TextButton(onClick = { confirmClearEverything = false }) {
                    Text(stringResource(R.string.action_cancel))
                }
            },
        )
    }
}

private tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is android.content.ContextWrapper -> baseContext.findActivity()
    else -> null
}

private fun openAppInfoSettings(context: Context) {
    runCatching {
        context.startActivity(
            Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null))
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }
}

/** Shizuku's app, where it's started and where NectarLink is allowed. */
private fun openShizuku(context: Context) {
    context.packageManager.getLaunchIntentForPackage(ShizukuElevated.PACKAGE)
        ?.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        ?.let { runCatching { context.startActivity(it) } }
}

private fun openDeveloperOptionsSettings(context: Context) {
    val devIntent = Intent(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    if (runCatching { context.startActivity(devIntent) }.isFailure) {
        runCatching {
            context.startActivity(Intent(Settings.ACTION_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        }
    }
}

/**
 * Notification access, which mirroring needs. Android shows the switch in
 * its own settings; sideloaded apps on Android 13+ must first be allowed
 * "restricted settings" there.
 */
@Composable
private fun NotificationAccess(granted: Boolean) {
    val context = LocalContext.current
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(stringResource(R.string.notifications_title), style = MaterialTheme.typography.titleSmall)
            Text(
                stringResource(if (granted) R.string.notifications_on else R.string.notifications_off),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        val open = { Disclosures.before(context, Disclosures.Kind.Notifications) { runCatching { context.startActivity(NotificationListener.settingsIntent(context)) } } }
        if (granted) {
            OutlinedButton(onClick = open) { Text(stringResource(R.string.action_manage)) }
        } else {
            Button(onClick = open) { Text(stringResource(R.string.action_allow)) }
        }
    }
    if (!granted && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
            Text(
                stringResource(R.string.notifications_restricted),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.weight(1f),
            )
            TextButton(onClick = { openAppInfoSettings(context) }) { Text(stringResource(R.string.action_app_info)) }
        }
    }
}

/** Unrestricted background execution and OEM-specific battery settings. */
@Composable
private fun BackgroundBatteryAccess(unrestricted: Boolean) {
    val context = LocalContext.current
    val oemGuide = BackgroundAccess.oemGuideResId()?.let { stringResource(it) }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
            Column(Modifier.weight(1f).padding(end = 12.dp)) {
                Text(stringResource(R.string.background_title), style = MaterialTheme.typography.titleSmall)
                Text(
                    stringResource(if (unrestricted) R.string.background_on else R.string.background_text),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            if (!unrestricted) {
                Button(onClick = {
                    runCatching { context.startActivity(BackgroundAccess.requestIntent(context)) }
                }) {
                    Text(stringResource(R.string.action_allow))
                }
            } else {
                OutlinedButton(onClick = { BackgroundAccess.openOemSettings(context) }) {
                    Text(stringResource(R.string.battery_open_oem_settings))
                }
            }
        }
        if (oemGuide != null) {
            Text(
                oemGuide,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (!unrestricted) {
            OutlinedButton(onClick = { BackgroundAccess.openOemSettings(context) }) {
                Text(stringResource(R.string.battery_open_oem_settings))
            }
        }
    }
}

/** Companion Device Manager association for waking when a PC BLE beacon is nearby. */
@Composable
private fun CompanionWakeAccess(
    associated: Boolean,
    devices: List<Device>,
    onAccessChanged: () -> Unit,
) {
    val context = LocalContext.current
    val chooserLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.StartIntentSenderForResult(),
    ) { result ->
        if (result.resultCode == Activity.RESULT_OK) {
            PcCompanion.startObservingPresence(context)
        }
        onAccessChanged()
    }
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(stringResource(R.string.companion_wake_title), style = MaterialTheme.typography.titleSmall)
            Text(
                stringResource(if (associated) R.string.companion_wake_on else R.string.companion_wake_off),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        val primaryPc = devices.firstOrNull { it.online } ?: devices.firstOrNull()
        val triggerAssociate = {
            val activity = context.findActivity()
            if (activity != null) {
                val core = (context.applicationContext as app.nectarlink.android.NectarlinkApplication).core
                // The PC broadcasts its beacon only while a phone asks for it.
                core.wantBeaconForSetup()
                PcCompanion.requestAssociation(
                    activity = activity,
                    pcName = primaryPc?.name ?: "PC",
                    pcDeviceId = primaryPc?.id,
                    beaconFrames = primaryPc?.let { core.peerBeaconFrames(it.id) }.orEmpty(),
                    beaconUuids = primaryPc?.let { core.peerBeaconUuids(it.id) }.orEmpty(),
                    onResult = { onAccessChanged() },
                    onLauncherFallback = { sender ->
                        runCatching {
                            chooserLauncher.launch(IntentSenderRequest.Builder(sender).build())
                        }
                    },
                )
            }
        }
        if (associated) {
            OutlinedButton(onClick = triggerAssociate) {
                Text(stringResource(R.string.action_manage))
            }
        } else {
            Button(onClick = triggerAssociate) {
                Text(stringResource(R.string.companion_wake_associate))
            }
        }
    }
}

/** Do Not Disturb and silent ringer control from a PC. */
@Composable
private fun DndAccess(granted: Boolean) {
    val context = LocalContext.current
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(stringResource(R.string.dnd_access_title), style = MaterialTheme.typography.titleSmall)
            Text(
                stringResource(if (granted) R.string.dnd_access_on else R.string.dnd_access_off),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        val open = { runCatching { context.startActivity(PhoneToggles.dndSettingsIntent()) }.let {} }
        if (granted) {
            OutlinedButton(onClick = open) { Text(stringResource(R.string.action_manage)) }
        } else {
            Button(onClick = open) { Text(stringResource(R.string.action_allow)) }
        }
    }
}

/** Screen brightness control from a PC (Modify system settings, or Elevated). */
@Composable
private fun WriteSettingsAccess(granted: Boolean) {
    val context = LocalContext.current
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(stringResource(R.string.write_settings_title), style = MaterialTheme.typography.titleSmall)
            Text(
                stringResource(if (granted) R.string.write_settings_on else R.string.write_settings_off),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        val open = { runCatching { context.startActivity(PhoneToggles.writeSettingsIntent(context)) }.let {} }
        if (granted) {
            OutlinedButton(onClick = open) { Text(stringResource(R.string.action_manage)) }
        } else {
            Button(onClick = open) { Text(stringResource(R.string.action_allow)) }
        }
    }
}

/**
 * Control from the PC: NectarLink's accessibility service, turned on in
 * Android's settings. Where the system won't run it ([blocked], HarmonyOS 5
 * and later, #541), it says so and offers nothing to tap.
 */
@Composable
private fun ControlAccess(on: Boolean, blocked: Boolean) {
    val context = LocalContext.current
    val unavailable = blocked && !on
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(stringResource(R.string.control_title), style = MaterialTheme.typography.titleSmall)
            Text(
                stringResource(
                    when {
                        unavailable -> R.string.control_harmony_blocked
                        on -> R.string.control_on
                        else -> R.string.control_off
                    },
                ),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        val open = { Disclosures.before(context, Disclosures.Kind.Control) { InputService.openSettings(context) } }
        when {
            unavailable -> Unit
            on -> OutlinedButton(onClick = open) { Text(stringResource(R.string.action_manage)) }
            else -> Button(onClick = open) { Text(stringResource(R.string.action_allow)) }
        }
    }
    if (!on && !unavailable && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
            Text(
                stringResource(R.string.notifications_restricted),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.weight(1f).padding(end = 12.dp),
            )
            OutlinedButton(onClick = { openAppInfoSettings(context) }) { Text(stringResource(R.string.action_app_info)) }
        }
    }
}

/** Hides the phone's on-screen keyboard while a PC types on this phone (#921). */
@Composable
private fun HidePhoneKeyboardSetting() {
    val context = LocalContext.current
    val on by app.nectarlink.android.mirror.SoftKeyboardHider.enabled.collectAsStateWithLifecycle()
    val title = stringResource(R.string.settings_hide_phone_keyboard)
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(title, style = MaterialTheme.typography.titleSmall)
            Text(
                stringResource(R.string.settings_hide_phone_keyboard_hint),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Switch(
            checked = on,
            onCheckedChange = { app.nectarlink.android.mirror.SoftKeyboardHider.setEnabled(context, it) },
            colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
            modifier = Modifier.semantics { contentDescription = title },
        )
    }
}

/**
 * Keep Assist listed in Android's Accessibility settings while it's off
 * (#892). Off by default: NectarLink hides it then, for banking apps.
 */
@Composable
private fun AssistAlwaysListedSetting() {
    val context = LocalContext.current
    val on by app.nectarlink.android.mirror.AssistListing.alwaysListed.collectAsStateWithLifecycle()
    val title = stringResource(R.string.settings_assist_always_listed)
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(title, style = MaterialTheme.typography.titleSmall)
            Text(
                stringResource(R.string.settings_assist_always_listed_hint),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Switch(
            checked = on,
            onCheckedChange = { app.nectarlink.android.mirror.AssistListing.setAlwaysListed(context, it) },
            colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
            modifier = Modifier.semantics { contentDescription = title },
        )
    }
}

/**
 * Assist only while a PC uses the phone (#400): offered with Elevated, which
 * does everything else Assist would. Its own divider, since it may not show.
 */
@Composable
private fun AssistOnDemandAccess(elevatedRunning: Boolean, hideElevated: Boolean = false) {
    val context = LocalContext.current
    val on by app.nectarlink.android.banking.AssistOnDemand.enabled.collectAsStateWithLifecycle()
    if (!on && (hideElevated || (!elevatedRunning && !Elevated.isSetUp()))) return
    SettingRowDivider()
    val title = stringResource(R.string.settings_assist_on_demand)
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(title, style = MaterialTheme.typography.titleSmall)
            Text(
                stringResource(R.string.settings_assist_on_demand_hint),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Switch(
            checked = on,
            onCheckedChange = { app.nectarlink.android.banking.AssistOnDemand.setEnabled(context, it) },
            colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
            modifier = Modifier.semantics { contentDescription = title },
        )
    }
}

/**
 * Elevated through the phone's own wireless debugging: real touch and keys.
 * On HarmonyOS 5 and later ([harmonyNext], #541) none of its ways exist, so
 * unless it already runs, it says why and offers nothing to tap.
 */
@Composable
private fun ElevatedAccess(harmonyNext: Boolean) {
    val state by Elevated.state.collectAsStateWithLifecycle()
    // While it says Elevated runs, on coming back and now and then after,
    // the helper is asked whether it still answers (#528).
    val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
    val running = state == Elevated.State.Running
    androidx.compose.runtime.LaunchedEffect(running, lifecycle) {
        if (!running) return@LaunchedEffect
        lifecycle.repeatOnLifecycle(androidx.lifecycle.Lifecycle.State.RESUMED) {
            while (true) {
                Elevated.checkHelper()
                delay(HelperLiveness.WHILE_SHOWN_MS)
            }
        }
    }
    if (harmonyNext && state != Elevated.State.Running && state != Elevated.State.Starting) {
        Column(Modifier.fillMaxWidth()) {
            Text(stringResource(R.string.elevated_title), style = MaterialTheme.typography.titleSmall)
            Text(
                stringResource(R.string.elevated_harmony_unavailable),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        return
    }
    ElevatedSetup(state)
}

@Composable
private fun ElevatedSetup(state: Elevated.State) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var steps by remember { mutableStateOf(false) }
    val shizukuInstalled = remember { ShizukuElevated.installed(context) }
    val failure = (state as? Elevated.State.Failed)?.reason
    val shizukuFailure = failure == Elevated.Reason.ShizukuNotRunning ||
        failure == Elevated.Reason.ShizukuDenied || failure == Elevated.Reason.ShizukuRoot
    // Through Shizuku, the way back is in Shizuku's app, not Developer options.
    val viaShizuku = Elevated.usesShizuku() || shizukuFailure
    val methods = remember { ElevatedMethod.available(shizukuInstalled, Elevated.isRootAvailable()) }
    var method by remember {
        mutableStateOf(if (Elevated.usesShizuku()) ElevatedMethod.Shizuku else ElevatedMethod.WirelessDebugging)
    }
    fun setUp() {
        when (method) {
            ElevatedMethod.WirelessDebugging -> {
                Elevated.useWirelessDebugging()
                steps = true
            }
            ElevatedMethod.Shizuku -> scope.launch {
                if (!Elevated.setUpWithShizuku() && !ShizukuElevated.running()) openShizuku(context)
            }
            ElevatedMethod.Root -> scope.launch { Elevated.setUpWithRoot() }
        }
    }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
            Column(Modifier.weight(1f).padding(end = 12.dp)) {
                Text(stringResource(R.string.elevated_title), style = MaterialTheme.typography.titleSmall)
                Text(
                    stringResource(
                        when (state) {
                            Elevated.State.NotSetUp -> R.string.elevated_not_set_up
                            Elevated.State.Waiting ->
                                if (Elevated.usesShizuku()) R.string.elevated_shizuku_waiting else R.string.elevated_waiting
                            Elevated.State.Starting -> R.string.elevated_starting
                            Elevated.State.Running -> when {
                                Elevated.rootActive -> R.string.elevated_running_root
                                Elevated.shizukuActive -> R.string.elevated_running_shizuku
                                else -> R.string.elevated_running
                            }
                            is Elevated.State.Failed -> when (state.reason) {
                                Elevated.Reason.NotPaired -> R.string.elevated_not_paired
                                Elevated.Reason.RootDenied -> R.string.elevated_root_failed
                                Elevated.Reason.RootNoGroups -> R.string.elevated_root_no_groups
                                Elevated.Reason.ShizukuNotRunning -> R.string.elevated_shizuku_not_running
                                Elevated.Reason.ShizukuDenied -> R.string.elevated_shizuku_denied
                                Elevated.Reason.ShizukuRoot -> R.string.elevated_shizuku_root
                                else -> R.string.elevated_failed
                            }
                        },
                    ),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            when (state) {
                Elevated.State.NotSetUp, is Elevated.State.Failed -> Button(onClick = {
                    Disclosures.before(context, Disclosures.Kind.Elevated) { setUp() }
                }) {
                    Text(stringResource(R.string.elevated_set_up))
                }
                Elevated.State.Waiting -> Button(onClick = {
                    Disclosures.before(context, Disclosures.Kind.Elevated) {
                        // Picked another way while waiting for this one.
                        val waitingFor =
                            if (Elevated.usesShizuku()) ElevatedMethod.Shizuku else ElevatedMethod.WirelessDebugging
                        if (method != waitingFor) {
                            setUp()
                            return@before
                        }
                        scope.launch {
                            if (Elevated.usesShizuku()) {
                                if (!Elevated.start() && !ShizukuElevated.running()) openShizuku(context)
                                return@launch
                            }
                            PairingNotification.show(context)
                            if (!Elevated.tryAgain()) {
                                openDeveloperOptionsSettings(context)
                            }
                        }
                    }
                }) {
                    Text(stringResource(R.string.elevated_try_again))
                }
                Elevated.State.Running -> OutlinedButton(onClick = { scope.launch { Elevated.forget() } }) {
                    Text(stringResource(R.string.elevated_turn_off))
                }
                Elevated.State.Starting -> {}
            }
        }
        // Set up through Wireless debugging: whether NectarLink may turn it back on by
        // itself (on networks where it has worked), or leaves that to the user.
        if (Elevated.isSetUp() && !viaShizuku && !Elevated.rootActive && state != Elevated.State.Starting) {
            var turnsOn by remember { mutableStateOf(Elevated.turnsOnWirelessDebugging()) }
            val turnsOnTitle = stringResource(R.string.elevated_turn_on_wireless)
            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                Column(Modifier.weight(1f).padding(end = 12.dp)) {
                    Text(turnsOnTitle, style = MaterialTheme.typography.titleSmall)
                    Text(
                        stringResource(R.string.elevated_turn_on_wireless_hint),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Switch(
                    checked = turnsOn,
                    onCheckedChange = { on ->
                        turnsOn = on
                        Elevated.setTurnsOnWirelessDebugging(on)
                    },
                    colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
                    modifier = Modifier.semantics { contentDescription = turnsOnTitle },
                )
            }
        }
        if (state == Elevated.State.Waiting || state is Elevated.State.Failed) {
            // Wraps: two buttons don't fit side by side on every phone.
            @OptIn(androidx.compose.foundation.layout.ExperimentalLayoutApi::class)
            androidx.compose.foundation.layout.FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                if (viaShizuku && shizukuInstalled) {
                    OutlinedButton(onClick = { openShizuku(context) }) {
                        Text(stringResource(R.string.elevated_open_shizuku))
                    }
                } else {
                    OutlinedButton(onClick = {
                        PairingNotification.show(context)
                        openDeveloperOptionsSettings(context)
                    }) {
                        Text(stringResource(R.string.elevated_open_developer))
                    }
                    // Where the notification has no field for the code (#669).
                    OutlinedButton(onClick = {
                        runCatching { context.startActivity(PairingCodeActivity.intent(context)) }
                    }) {
                        Text(stringResource(R.string.elevated_pair_type_code))
                    }
                }
            }
        }
        // Shizuku and root only show when the phone has them, and nothing asks for
        // either until the user picks it and taps Set up. To change the way it
        // started, turn it off first.
        if (methods.size > 1 && state != Elevated.State.Running && state != Elevated.State.Starting) {
            Text(stringResource(R.string.elevated_start_with), style = MaterialTheme.typography.labelMedium)
            Choice(
                options = methods.map { option ->
                    option.name to stringResource(
                        when (option) {
                            ElevatedMethod.WirelessDebugging -> R.string.elevated_method_wireless
                            ElevatedMethod.Shizuku -> R.string.elevated_method_shizuku
                            ElevatedMethod.Root -> R.string.elevated_method_root
                        },
                    )
                },
                selected = method.name,
                onSelect = { picked -> method = ElevatedMethod.valueOf(picked) },
            )
            val hint = when (method) {
                ElevatedMethod.WirelessDebugging -> null
                ElevatedMethod.Shizuku -> R.string.elevated_shizuku_hint
                ElevatedMethod.Root -> R.string.elevated_root_hint
            }
            hint?.let {
                Text(
                    stringResource(it),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
    if (steps) {
        AlertDialog(
            onDismissRequest = { steps = false },
            title = { Text(stringResource(R.string.elevated_steps_title)) },
            // The Play build leaves Android's hidden one-time codes alone: its steps don't promise them.
            text = { Text(stringResource(if (BuildConfig.PLAY) R.string.elevated_steps_play else R.string.elevated_steps)) },
            confirmButton = {
                TextButton(onClick = {
                    steps = false
                    PairingNotification.show(context)
                    openDeveloperOptionsSettings(context)
                }) { Text(stringResource(R.string.elevated_open_developer)) }
            },
            dismissButton = {
                TextButton(onClick = { steps = false }) { Text(stringResource(R.string.action_cancel)) }
            },
        )
    }
}

@Composable
private fun RuntimePermissionAccess(
    title: String,
    textOn: String,
    textOff: String,
    granted: Boolean,
    permissions: Array<String>,
    onAccessChanged: () -> Unit,
) {
    val context = LocalContext.current
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { grants ->
        onAccessChanged()
        if (grants.values.none { it }) {
            openAppInfoSettings(context)
        }
    }
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(title, style = MaterialTheme.typography.titleSmall)
            Text(
                if (granted) textOn else textOff,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (granted) {
            OutlinedButton(onClick = { openAppInfoSettings(context) }) {
                Text(stringResource(R.string.action_manage))
            }
        } else {
            Button(onClick = { ask.launchDisclosed(context, permissions) }) { Text(stringResource(R.string.action_allow)) }
        }
    }
}

@Composable
private fun PhotosAccess(
    granted: Boolean,
    partial: Boolean,
    onAccessChanged: () -> Unit,
) {
    val context = LocalContext.current
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { grants ->
        onAccessChanged()
        if (grants.values.none { it }) {
            openAppInfoSettings(context)
        }
    }
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(stringResource(R.string.photos_title), style = MaterialTheme.typography.titleSmall)
            Text(
                stringResource(
                    when {
                        partial -> R.string.photos_partial
                        granted -> R.string.photos_on
                        else -> R.string.photos_off
                    },
                ),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        when {
            partial -> OutlinedButton(onClick = { ask.launchDisclosed(context, RecentPhotos.permissions) }) {
                Text(stringResource(R.string.action_select_photos))
            }
            granted -> OutlinedButton(onClick = { openAppInfoSettings(context) }) {
                Text(stringResource(R.string.action_manage))
            }
            else -> Button(onClick = { ask.launchDisclosed(context, RecentPhotos.permissions) }) {
                Text(stringResource(R.string.action_allow))
            }
        }
    }
}

@Composable
private fun StorageAccess(
    allFiles: Boolean,
    safFolders: List<String>,
    onAddSafFolder: (Uri) -> Unit,
    onRemoveSafFolder: (String) -> Unit,
) {
    val context = LocalContext.current
    val pickFolder = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        if (uri != null) onAddSafFolder(uri)
    }
    // The Play build has no All files access on Android 11 and later: only picked folders.
    val allFilesOffered = !BuildConfig.PLAY || Build.VERSION.SDK_INT < Build.VERSION_CODES.R
    if (allFilesOffered) Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(stringResource(R.string.storage_all_files_title), style = MaterialTheme.typography.titleSmall)
            Text(
                stringResource(if (allFiles) R.string.storage_all_files_on else R.string.storage_all_files_off),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        val open = { runCatching { context.startActivity(PhoneStorage.allFilesAccessIntent(context)) }.let {} }
        if (allFiles) {
            OutlinedButton(onClick = open) { Text(stringResource(R.string.action_manage)) }
        } else {
            Button(onClick = open) { Text(stringResource(R.string.action_allow)) }
        }
    }
    if (!allFiles) {
        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
            Column(Modifier.weight(1f).padding(end = 12.dp)) {
                Text(stringResource(R.string.storage_saf_title), style = MaterialTheme.typography.titleSmall)
                Text(
                    stringResource(R.string.storage_saf_hint),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            OutlinedButton(onClick = { pickFolder.launch(null) }) {
                Text(stringResource(R.string.storage_add_folder))
            }
        }
        safFolders.forEach { name ->
            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                Text(name, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
                TextButton(onClick = { onRemoveSafFolder(name) }) {
                    Text(stringResource(R.string.storage_remove_folder))
                }
            }
        }
    }
}

/**
 * The Stylus group of Control your PC, on a phone or tablet that has (or once
 * had) a stylus: whether it's the PC's pen, what its side button does, and how
 * hard it presses (#1247).
 */
@Composable
private fun StylusSettings() {
    val context = LocalContext.current
    val hasStylus = remember { hasStylus() }
    val shown = remember(hasStylus) { hasStylus || PcPenPrefs.wasStylusSeen(context) }
    LaunchedEffect(hasStylus) { if (hasStylus) PcPenPrefs.markStylusSeen(context) }
    if (!shown) return
    val prefs by remember(context) { PcPenPrefs.prefs(context) }.collectAsStateWithLifecycle()
    val airCommand = remember { hasAirCommand(context) }
    val usePenTitle = stringResource(R.string.settings_stylus_use_as_pen)
    val dimmed = if (prefs.useAsPen) 1f else 0.38f

    SettingRowDivider()
    Text(
        stringResource(R.string.settings_stylus),
        style = MaterialTheme.typography.labelLarge,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.semantics { heading() },
    )
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(usePenTitle, style = MaterialTheme.typography.titleSmall)
            Text(
                stringResource(R.string.settings_stylus_use_as_pen_hint),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Switch(
            checked = prefs.useAsPen,
            onCheckedChange = { PcPenPrefs.setUseAsPen(context, it) },
            colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
            modifier = Modifier.semantics { contentDescription = usePenTitle },
        )
    }
    Text(
        stringResource(R.string.settings_stylus_side_button),
        style = MaterialTheme.typography.titleSmall,
        color = MaterialTheme.colorScheme.onSurface.copy(alpha = dimmed),
    )
    StylusChoice(
        options = listOf(
            StylusSideButton.Pen to stringResource(R.string.settings_stylus_side_button_pen),
            StylusSideButton.Eraser to stringResource(R.string.settings_stylus_side_button_eraser),
        ),
        selected = prefs.sideButton,
        enabled = prefs.useAsPen,
        onSelect = { PcPenPrefs.setSideButton(context, it) },
    )
    if (airCommand) {
        Text(
            stringResource(R.string.settings_stylus_air_command),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = dimmed),
        )
    }
    Text(
        stringResource(R.string.settings_stylus_pressure_feel),
        style = MaterialTheme.typography.titleSmall,
        color = MaterialTheme.colorScheme.onSurface.copy(alpha = dimmed),
    )
    StylusChoice(
        options = listOf(
            PressureFeel.Soft to stringResource(R.string.settings_stylus_pressure_soft),
            PressureFeel.Normal to stringResource(R.string.settings_stylus_pressure_normal),
            PressureFeel.Firm to stringResource(R.string.settings_stylus_pressure_firm),
        ),
        selected = prefs.pressureFeel,
        enabled = prefs.useAsPen,
        onSelect = { PcPenPrefs.setPressureFeel(context, it) },
    )
}

/** A row of stylus choices, one picked, greyed out while the stylus is a finger. */
@Composable
private fun <T> StylusChoice(options: List<Pair<T, String>>, selected: T, enabled: Boolean, onSelect: (T) -> Unit) {
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
        options.forEachIndexed { index, (value, label) ->
            SegmentedButton(
                selected = value == selected,
                onClick = { onSelect(value) },
                enabled = enabled,
                shape = SegmentedButtonDefaults.itemShape(index, options.size),
            ) { Text(label) }
        }
    }
}

@Composable
private fun SettingRowDivider() {
    val isGlass = LocalGlassTheme.current
    HorizontalDivider(
        color = if (isGlass) {
            MaterialTheme.colorScheme.outlineVariant
        } else {
            MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.45f)
        },
    )
}

/** One row of Community: what it is, and a button that opens it. */
@Composable
private fun CommunityRow(title: String, body: String, action: String, onOpen: () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(title, style = MaterialTheme.typography.titleSmall)
            Text(
                body,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        FilledTonalButton(onClick = onOpen) { Text(action) }
    }
}

@Composable
private fun Section(
    title: String,
    highlighted: Boolean = false,
    content: @Composable () -> Unit,
) {
    val isGlass = LocalGlassTheme.current
    val scheme = MaterialTheme.colorScheme
    Column(
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            title,
            style = MaterialTheme.typography.labelLarge,
            color = if (highlighted) scheme.primary else scheme.onSurfaceVariant,
            modifier = Modifier.padding(start = 4.dp),
        )
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .liquidGlassCard(
                    cornerRadius = if (isGlass) 24.dp else 16.dp,
                    isGlass = isGlass,
                    baseColor = if (highlighted) scheme.secondaryContainer else scheme.surfaceContainer,
                    outlineColor = when {
                        highlighted -> scheme.primary
                        isGlass -> scheme.outlineVariant
                        else -> androidx.compose.ui.graphics.Color.Transparent
                    },
                )
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            content()
        }
    }
}

private fun bloomSeedLabel(seed: String?) = when (seed) {
    null -> R.string.settings_home_card_color_default
    "black" -> R.string.settings_seed_black
    "lavender" -> R.string.settings_seed_lavender
    "ocean" -> R.string.settings_seed_ocean
    "sage" -> R.string.settings_seed_sage
    else -> R.string.settings_seed_honey
}

@Composable
private fun HomeCardColorSetting(seed: String?, onSelect: (String?) -> Unit) {
    var expanded by remember { mutableStateOf(false) }
    var editingCustomColor by rememberSaveable { mutableStateOf(false) }
    val title = stringResource(R.string.settings_home_card_color)
    val customHex = normalizeHomeCardHex(seed)
    val current = customHex ?: stringResource(bloomSeedLabel(seed))
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(title, modifier = Modifier.weight(1f), style = MaterialTheme.typography.titleSmall)
        Box {
            OutlinedButton(
                onClick = { expanded = true },
                modifier = Modifier.semantics {
                    contentDescription = title
                    stateDescription = current
                },
            ) {
                Text(current)
            }
            DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
                (listOf(null) + Tokens.bloomSeeds.keys).forEach { option ->
                    val color = Tokens.bloomSeeds[option]?.color ?: MaterialTheme.colorScheme.primaryContainer
                    DropdownMenuItem(
                        text = { Text(stringResource(bloomSeedLabel(option))) },
                        leadingIcon = {
                            Surface(
                                modifier = Modifier.size(18.dp),
                                shape = CircleShape,
                                color = color,
                                border = BorderStroke(1.dp, MaterialTheme.colorScheme.outline),
                            ) {}
                        },
                        trailingIcon = { RadioButton(selected = option == seed, onClick = null) },
                        modifier = Modifier.semantics { selected = option == seed },
                        onClick = {
                            onSelect(option)
                            expanded = false
                        },
                    )
                }
                HorizontalDivider()
                DropdownMenuItem(
                    text = { Text(stringResource(R.string.settings_home_card_color_custom)) },
                    trailingIcon = { RadioButton(selected = customHex != null, onClick = null) },
                    modifier = Modifier.semantics { selected = customHex != null },
                    onClick = {
                        expanded = false
                        editingCustomColor = true
                    },
                )
            }
        }
    }

    if (editingCustomColor) {
        var input by rememberSaveable(customHex) { mutableStateOf(customHex.orEmpty()) }
        val hex = normalizeHomeCardHex(input)
        val preview = remember(hex) { customHomeCardColors(hex) }
        AlertDialog(
            onDismissRequest = { editingCustomColor = false },
            title = { Text(stringResource(R.string.settings_home_card_color_custom)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    OutlinedTextField(
                        value = input,
                        onValueChange = { input = it },
                        label = { Text(stringResource(R.string.settings_home_card_color_hex)) },
                        placeholder = { Text("#7C3AED") },
                        supportingText = { Text("#RRGGBB") },
                        singleLine = true,
                        isError = input.isNotBlank() && hex == null,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    if (preview != null) {
                        Surface(
                            color = preview.background,
                            contentColor = preview.ink,
                            shape = MaterialTheme.shapes.medium,
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Text(title, modifier = Modifier.padding(16.dp))
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(
                    enabled = hex != null,
                    onClick = {
                        onSelect(hex)
                        editingCustomColor = false
                    },
                ) { Text(stringResource(R.string.action_done)) }
            },
            dismissButton = {
                TextButton(onClick = { editingCustomColor = false }) { Text(stringResource(R.string.action_cancel)) }
            },
        )
    }
}

/** This phone's own name on the PCs it's paired with (#648). */
@Composable
private fun OwnNameSetting() {
    val context = LocalContext.current
    val core = (context.applicationContext as app.nectarlink.android.NectarlinkApplication).core
    val systemName = remember { app.nectarlink.android.core.systemDeviceName(context) }
    var given by remember { mutableStateOf(app.nectarlink.android.ui.Preferences.ownName(context)) }
    var editing by rememberSaveable { mutableStateOf(false) }
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier.fillMaxWidth().clickable { editing = true },
    ) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(stringResource(R.string.settings_own_name), style = MaterialTheme.typography.bodyMedium)
            Text(
                given.ifBlank { systemName },
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        TextButton(onClick = { editing = true }) { Text(stringResource(R.string.settings_own_name_change)) }
    }
    if (editing) {
        var input by rememberSaveable { mutableStateOf(given) }
        AlertDialog(
            onDismissRequest = { editing = false },
            title = { Text(stringResource(R.string.settings_own_name)) },
            text = {
                OutlinedTextField(
                    value = input,
                    onValueChange = { input = it.take(64) },
                    placeholder = { Text(systemName) },
                    supportingText = { Text(stringResource(R.string.settings_own_name_hint, systemName)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        given = input.trim()
                        core.setOwnName(given)
                        editing = false
                    },
                ) { Text(stringResource(R.string.action_done)) }
            },
            dismissButton = {
                TextButton(onClick = { editing = false }) { Text(stringResource(R.string.action_cancel)) }
            },
        )
    }
}

/** Whether a document handed off from a PC opens by itself (off by default). */
@Composable
private fun OpenSharedFilesSetting() {
    val context = LocalContext.current
    var enabled by remember { mutableStateOf(app.nectarlink.android.files.TransferNotifications.openSharedFiles(context)) }
    val title = stringResource(R.string.settings_open_shared_files)
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(title, style = MaterialTheme.typography.titleSmall)
            Text(
                stringResource(R.string.settings_open_shared_files_hint),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Switch(
            checked = enabled,
            onCheckedChange = {
                enabled = it
                app.nectarlink.android.files.TransferNotifications.setOpenSharedFiles(context, it)
            },
            colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
            modifier = Modifier.semantics { contentDescription = title },
        )
    }
}

@Composable
private fun ScreenshotClipboardSetting(onAccessChanged: () -> Unit) {
    val context = LocalContext.current
    var enabled by remember { mutableStateOf(PhoneClipboard.screenshotSyncSince(context) != Long.MAX_VALUE) }
    var hasAccess by remember { mutableStateOf(RecentPhotos.hasImageAccess(context)) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        hasAccess = RecentPhotos.hasImageAccess(context)
        onAccessChanged()
    }
    val title = stringResource(R.string.settings_clipboard_screenshots)
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(title, style = MaterialTheme.typography.titleSmall)
            Text(
                stringResource(R.string.settings_clipboard_screenshots_hint),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (enabled && !hasAccess) {
                TextButton(onClick = { ask.launchDisclosed(context, RecentPhotos.imagePermissions) }) {
                    Text(stringResource(R.string.action_allow))
                }
            }
        }
        Switch(
            checked = enabled,
            onCheckedChange = {
                enabled = it
                PhoneClipboard.setScreenshotSync(context, it)
                if (it && !hasAccess) ask.launchDisclosed(context, RecentPhotos.imagePermissions)
            },
            colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
            modifier = Modifier.semantics { contentDescription = title },
        )
    }
}

@Composable
private fun Label(text: String) {
    Text(text, style = MaterialTheme.typography.titleSmall)
}

/** The third language choice when it isn't a picked language: opens the list. */
private const val MORE_LANGUAGES = "more"

/** When the phone looks for its PCs by itself (#397). */
@Composable
private fun ReconnectSettings() {
    val core = (LocalContext.current.applicationContext as app.nectarlink.android.NectarlinkApplication).core
    var knownOnly by remember { mutableStateOf(core.reconnectKnownOnly) }
    var giveUp by remember { mutableStateOf(core.reconnectGiveUpMinutes) }
    var known by remember { mutableStateOf(core.reconnectKnownNetworks) }
    val knownTitle = stringResource(R.string.reconnect_known_only_title)
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(knownTitle, style = MaterialTheme.typography.titleSmall)
            Text(
                stringResource(R.string.reconnect_known_only_body),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (known > 0) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        pluralStringResource(R.plurals.reconnect_known_count, known, known),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    TextButton(onClick = {
                        core.forgetReconnectNetworks()
                        known = 0
                    }) { Text(stringResource(R.string.reconnect_forget)) }
                }
            }
        }
        Switch(
            checked = knownOnly,
            onCheckedChange = { on ->
                knownOnly = on
                core.setReconnectKnownOnly(on)
                known = core.reconnectKnownNetworks
            },
            colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
            modifier = Modifier.semantics { contentDescription = knownTitle },
        )
    }
    SettingRowDivider()
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(stringResource(R.string.reconnect_give_up_title), style = MaterialTheme.typography.titleSmall)
        Text(
            stringResource(R.string.reconnect_give_up_body),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Choice(
            options = app.nectarlink.android.core.ReconnectPolicy.GIVE_UP_CHOICES.map { minutes ->
                minutes.toString() to stringResource(giveUpLabel(minutes))
            },
            selected = giveUp.toString(),
            onSelect = { value ->
                val minutes = value.toIntOrNull() ?: 0
                giveUp = minutes
                core.setReconnectGiveUpMinutes(minutes)
            },
        )
    }
}

/** The label for a Stop looking after choice ([app.nectarlink.android.core.ReconnectPolicy.GIVE_UP_CHOICES]). */
@StringRes
internal fun giveUpLabel(minutes: Int): Int = when (minutes) {
    15 -> R.string.reconnect_give_up_15_min
    60 -> R.string.reconnect_give_up_1_hour
    240 -> R.string.reconnect_give_up_4_hours
    else -> R.string.reconnect_give_up_never_stop
}

/** A row of choices, one picked. */
@Composable
internal fun Choice(options: List<Pair<String, String>>, selected: String, onSelect: (String) -> Unit) {
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
        options.forEachIndexed { index, (value, label) ->
            SegmentedButton(
                selected = value == selected,
                onClick = { onSelect(value) },
                shape = SegmentedButtonDefaults.itemShape(index, options.size),
            ) { Text(label) }
        }
    }
}


/**
 * The Google Play build's switch for the installed apps list going to paired PCs:
 * Allow shows its disclosure first; Turn off stops it until allowed again.
 */
@Composable
private fun AppsListAccess(onAccessChanged: () -> Unit) {
    val context = LocalContext.current
    val remembered by Disclosures.rememberedKinds(context).collectAsStateWithLifecycle()
    val shared = remembered?.contains(Disclosures.Kind.Apps) == true
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(stringResource(R.string.disclosure_apps_title), style = MaterialTheme.typography.titleSmall)
            Text(
                stringResource(if (shared) R.string.apps_share_on else R.string.apps_share_off),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (shared) {
            OutlinedButton(onClick = {
                Disclosures.stopSharingApps(context)
                onAccessChanged()
            }) { Text(stringResource(R.string.action_stop_service)) }
        } else {
            Button(onClick = { Disclosures.shareApps(context) { onAccessChanged() } }) {
                Text(stringResource(R.string.action_allow))
            }
        }
    }
}

/** The anonymous daily count, on by default (off in the F-Droid build); off sends nothing (#534). */
@Composable
private fun DailyCountRow() {
    val context = LocalContext.current
    var on by remember { mutableStateOf(app.nectarlink.android.diag.Reports.dailyCountOn(context)) }
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(stringResource(R.string.settings_daily_count_title), style = MaterialTheme.typography.titleSmall)
            Text(
                stringResource(R.string.settings_daily_count_body),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Switch(
            checked = on,
            onCheckedChange = {
                on = it
                app.nectarlink.android.diag.Reports.setDailyCount(context, it)
            },
            colors = app.nectarlink.android.ui.theme.nectarSwitchColors(),
        )
    }
}
