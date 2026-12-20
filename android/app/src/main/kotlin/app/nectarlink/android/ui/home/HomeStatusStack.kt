// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import android.text.format.DateUtils
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.core.LocalNetwork
import app.nectarlink.android.core.isClipboard
import app.nectarlink.android.mirror.InputService
import app.nectarlink.android.mirror.MirrorSession
import app.nectarlink.android.mirror.PcSoundVolume
import app.nectarlink.android.proximity.ProximityPrompts
import app.nectarlink.android.proximity.allowOnceText
import app.nectarlink.android.ui.Disclosures
import app.nectarlink.android.ui.guide.GuideHighlightTarget
import app.nectarlink.android.usb.AdbState
import app.nectarlink.android.webcam.WebcamRequest
import app.nectarlink.android.webcam.WebcamSession

/**
 * Fixed status stack above the customizable Home cards: what needs an answer now (ringing,
 * live sessions, requests from a PC) and the card to pair a PC when there's none. Fixed
 * order; hidden while editing Home. Setup prompts and transfers come later, in
 * [homeSetupStack], under the device card.
 */
internal fun LazyListScope.homeStatusStack(
    ui: HomeUiState,
    live: HomeLiveState,
    proximityAsks: List<ProximityPrompts.Ask>,
    mirrorSession: MirrorSession,
    webcamSession: WebcamSession,
    /** The recorder's banner reads the recording from [live] itself, so its clock ticks only there. */
    recorderActive: Boolean,
    micStreamingTo: String?,
    pulsingTarget: GuideHighlightTarget?,
    onOpenFeaturesGuide: () -> Unit,
    onOpenWalkthrough: () -> Unit,
    onPairNew: () -> Unit,
    onStopRinging: () -> Unit,
    onStopMirror: () -> Unit,
    onOpenWebcam: (String) -> Unit,
    onStopWebcam: () -> Unit,
    onOpenRecorder: (String) -> Unit,
    onStopRecorder: () -> Unit,
    onStopMic: () -> Unit,
    onStopKeyboardFromPc: (String) -> Unit,
    onAcceptWebcamRequest: (WebcamRequest) -> Unit,
    onDismissWebcamRequest: () -> Unit,
    onDeclineMicRequest: (String) -> Unit,
    onAllowStorage: (String) -> Unit,
    onDismissStorageRequest: () -> Unit,
) {
    ui.devices.ringingFrom?.let { from ->
        item(key = "ringing_banner", contentType = "banner") {
            RingingBanner(from, onStopRinging)
        }
    }
    if (mirrorSession.active) {
        item(key = "mirror_active_banner", contentType = "banner") {
            val context = LocalContext.current
            val pcName = mirrorSession.pcId?.let { ui.devices.nameOf(it) }
                ?: stringResource(R.string.your_pc)
            val controlReady = ui.access.inputAccess || ui.access.elevated
            val soundLevel by PcSoundVolume.level.collectAsStateWithLifecycle()
            val subtitle = when {
                mirrorSession.soundOnly -> stringResource(R.string.mirror_banner_subtitle_sound)
                controlReady -> stringResource(R.string.mirror_banner_subtitle_control_on)
                mirrorSession.audio -> stringResource(R.string.mirror_banner_subtitle_audio)
                else -> stringResource(R.string.mirror_banner_subtitle)
            }
            LiveStreamingBanner(
                title = stringResource(
                    if (mirrorSession.soundOnly) R.string.mirror_sharing_sound else R.string.mirror_sharing,
                    pcName,
                ),
                subtitle = subtitle,
                primaryActionLabel = stringResource(R.string.action_stop),
                onPrimaryAction = onStopMirror,
                soundLevel = soundLevel?.takeIf { mirrorSession.soundOnly && it.pcId == mirrorSession.pcId },
                // Not where the system won't run Assist (HarmonyOS 5 and later, #541).
                secondaryActionLabel = if (!controlReady && !mirrorSession.soundOnly && !ui.access.assistBlocked) {
                    stringResource(R.string.mirror_allow_pc_control)
                } else {
                    null
                },
                onSecondaryAction = if (!controlReady && !ui.access.assistBlocked) {
                    { Disclosures.before(context, Disclosures.Kind.Control) { InputService.openSettings(context) } }
                } else {
                    null
                },
            )
        }
    }
    if (webcamSession.active) {
        item(key = "webcam_active_banner", contentType = "banner") {
            val pcName = webcamSession.pcId?.let { ui.devices.nameOf(it) }
                ?: stringResource(R.string.your_pc)
            val cameraLabel = stringResource(
                if (webcamSession.camera == "front") R.string.webcam_camera_front else R.string.webcam_camera_back,
            )
            LiveStreamingBanner(
                title = stringResource(R.string.webcam_notification_streaming, pcName),
                subtitle = stringResource(
                    R.string.webcam_notification_detail,
                    webcamSession.width,
                    webcamSession.height,
                    cameraLabel,
                ),
                primaryActionLabel = stringResource(R.string.webcam_stop),
                onPrimaryAction = onStopWebcam,
                secondaryActionLabel = if (webcamSession.pcId != null) {
                    stringResource(R.string.action_open_controls)
                } else {
                    null
                },
                onSecondaryAction = webcamSession.pcId?.let { id -> { onOpenWebcam(id) } },
            )
        }
    }
    if (recorderActive) {
        item(key = "recorder_active_banner", contentType = "banner") {
            val recorderSession = live.recorder
            val pcName = recorderSession.pcId?.let { ui.devices.nameOf(it) }
                ?: stringResource(R.string.your_pc)
            val title = if (recorderSession.paused) {
                stringResource(R.string.recorder_notification_paused, pcName)
            } else {
                stringResource(R.string.recorder_notification_recording, pcName)
            }
            LiveStreamingBanner(
                title = title,
                subtitle = DateUtils.formatElapsedTime(recorderSession.elapsedMs / 1000L),
                primaryActionLabel = stringResource(R.string.action_stop),
                onPrimaryAction = onStopRecorder,
                secondaryActionLabel = if (recorderSession.pcId != null) {
                    stringResource(R.string.timeline_action_open)
                } else {
                    null
                },
                onSecondaryAction = recorderSession.pcId?.let { id -> { onOpenRecorder(id) } },
            )
        }
    }
    micStreamingTo?.let { pcId ->
        item(key = "mic_active_banner", contentType = "banner") {
            val pcName = ui.devices.nameOf(pcId) ?: stringResource(R.string.your_pc)
            LiveStreamingBanner(
                title = stringResource(R.string.mic_notification_title, pcName),
                subtitle = stringResource(R.string.mic_notification_text),
                primaryActionLabel = stringResource(R.string.action_stop),
                onPrimaryAction = onStopMic,
            )
        }
    }
    ui.requests.keyboardFromPc.forEach { pcId ->
        item(key = "keyboard_$pcId", contentType = "banner") {
            val pcName = ui.devices.nameOf(pcId) ?: stringResource(R.string.your_pc)
            KeyboardBanner(pcName, onStop = { onStopKeyboardFromPc(pcId) })
        }
    }
    ui.requests.webcamRequest?.let { req ->
        item(key = "webcam_request", contentType = "request") {
            val pcName = ui.devices.nameOf(req.pcId) ?: stringResource(R.string.your_pc)
            Surface(
                shape = MaterialTheme.shapes.extraLarge,
                color = MaterialTheme.colorScheme.secondaryContainer,
            ) {
                Column(Modifier.fillMaxWidth().padding(20.dp)) {
                    Text(
                        stringResource(R.string.webcam_request_title, pcName),
                        style = MaterialTheme.typography.titleMedium,
                        color = MaterialTheme.colorScheme.onSecondaryContainer,
                    )
                    Spacer(Modifier.height(4.dp))
                    Text(
                        stringResource(R.string.webcam_request_text),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSecondaryContainer,
                    )
                    Spacer(Modifier.height(12.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Button(onClick = { onAcceptWebcamRequest(req) }) {
                            Text(stringResource(R.string.webcam_start))
                        }
                        OutlinedButton(onClick = onDismissWebcamRequest) {
                            Text(stringResource(R.string.action_not_now))
                        }
                    }
                }
            }
        }
    }
    ui.requests.micRequestFrom?.takeIf { it != micStreamingTo }?.let { pcId ->
        item(key = "mic_request", contentType = "request") {
            val pcName = ui.devices.nameOf(pcId) ?: stringResource(R.string.your_pc)
            val context = LocalContext.current
            Surface(
                shape = MaterialTheme.shapes.extraLarge,
                color = MaterialTheme.colorScheme.secondaryContainer,
            ) {
                Column(Modifier.fillMaxWidth().padding(20.dp)) {
                    Text(
                        stringResource(R.string.mic_request_title, pcName),
                        style = MaterialTheme.typography.titleMedium,
                        color = MaterialTheme.colorScheme.onSecondaryContainer,
                    )
                    Spacer(Modifier.height(4.dp))
                    Text(
                        stringResource(R.string.mic_request_card_text),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSecondaryContainer,
                    )
                    Spacer(Modifier.height(12.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Button(onClick = {
                            context.startActivity(
                                app.nectarlink.android.mic.MicStartActivity.intent(context, pcId),
                            )
                        }) { Text(stringResource(R.string.mic_request_start)) }
                        OutlinedButton(onClick = { onDeclineMicRequest(pcId) }) {
                            Text(stringResource(R.string.action_not_now))
                        }
                    }
                }
            }
        }
    }
    ui.requests.storageRequestedFrom?.let { pcId ->
        item(key = "storage_request", contentType = "request") {
            val pcName = ui.devices.nameOf(pcId) ?: stringResource(R.string.your_pc)
            val context = LocalContext.current
            Surface(
                shape = MaterialTheme.shapes.extraLarge,
                color = MaterialTheme.colorScheme.secondaryContainer,
            ) {
                Column(Modifier.fillMaxWidth().padding(20.dp)) {
                    Text(
                        stringResource(R.string.storage_request_title, pcName),
                        style = MaterialTheme.typography.titleMedium,
                        color = MaterialTheme.colorScheme.onSecondaryContainer,
                    )
                    Spacer(Modifier.height(4.dp))
                    Text(
                        stringResource(R.string.storage_request_text, pcName),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSecondaryContainer,
                    )
                    Spacer(Modifier.height(12.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Button(onClick = {
                            onAllowStorage(pcId)
                            if (!ui.access.storageAllFilesAccess && !ui.access.storageHasSafFolders) {
                                runCatching {
                                    context.startActivity(
                                        app.nectarlink.android.storage.PhoneStorage.allFilesAccessIntent(context),
                                    )
                                }
                            }
                        }) { Text(stringResource(R.string.action_allow)) }
                        OutlinedButton(onClick = onDismissStorageRequest) {
                            Text(stringResource(R.string.action_not_now))
                        }
                    }
                }
            }
        }
    }
    proximityAsks.forEach { ask ->
        val question = allowOnceText(ask.what) ?: return@forEach
        item(key = "proximity_ask_${ask.id}", contentType = "request") {
            Surface(
                shape = MaterialTheme.shapes.extraLarge,
                color = MaterialTheme.colorScheme.secondaryContainer,
            ) {
                Column(Modifier.fillMaxWidth().padding(20.dp)) {
                    Text(
                        ask.pcName,
                        style = MaterialTheme.typography.titleMedium,
                        color = MaterialTheme.colorScheme.onSecondaryContainer,
                    )
                    Spacer(Modifier.height(4.dp))
                    Text(
                        stringResource(question, ask.pcName),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSecondaryContainer,
                    )
                    Spacer(Modifier.height(12.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Button(onClick = { ProximityPrompts.answer(ask.id, true) }) {
                            Text(stringResource(R.string.proximity_allow_once))
                        }
                        OutlinedButton(onClick = { ProximityPrompts.answer(ask.id, false) }) {
                            Text(stringResource(R.string.action_not_now))
                        }
                    }
                }
            }
        }
    }
    // USB only lets the service (and its notification) go idle while disconnected.
    if (ui.access.usbOnly && ui.devices.devices.none { it.online }) {
        item(key = "usb_wait", contentType = "banner") {
            val context = LocalContext.current
            val changes = remember(context) { AdbState.waitChanges(context) }
            val wait by changes.collectAsStateWithLifecycle(initialValue = remember(context) { AdbState.waitingFor(context) })
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(stringResource(wait.message), style = MaterialTheme.typography.bodyMedium)
                if (wait == AdbState.Wait.DEBUGGING) {
                    OutlinedButton(onClick = { openDeveloperOptions(context) }) {
                        Text(stringResource(R.string.elevated_open_developer))
                    }
                }
            }
        }
    }
    if (ui.devices.devices.none { !it.isAndroid }) {
        item(key = "no_paired_pc_card", contentType = "empty_pc") {
            NoPairedPcCard(
                onPairNew = onPairNew,
                onOpenWalkthrough = onOpenWalkthrough,
                onOpenFeaturesGuide = onOpenFeaturesGuide,
                highlighted = pulsingTarget == GuideHighlightTarget.HOME_PAIR_PC ||
                    pulsingTarget == GuideHighlightTarget.HOME_PC_CARD,
            )
        }
    }
}

/**
 * Home's setup prompts, notices and transfers, placed under the device card (and the Control
 * and Now playing cards right after it) so the PC and its controls come first. Fixed order;
 * hidden while editing Home.
 */
internal fun LazyListScope.homeSetupStack(
    ui: HomeUiState,
    live: HomeLiveState,
    /**
     * The send queue and transfers are cards of Home's own (a PC's Home), which move and
     * resize like the others: they're left out here. Without a device they show here.
     */
    liveCardsOnHome: Boolean = false,
    /** Whether paired PCs may get the installed apps list (asked first in the Google Play build). */
    appsShared: Boolean = true,
    /** What the user had listed on the setup card when they hid it ([HomeSetupPrompt]). */
    setupHidden: Set<String>,
    crashCard: (@Composable () -> Unit)?,
    updateCard: @Composable () -> Unit,
    showWhatsNewGuideBanner: Boolean,
    showHiveInvite: Boolean,
    communityInviteVisible: Boolean,
    backgroundServiceEnabled: Boolean,
    pulsingTarget: GuideHighlightTarget?,
    onDismissWhatsNewGuide: () -> Unit,
    onOpenFeaturesGuide: () -> Unit,
    onTryHive: () -> Unit,
    onDismissHiveInvite: () -> Unit,
    onJoinDiscord: () -> Unit,
    onDismissCommunityInvite: () -> Unit,
    onTurnOnBackgroundService: () -> Unit,
    onAccessChanged: () -> Unit,
    onHideSetup: (missing: Set<String>) -> Unit,
    onCancelQueueItem: (String) -> Unit,
    onCancelAllQueueItems: () -> Unit,
    onRetryQueueItem: (String) -> Unit,
    onClearFinishedQueueItems: () -> Unit,
    onAcceptTransfer: (String) -> Unit,
    onCancelTransfer: (String) -> Unit,
    onPauseTransfer: (String) -> Unit,
    onResumeTransfer: (String) -> Unit,
    onClearFinishedTransfers: () -> Unit,
) {
    if (showWhatsNewGuideBanner) {
        item(key = "whats_new_guide_banner", contentType = "banner") {
            WhatsNewFeaturesGuideCard(
                onOpenGuide = {
                    onDismissWhatsNewGuide()
                    onOpenFeaturesGuide()
                },
                onDismiss = onDismissWhatsNewGuide,
            )
        }
    }
    if (showHiveInvite && !showWhatsNewGuideBanner) {
        item(key = "hive_invite", contentType = "banner") {
            HiveInviteCard(onTry = onTryHive, onDismiss = onDismissHiveInvite)
        }
    }
    if (communityInviteVisible) {
        item(key = "community_invite", contentType = "banner") {
            CommunityInviteCard(onJoin = onJoinDiscord, onDismiss = onDismissCommunityInvite)
        }
    }
    if (crashCard != null) {
        item(key = "crash_card", contentType = "request") { crashCard() }
    }
    item(key = "update_card", contentType = "update") { updateCard() }
    if (!backgroundServiceEnabled) {
        item(key = "background_connection_off", contentType = "setup") {
            SetupCard(
                title = stringResource(R.string.home_background_off_title),
                text = stringResource(R.string.home_background_off_text),
                buttonLabel = stringResource(R.string.action_turn_on),
                onAllow = onTurnOnBackgroundService,
            )
        }
    }
    if (!ui.access.localNetwork) {
        item(key = "local_network_setup", contentType = "setup") {
            val context = LocalContext.current
            val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
                onAccessChanged()
                if (!granted) openAppDetailsSettings(context)
            }
            SetupCard(
                stringResource(R.string.local_network_title),
                stringResource(R.string.local_network_text),
            ) { ask.launch(LocalNetwork.PERMISSION) }
        }
    }
    if (ui.access.remoteInputRequested && !ui.access.inputAccess && !ui.access.elevated && !ui.access.assistBlocked) {
        item(key = "remote_input_requested", contentType = "setup") {
            val context = LocalContext.current
            SetupCard(
                title = stringResource(R.string.remote_input_requested_title),
                text = stringResource(R.string.remote_input_requested_text),
            ) {
                Disclosures.before(context, Disclosures.Kind.Control) { InputService.openSettings(context) }
            }
        }
    }
    // Clips float above the dock instead ([PendingClipNoticeHost], #1197).
    if (!liveCardsOnHome && ui.queue.cardCount > 0) {
        item(key = "send_queue", contentType = "send_queue") {
            Box(
                modifier = Modifier.guideHighlightRing(
                    highlighted = pulsingTarget == GuideHighlightTarget.HOME_SEND_QUEUE,
                ),
            ) {
                SendQueueCard(
                    live = live,
                    onCancel = onCancelQueueItem,
                    onCancelAll = onCancelAllQueueItems,
                    onRetry = onRetryQueueItem,
                    onClearFinished = onClearFinishedQueueItems,
                )
            }
        }
    }
    if (ui.devices.devices.isNotEmpty()) {
        val missing = HomeSetupPrompt.missing(ui.access, appsShared)
        // The features guide pointing at the card shows it even when it was hidden.
        val guided = pulsingTarget == GuideHighlightTarget.HOME_SETUP_PERMISSIONS
        if (missing.isNotEmpty() && (guided || HomeSetupPrompt.shouldShow(missing, setupHidden))) {
            item(key = "permissions_setup_card", contentType = "permissions") {
                Box(
                    modifier = Modifier.guideHighlightRing(highlighted = guided),
                ) {
                    PermissionsSetupCard(
                        access = ui.access,
                        missingCount = missing.size,
                        appsShared = appsShared,
                        onAccessChanged = onAccessChanged,
                        onHide = { onHideSetup(missing) },
                    )
                }
            }
        }
    }
    if (!liveCardsOnHome && ui.transferCount > 0) {
        item(key = "transfers_card", contentType = "transfers") {
            TransfersCard(
                live = live,
                onAccept = onAcceptTransfer,
                onCancel = onCancelTransfer,
                onPause = onPauseTransfer,
                onResume = onResumeTransfer,
                onClearFinished = onClearFinishedTransfers,
            )
        }
    }
}
