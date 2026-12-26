// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.guide

import android.content.Context
import android.content.Intent
import android.provider.Settings
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.FilterChip
import androidx.compose.runtime.derivedStateOf
import app.nectarlink.android.ui.kit.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import app.nectarlink.android.ui.kit.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import app.nectarlink.android.ui.kit.LocalOnShow
import app.nectarlink.android.ui.kit.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import app.nectarlink.android.ui.kit.PAGE_MAX_WIDTH
import app.nectarlink.android.ui.kit.SearchBox
import app.nectarlink.android.ui.kit.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.calls.PhoneCalls
import app.nectarlink.android.core.BackgroundAccess
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.elevated.PairingNotification
import app.nectarlink.android.mirror.InputService
import app.nectarlink.android.notifications.NotificationListener
import app.nectarlink.android.photos.RecentPhotos
import app.nectarlink.android.sms.PhoneSms
import app.nectarlink.android.storage.PhoneStorage
import app.nectarlink.android.toggles.PhoneToggles
import app.nectarlink.android.ui.Disclosures
import app.nectarlink.android.ui.kit.nectarCard
import app.nectarlink.android.ui.kit.tileRadius
import app.nectarlink.android.ui.rememberNotificationRequest
import app.nectarlink.android.ui.askDisclosed
import app.nectarlink.android.ui.settings.SettingsTopBar
import app.nectarlink.android.ui.theme.LocalGlassTheme
import app.nectarlink.android.ui.theme.LocalGraphiteTheme
import app.nectarlink.android.ui.theme.bentoWell
import app.nectarlink.android.ui.theme.glassModalContainerColor
import kotlinx.coroutines.launch

/** A feature's card, its words read once. */
@androidx.compose.runtime.Immutable
private data class ResolvedGuideCard(
    val id: String,
    val title: String,
    val summary: String,
    val whereLine: String,
    val needsLine: String,
    val externalSteps: List<String>,
    val showMeTarget: GuideHighlightTarget?,
    val badge: FeatureLiveBadge?,
    val badgeText: String?,
    val fixAction: GuideFixAction?,
    val fixButtonLabel: String?,
)

/**
 * The features guide: what the app does, by area and with search, whether each works now, and
 * where it is in the app.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FeaturesGuideScreen(
    state: CoreState,
    onBack: () -> Unit,
    onShowMe: (GuideHighlightTarget) -> Unit,
    onOpenWalkthrough: () -> Unit,
    onPairNew: () -> Unit,
    onAccessChanged: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val requestNotifications = rememberNotificationRequest {
        scope.launch {
            Disclosures.startingElevated(context)
            if (Elevated.hasSystemService(context)) {
                Elevated.start()
            } else {
                PairingNotification.show(context)
                if (!Elevated.start()) openDevOptions(context)
            }
            onAccessChanged()
        }
    }
    var searchQuery by rememberSaveable { mutableStateOf("") }
    var selectedAreaId by rememberSaveable { mutableStateOf(FeatureArea.All.id) }
    var activeLearnMoreId by rememberSaveable { mutableStateOf<String?>(null) }

    val hasConnectedPc = state.devices.any { it.online }

    val selectedArea = remember(selectedAreaId) {
        FeatureArea.entries.firstOrNull { it.id == selectedAreaId } ?: FeatureArea.All
    }
    val filteredEntries = remember(context, selectedArea, searchQuery, state.hideElevated) {
        FeaturesGuideCatalog.filter(
            context = context,
            area = selectedArea,
            searchQuery = searchQuery,
            includeElevated = !state.hideElevated,
        )
    }
    // Only what a card's badge and button go by: the rest of the state changes many times a
    // second while something is on its way.
    val resolvedCards = remember(
        context,
        filteredEntries,
        hasConnectedPc,
        state.devices.isEmpty(),
        listOf(
            state.assistBlocked, state.backgroundUnrestricted, state.callAccess, state.dndAccess,
            state.elevated, state.elevatedOffered, state.hideElevated, state.inputAccess,
            state.notificationAccess, state.photoAccess, state.smsAccess, state.storageAllFilesAccess,
            state.storageSafFolders.isEmpty(), state.writeSettingsAccess, state.romServiceAvailable,
            state.romServiceCapabilities,
        ),
    ) {
        val res = context.resources
        filteredEntries.map { entry ->
            val badge = entry.evaluateBadge(state)
            val showBadge = hasConnectedPc ||
                badge is FeatureLiveBadge.NeedsPermission ||
                badge is FeatureLiveBadge.NeedsPowerLevel
            val badgeText = if (showBadge) {
                when (badge) {
                    is FeatureLiveBadge.Available -> res.getString(badge.labelRes)
                    is FeatureLiveBadge.NeedsPermission ->
                        res.getString(badge.labelRes, res.getString(badge.permissionNameRes))
                    is FeatureLiveBadge.NeedsPowerLevel ->
                        res.getString(badge.labelRes, res.getString(badge.levelNameRes))
                    is FeatureLiveBadge.ConnectPcToCheck -> res.getString(badge.labelRes)
                }
            } else {
                null
            }
            val fixAction = entry.evaluateFixAction(state)
            ResolvedGuideCard(
                id = entry.id,
                title = res.getString(entry.titleRes),
                summary = res.getString(entry.summaryRes),
                whereLine = res.getString(R.string.guide_where_prefix, res.getString(entry.whereTextRes)),
                needsLine = res.getString(R.string.guide_needs_prefix, res.getString(entry.needsSummaryRes)),
                externalSteps = entry.externalStepResIds.map { res.getString(it) },
                showMeTarget = entry.showMeTarget,
                badge = if (showBadge) badge else null,
                badgeText = badgeText,
                fixAction = fixAction,
                fixButtonLabel = fixAction?.let { res.getString(it.buttonLabelRes) },
            )
        }
    }
    val activeLearnMoreEntry = remember(activeLearnMoreId) {
        activeLearnMoreId?.let { id -> FeaturesGuideCatalog.entries.firstOrNull { it.id == id } }
    }

    val runFixAction: (GuideFixAction) -> Unit = remember(context, scope, onAccessChanged, onPairNew) {
        { action ->
            when (action) {
                GuideFixAction.GRANT_NOTIFICATIONS -> {
                    Disclosures.before(context, Disclosures.Kind.Notifications) { runCatching { context.startActivity(NotificationListener.settingsIntent(context)) } }
                }
                GuideFixAction.GRANT_BATTERY -> {
                    runCatching { context.startActivity(BackgroundAccess.requestIntent(context)) }
                }
                GuideFixAction.GRANT_CALLS -> {
                    askDisclosed(context, PhoneCalls.permissions)
                }
                GuideFixAction.GRANT_SMS_CONTACTS -> {
                    askDisclosed(context, PhoneSms.permissions)
                }
                GuideFixAction.GRANT_PHOTOS -> {
                    askDisclosed(context, RecentPhotos.permissions)
                }
                GuideFixAction.GRANT_STORAGE -> {
                    runCatching { context.startActivity(PhoneStorage.allFilesAccessIntent(context)) }
                }
                GuideFixAction.OPEN_ACCESSIBILITY -> {
                    Disclosures.before(context, Disclosures.Kind.Control) { InputService.openSettings(context) }
                }
                GuideFixAction.ENABLE_ELEVATED -> Disclosures.before(context, Disclosures.Kind.Elevated) {
                    requestNotifications()
                }
                GuideFixAction.ENABLE_DND -> {
                    runCatching { context.startActivity(PhoneToggles.dndSettingsIntent()) }
                }
                GuideFixAction.ENABLE_WRITE_SETTINGS -> {
                    runCatching { context.startActivity(PhoneToggles.writeSettingsIntent(context)) }
                }
                GuideFixAction.PAIR_PC -> {
                    onPairNew()
                }
            }
        }
    }

    val showMeLabel = stringResource(R.string.guide_action_show_me)
    val learnMoreLabel = stringResource(R.string.guide_action_learn_more)
    val externalHeading = stringResource(R.string.guide_external_heading)

    Surface(
        modifier = modifier.fillMaxSize(),
        color = MaterialTheme.colorScheme.background,
    ) {
        val list = rememberLazyListState()
        val underBar = WindowInsets.safeDrawing.asPaddingValues().calculateBottomPadding()
        val lifted by remember { derivedStateOf { list.canScrollBackward } }
        Column(
            modifier = Modifier.fillMaxSize().windowInsetsPadding(
                WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal),
            ),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            SettingsTopBar(title = stringResource(R.string.guide_title), onBack = onBack, lifted = lifted)
            LazyColumn(
                state = list,
                modifier = Modifier.weight(1f).widthIn(max = PAGE_MAX_WIDTH).fillMaxWidth(),
                contentPadding = PaddingValues(start = 16.dp, top = 4.dp, end = 16.dp, bottom = 36.dp + underBar),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                item(key = "guide_header", contentType = "guide_header") {
                    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        Text(
                            text = stringResource(R.string.guide_subtitle),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        TextButton(onClick = onOpenWalkthrough, contentPadding = PaddingValues(horizontal = 4.dp)) {
                            Text(stringResource(R.string.guide_open_walkthrough))
                        }

                        if (!hasConnectedPc) {
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .bentoWell(
                                        cornerRadius = tileRadius(),
                                        fillColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                                    )
                                    .padding(horizontal = 14.dp, vertical = 10.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Text(
                                    text = stringResource(R.string.guide_connect_pc_banner),
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    modifier = Modifier.weight(1f),
                                )
                                if (state.devices.isEmpty()) {
                                    TextButton(
                                        onClick = onPairNew,
                                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 2.dp),
                                    ) {
                                        Text(stringResource(R.string.guide_fix_pair))
                                    }
                                }
                            }
                        }

                        SearchBox(
                            query = searchQuery,
                            onQuery = { searchQuery = it },
                            label = stringResource(R.string.guide_search_placeholder),
                            modifier = Modifier.fillMaxWidth(),
                        )
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .horizontalScroll(rememberScrollState())
                                .selectableGroup(),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            FeatureArea.entries.forEach { area ->
                                FilterChip(
                                    selected = area == selectedArea,
                                    onClick = { selectedAreaId = area.id },
                                    label = { Text(stringResource(area.labelRes)) },
                                )
                            }
                        }
                    }
                }

                if (resolvedCards.isEmpty()) {
                    item(key = "guide_empty", contentType = "guide_empty") {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .nectarCard()
                                .padding(20.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Text(
                                text = stringResource(R.string.guide_empty_title),
                                style = MaterialTheme.typography.titleMedium,
                            )
                            Text(
                                text = stringResource(R.string.guide_empty_body),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                } else {
                    items(
                        items = resolvedCards,
                        key = { it.id },
                        contentType = {
                            (if (it.badge != null) 1 else 0) or
                                (if (it.externalSteps.isNotEmpty()) 2 else 0) or
                                (if (it.fixAction != null) 4 else 0)
                        },
                    ) { card ->
                        FeatureGuideCard(
                            card = card,
                            showMeLabel = showMeLabel,
                            learnMoreLabel = learnMoreLabel,
                            externalHeading = externalHeading,
                            onShowMe = onShowMe,
                            onRunFix = runFixAction,
                            onLearnMore = { activeLearnMoreId = card.id },
                        )
                    }
                }
            }
        }
    }

    if (activeLearnMoreEntry != null && LocalOnShow.current) {
        val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
        ModalBottomSheet(
            onDismissRequest = { activeLearnMoreId = null },
            sheetState = sheetState,
            containerColor = glassModalContainerColor(),
            contentColor = MaterialTheme.colorScheme.onSurface,
        ) {
            FeatureLearnMoreSheetContent(
                entry = activeLearnMoreEntry,
                state = state,
                hasConnectedPc = hasConnectedPc,
                onShowMe = { target ->
                    activeLearnMoreId = null
                    onShowMe(target)
                },
                onRunFix = runFixAction,
                onClose = { activeLearnMoreId = null },
            )
        }
    }
}

@Composable
private fun FeatureGuideCard(
    card: ResolvedGuideCard,
    showMeLabel: String,
    learnMoreLabel: String,
    externalHeading: String,
    onShowMe: (GuideHighlightTarget) -> Unit,
    onRunFix: (GuideFixAction) -> Unit,
    onLearnMore: () -> Unit,
) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .nectarCard()
            .padding(18.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        // Title on its own full-width line, with status badge directly underneath when shown
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(
                text = card.title,
                style = MaterialTheme.typography.titleMedium,
            )
            if (card.badge != null && card.badgeText != null) {
                FeatureBadgeChip(badge = card.badge, text = card.badgeText)
            }
        }

        Text(
            text = card.summary,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )

        Column(
            modifier = Modifier
                .fillMaxWidth()
                .bentoWell(
                    cornerRadius = tileRadius(),
                    fillColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                )
                .padding(horizontal = 14.dp, vertical = 10.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Text(
                text = card.whereLine,
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurface,
            )
            Text(
                text = card.needsLine,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }

        if (card.externalSteps.isNotEmpty()) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .bentoWell(
                        cornerRadius = tileRadius(),
                        fillColor = MaterialTheme.colorScheme.secondaryContainer.copy(alpha = 0.65f),
                    )
                    .padding(horizontal = 14.dp, vertical = 10.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(
                    text = externalHeading,
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSecondaryContainer,
                )
                card.externalSteps.forEach { stepText ->
                    Text(
                        text = stepText,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSecondaryContainer,
                    )
                }
            }
        }

        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (card.fixAction != null && card.fixButtonLabel != null) {
                Button(onClick = { onRunFix(card.fixAction) }) { Text(card.fixButtonLabel) }
            }
            if (card.showMeTarget != null) {
                FilledTonalButton(onClick = { onShowMe(card.showMeTarget) }) { Text(showMeLabel) }
            }
            TextButton(onClick = onLearnMore) { Text(learnMoreLabel) }
        }
    }
}

@Composable
private fun FeatureBadgeChip(
    badge: FeatureLiveBadge,
    text: String? = null,
) {
    val (bg, fg) = when (badge) {
        is FeatureLiveBadge.Available ->
            MaterialTheme.colorScheme.primary.copy(alpha = 0.16f) to MaterialTheme.colorScheme.primary
        is FeatureLiveBadge.NeedsPermission,
        is FeatureLiveBadge.NeedsPowerLevel,
        -> MaterialTheme.colorScheme.tertiaryContainer to MaterialTheme.colorScheme.onTertiaryContainer
        is FeatureLiveBadge.ConnectPcToCheck ->
            MaterialTheme.colorScheme.surfaceContainerHighest to MaterialTheme.colorScheme.onSurfaceVariant
    }
    val resolvedText = text ?: when (badge) {
        is FeatureLiveBadge.Available -> stringResource(badge.labelRes)
        is FeatureLiveBadge.NeedsPermission ->
            stringResource(badge.labelRes, stringResource(badge.permissionNameRes))
        is FeatureLiveBadge.NeedsPowerLevel ->
            stringResource(badge.labelRes, stringResource(badge.levelNameRes))
        is FeatureLiveBadge.ConnectPcToCheck -> stringResource(badge.labelRes)
    }
    Text(
        text = resolvedText,
        style = MaterialTheme.typography.labelSmall,
        color = fg,
        modifier = Modifier
            .bentoWell(cornerRadius = if (LocalGraphiteTheme.current) 3.dp else 10.dp, fillColor = bg)
            .padding(horizontal = 8.dp, vertical = 4.dp),
    )
}

@Composable
private fun FeatureLearnMoreSheetContent(
    entry: FeatureGuideEntry,
    state: CoreState,
    hasConnectedPc: Boolean,
    onShowMe: (GuideHighlightTarget) -> Unit,
    onRunFix: (GuideFixAction) -> Unit,
    onClose: () -> Unit,
) {
    val badge = entry.evaluateBadge(state)
    val fixAction = entry.evaluateFixAction(state)
    val showBadge = hasConnectedPc ||
        badge is FeatureLiveBadge.NeedsPermission ||
        badge is FeatureLiveBadge.NeedsPowerLevel

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .padding(start = 22.dp, end = 22.dp, bottom = 32.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Text(
            text = stringResource(entry.area.labelRes),
            style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.primary,
        )
        Text(
            text = stringResource(entry.titleRes),
            style = MaterialTheme.typography.headlineSmall,
        )
        if (showBadge) {
            FeatureBadgeChip(badge = badge)
        }
        Text(
            text = stringResource(entry.summaryRes),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )

        GuideSectionBlock(
            heading = stringResource(R.string.guide_sheet_where),
            items = listOf(stringResource(entry.whereTextRes)),
        )

        GuideSectionBlock(
            heading = stringResource(R.string.guide_sheet_needs),
            items = entry.whatYouNeedResIds.map { stringResource(it) },
        )

        GuideSectionBlock(
            heading = stringResource(R.string.guide_sheet_steps_phone),
            items = entry.stepByStepPhoneResIds.mapIndexed { idx, resId ->
                stringResource(R.string.guide_numbered_step, idx + 1, stringResource(resId))
            },
        )

        GuideSectionBlock(
            heading = stringResource(R.string.guide_sheet_steps_pc),
            items = entry.stepByStepPcResIds.mapIndexed { idx, resId ->
                stringResource(R.string.guide_numbered_step, idx + 1, stringResource(resId))
            },
        )

        GuideSectionBlock(
            heading = stringResource(R.string.guide_sheet_options),
            items = entry.optionsExplainedResIds.map { stringResource(it) },
        )

        GuideSectionBlock(
            heading = stringResource(R.string.guide_sheet_privacy),
            items = listOf(stringResource(entry.dataAndPrivacyRes)),
        )

        GuideSectionBlock(
            heading = stringResource(R.string.guide_sheet_limits),
            items = listOf(stringResource(entry.limitsRes)),
        )

        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f))

        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (entry.showMeTarget != null) {
                FilledTonalButton(onClick = { onShowMe(entry.showMeTarget) }) {
                    Text(stringResource(R.string.guide_action_show_me))
                }
            }
            if (fixAction != null) {
                Button(onClick = { onRunFix(fixAction) }) {
                    Text(stringResource(fixAction.buttonLabelRes))
                }
            }
            OutlinedButton(onClick = onClose) {
                Text(stringResource(R.string.guide_action_done))
            }
        }
    }
}

@Composable
private fun GuideSectionBlock(
    heading: String,
    items: List<String>,
) {
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(
            text = heading,
            style = MaterialTheme.typography.titleSmall,
            color = MaterialTheme.colorScheme.primary,
        )
        items.forEach { line ->
            Text(
                text = line,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

private fun openDevOptions(context: Context) {
    val devIntent = Intent(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    if (runCatching { context.startActivity(devIntent) }.isFailure) {
        runCatching {
            context.startActivity(Intent(Settings.ACTION_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        }
    }
}
