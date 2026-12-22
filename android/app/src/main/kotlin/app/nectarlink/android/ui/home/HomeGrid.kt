// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import android.net.Uri
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import app.nectarlink.android.ui.kit.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.core.Device
import app.nectarlink.android.mirror.MirrorSession
import app.nectarlink.android.ui.guide.GuideHighlightTarget
import app.nectarlink.core.MediaAction

/**
 * Single-lane customizable Home grid (phase 1) emitting cards lazily with stable keys and
 * smooth spring placement animations (`tokens.json` standard spring: stiffness 380, damping 30)
 * that degrade cleanly to 120 ms fades when Android's Remove animations is active.
 *
 * Structured around [HomeLayoutRules.visibleReadingOrder] so phase 2 drag and phase 3
 * multi-lane layouts on foldables/tablets build directly on top without rework.
 */
internal fun LazyListScope.homeCardsList(
    device: Device,
    kind: HomeDeviceKind,
    layout: HomeLayout,
    autoHiddenIds: Set<String>,
    ui: HomeUiState,
    /** Transfers, the send queue and what plays: read only inside their rows, header buttons and card. */
    live: HomeLiveState,
    editing: Boolean,
    reducedMotion: Boolean,
    soundPcs: List<PcSound>,
    soundOnPcId: String?,
    soundOnPcName: String?,
    mirrorSession: MirrorSession,
    micStreamingTo: String?,
    pulsingTarget: GuideHighlightTarget?,
    flashCardId: String?,
    flashTick: Int,
    onMoveCard: (cardId: String, delta: Int) -> Unit,
    onResizeCard: (cardId: String, size: CardSize) -> Unit,
    onToggleFold: (cardId: String) -> Unit,
    onToggleAutoHide: (cardId: String) -> Unit,
    onChooseItems: (cardId: String) -> Unit,
    onHideCard: (cardId: String) -> Unit,
    onEnterEdit: () -> Unit,
    onOpenAddCards: () -> Unit,
    onResetLayout: () -> Unit,
    onWake: (String) -> Unit,
    onSetReconnect: (String, Boolean) -> Unit,
    onRemote: (String) -> Unit,
    onDeck: (String) -> Unit,
    onDesk: (String) -> Unit,
    onWebcam: (String) -> Unit,
    onSendFiles: (String, List<Uri>) -> Unit,
    onSendFolder: (String, Uri) -> Unit,
    onBrowsePcFiles: (String) -> Unit,
    onChat: (String) -> Unit,
    onSetPcAudio: (String, Int?, Boolean?) -> Unit,
    onPhoneSoundOnPc: (String) -> Unit,
    onStopSound: () -> Unit,
    onToggleMic: (Boolean) -> Unit,
    onSetPcRadio: (String, Boolean?, Boolean?) -> Unit,
    onRecord: (String) -> Unit,
    onRing: (String, Boolean) -> Unit,
    onUnlock: (String) -> Unit,
    onPower: (String, Boolean) -> Unit,
    onHibernate: (String) -> Unit,
    onShutdown: (String) -> Unit,
    onRestart: (String) -> Unit,
    onScreenOff: (String) -> Unit,
    onRefreshLocalSend: () -> Unit,
    onOpenClipboardHistory: () -> Unit,
    onOpenTimeline: () -> Unit,
    onPcMediaCommand: (pc: String, player: String, action: MediaAction, position: ULong?) -> Unit,
    onPhoneMediaCommand: (player: String, action: MediaAction, position: ULong?) -> Unit,
    onPickPcOutput: (pc: String, output: String) -> Unit,
    onCancelQueueItem: (String) -> Unit,
    onCancelAllQueueItems: () -> Unit,
    onRetryQueueItem: (String) -> Unit,
    onClearFinishedQueueItems: () -> Unit,
    onAcceptTransfer: (String) -> Unit,
    onCancelTransfer: (String) -> Unit,
    onPauseTransfer: (String) -> Unit,
    onResumeTransfer: (String) -> Unit,
    onClearFinishedTransfers: () -> Unit,
    /**
     * Home's setup prompts and notices, placed after the lead cards
     * ([HomeLayoutRules.leadCardCount]); null while editing. The send queue and transfers
     * are cards of their own here ([HomeCardIds.LIVE]).
     */
    afterLeadCards: (LazyListScope.() -> Unit)? = null,
) {
    // In edit mode auto-hidden cards stay visible as ghosts so users can move, resize, or hide them.
    val effectiveAutoHidden = if (editing) emptySet() else autoHiddenIds
    val visibleCards = HomeLayoutRules.visibleReadingOrder(layout, autoHiddenIds = effectiveAutoHidden)
    val totalVisible = visibleCards.size
    val leadCount = HomeLayoutRules.leadCardCount(visibleCards.map { it.id })

    val cardItem: @Composable LazyItemScope.(index: Int, entry: HomeCardEntry) -> Unit = cardItem@{ index, entry ->
        val spec = HomeLayoutRules.specFor(kind, entry.id) ?: return@cardItem
        val queued = if (entry.id == HomeCardIds.SEND_QUEUE) ui.queue.cardCount else 0
        val title = if (queued > 0) {
            stringResource(R.string.send_queue_title_count, queued)
        } else {
            stringResource(homeCardTitleRes(entry.id))
        }
        val isGhost = editing && entry.id in autoHiddenIds
        val ghostNote = if (isGhost) ghostNoteFor(entry.id) else null
        val canMoveUp = editing && HomeLayoutRules.canMoveStep(layout, entry.id, -1, visibleLanes = 1, autoHiddenIds = effectiveAutoHidden)
        val canMoveDown = editing && HomeLayoutRules.canMoveStep(layout, entry.id, +1, visibleLanes = 1, autoHiddenIds = effectiveAutoHidden)
        val isHighlighted = cardMatchesHighlight(entry.id, pulsingTarget)
        val itemAnimModifier = Modifier.animateItem(
            fadeInSpec = tween(if (reducedMotion) 120 else 180),
            placementSpec = if (reducedMotion) {
                null
            } else {
                // tokens.json standard spring: stiffness 380, damping 30 (dampingRatio ~ 0.77)
                spring<IntOffset>(dampingRatio = 0.77f, stiffness = 380f)
            },
            fadeOutSpec = tween(if (reducedMotion) 120 else 150),
        )

        val headerAction: (@Composable () -> Unit)? = when (entry.id) {
            HomeCardIds.LOCAL_SEND -> {
                {
                    IconButton(
                        onClick = onRefreshLocalSend,
                        modifier = Modifier.size(28.dp),
                    ) {
                        Icon(
                            painterResource(NectarIcons.Refresh),
                            contentDescription = stringResource(R.string.action_refresh),
                            modifier = Modifier.size(NectarIconSize.Sm),
                        )
                    }
                }
            }
            HomeCardIds.SEND_QUEUE -> {
                {
                    SendQueueActions(
                        live = live,
                        onCancel = onCancelQueueItem,
                        onCancelAll = onCancelAllQueueItems,
                        onClearFinished = onClearFinishedQueueItems,
                    )
                }
            }
            HomeCardIds.TRANSFERS -> {
                { TransfersClearButton(live = live, onClearFinished = onClearFinishedTransfers) }
            }
            HomeCardIds.TIMELINE -> {
                {
                    TextButton(
                        onClick = onOpenTimeline,
                        contentPadding = PaddingValues(horizontal = 6.dp, vertical = 0.dp),
                        modifier = Modifier.heightIn(min = 28.dp),
                    ) {
                        Text(
                            stringResource(R.string.home_card_view_all),
                            style = MaterialTheme.typography.labelMedium,
                        )
                    }
                }
            }
            else -> null
        }

        val foldedSummary: String? = when (entry.id) {
            HomeCardIds.PC, HomeCardIds.PEER -> "${device.name} · ${linkText(device.link)}"
            else -> null
        }

        HomeCardFrame(
            entry = entry,
            spec = spec,
            title = title,
            position = index + 1,
            totalVisible = totalVisible,
            editing = editing,
            heroSurface = entry.id == HomeCardIds.PC,
            // The device card's own name is its title (as on the desktop).
            showHeader = entry.id != HomeCardIds.PC && entry.id != HomeCardIds.PEER,
            highlighted = isHighlighted,
            flashTrigger = if (flashCardId == entry.id) flashTick else 0,
            ghostNote = ghostNote,
            foldedSummary = foldedSummary,
            headerAction = headerAction,
            canMoveUp = canMoveUp,
            canMoveDown = canMoveDown,
            onMoveUp = { onMoveCard(entry.id, -1) },
            onMoveDown = { onMoveCard(entry.id, +1) },
            onResize = { size -> onResizeCard(entry.id, size) },
            onToggleFold = { onToggleFold(entry.id) },
            onToggleAutoHide = if (spec.supportsAutoHide) {
                { onToggleAutoHide(entry.id) }
            } else {
                null
            },
            onChooseItems = if (spec.defaultItems.isNotEmpty()) {
                { onChooseItems(entry.id) }
            } else {
                null
            },
            onHide = if (spec.hideable) {
                { onHideCard(entry.id) }
            } else {
                null
            },
            onEnterEdit = onEnterEdit,
            modifier = itemAnimModifier,
        ) {
            when (entry.id) {
                HomeCardIds.PC -> PcDeviceCardBody(
                    device = device,
                    size = entry.size,
                    onWake = onWake,
                    onSetReconnect = onSetReconnect,
                )
                HomeCardIds.PEER -> PeerDeviceCardBody(
                    device = device,
                    size = entry.size,
                    items = entry.items.orEmpty(),
                    ringing = device.id in ui.devices.ringingDevices,
                    onRing = onRing,
                    onSendFiles = onSendFiles,
                    onRemote = onRemote,
                    onChat = onChat,
                )
                HomeCardIds.NOW_PLAYING -> NowPlayingCardContent(
                    size = entry.size,
                    // Read here, so a player playing on recomposes this card and nothing else.
                    entries = live.nowPlaying.entries,
                    pcs = soundPcs,
                    soundOnPcId = soundOnPcId,
                    soundOnPcName = soundOnPcName,
                    onPcCommand = onPcMediaCommand,
                    onPhoneCommand = onPhoneMediaCommand,
                    onSetPcAudio = onSetPcAudio,
                    onPickPcOutput = onPickPcOutput,
                    onPhoneSoundOnPc = onPhoneSoundOnPc,
                    onStopSound = onStopSound,
                )
                HomeCardIds.CONTROL -> ControlCardBody(
                    device = device,
                    size = entry.size,
                    items = entry.items.orEmpty(),
                    onRemote = onRemote,
                    onDeck = onDeck,
                    onDesk = onDesk,
                    onWebcam = onWebcam,
                )
                HomeCardIds.SEND -> SendCardBody(
                    device = device,
                    size = entry.size,
                    items = entry.items.orEmpty(),
                    onSendFiles = onSendFiles,
                    onSendFolder = onSendFolder,
                    onBrowsePcFiles = onBrowsePcFiles,
                    onChat = onChat,
                )
                HomeCardIds.SOUND -> SoundCardBody(
                    device = device,
                    size = entry.size,
                    soundOnPcNow = mirrorSession.active && mirrorSession.soundOnly && mirrorSession.pcId == device.id,
                    micOn = micStreamingTo == device.id,
                    onSetPcAudio = onSetPcAudio,
                    onPhoneSoundOnPc = onPhoneSoundOnPc,
                    onStopSound = onStopSound,
                    onToggleMic = onToggleMic,
                )
                HomeCardIds.SYSTEM_POWER -> SystemPowerCardBody(
                    device = device,
                    size = entry.size,
                    items = entry.items.orEmpty(),
                    ringing = device.id in ui.devices.ringingDevices,
                    onSetPcRadio = onSetPcRadio,
                    onRecord = onRecord,
                    onRing = onRing,
                    onUnlock = onUnlock,
                    onPower = onPower,
                    onHibernate = onHibernate,
                    onShutdown = onShutdown,
                    onRestart = onRestart,
                    onScreenOff = onScreenOff,
                )
                HomeCardIds.LOCAL_SEND -> LocalSendCardBody(
                    peers = ui.localSend.peers,
                    pairedHidden = ui.localSend.pairedHidden,
                    onSendFiles = onSendFiles,
                )
                HomeCardIds.CLIPBOARD -> ClipboardCardBody(
                    size = entry.size,
                    entries = ui.clipboard.history,
                    onOpen = onOpenClipboardHistory,
                )
                HomeCardIds.TIMELINE -> TimelineCardBody(
                    size = entry.size,
                    entries = ui.timeline.entries,
                    onOpen = onOpenTimeline,
                )
                HomeCardIds.SEND_QUEUE -> SendQueueRows(
                    live = live,
                    limit = HomeLayoutRules.liveRowLimit(entry.size),
                    onCancel = onCancelQueueItem,
                    onRetry = onRetryQueueItem,
                )
                HomeCardIds.TRANSFERS -> TransferRows(
                    live = live,
                    limit = HomeLayoutRules.liveRowLimit(entry.size),
                    onAccept = onAcceptTransfer,
                    onCancel = onCancelTransfer,
                    onPause = onPauseTransfer,
                    onResume = onResumeTransfer,
                )
            }
        }
    }

    itemsIndexed(
        items = visibleCards.subList(0, leadCount),
        key = { _, card -> "home_card_${card.id}" },
        contentType = { _, card -> "home_card_${card.id}" },
    ) { index, entry -> cardItem(index, entry) }

    afterLeadCards?.invoke(this)

    itemsIndexed(
        items = visibleCards.subList(leadCount, totalVisible),
        key = { _, card -> "home_card_${card.id}" },
        contentType = { _, card -> "home_card_${card.id}" },
    ) { index, entry -> cardItem(leadCount + index, entry) }

    if (HomeLayoutRules.isEmptyHome(layout, kind)) {
        item(key = "home_empty_state", contentType = "empty_home") {
            EmptyHomeCard(
                deviceName = device.name,
                onAddCards = onOpenAddCards,
                onReset = onResetLayout,
            )
        }
    }
}

/**
 * Cards that are temporarily inactive in normal mode without being explicitly hidden:
 * - Now playing when `autoHide` is on and nothing is playing
 * - LocalSend when LocalSend is turned off in Settings
 * - Clipboard history when Clipboard history is turned off in Settings
 * - The live cards while there's nothing in them: Waiting to send (clips have their own
 *   notice) and Transfers
 */
internal fun computeAutoHiddenIds(
    layout: HomeLayout,
    ui: HomeUiState,
    hasMedia: Boolean,
): Set<String> {
    val result = HashSet<String>()
    val nowPlaying = layout.cards.firstOrNull { it.id == HomeCardIds.NOW_PLAYING }
    if (nowPlaying != null && nowPlaying.autoHide && !hasMedia) {
        result.add(HomeCardIds.NOW_PLAYING)
    }
    if (!ui.localSend.enabled) {
        result.add(HomeCardIds.LOCAL_SEND)
    }
    if (!ui.clipboard.enabled) {
        result.add(HomeCardIds.CLIPBOARD)
    }
    result.addAll(
        idleLiveCardIds(
            queuedForCard = ui.queue.cardCount,
            transfers = ui.transferCount,
        ),
    )
    return result
}

/** The live cards with nothing in them: they take no space outside Edit Home. */
internal fun idleLiveCardIds(queuedForCard: Int, transfers: Int): Set<String> = buildSet {
    if (queuedForCard == 0) add(HomeCardIds.SEND_QUEUE)
    if (transfers == 0) add(HomeCardIds.TRANSFERS)
}

@Composable
private fun ghostNoteFor(cardId: String): String? = when (cardId) {
    HomeCardIds.NOW_PLAYING -> stringResource(R.string.home_ghost_now_playing)
    HomeCardIds.LOCAL_SEND -> stringResource(R.string.home_ghost_localsend)
    HomeCardIds.CLIPBOARD -> stringResource(R.string.home_ghost_clipboard)
    HomeCardIds.SEND_QUEUE -> stringResource(R.string.home_ghost_send_queue)
    HomeCardIds.TRANSFERS -> stringResource(R.string.home_ghost_transfers)
    else -> null
}

private fun cardMatchesHighlight(cardId: String, target: GuideHighlightTarget?): Boolean = when (target) {
    GuideHighlightTarget.HOME_PC_CARD -> cardId == HomeCardIds.PC || cardId == HomeCardIds.CONTROL
    GuideHighlightTarget.HOME_PC_AUDIO -> cardId == HomeCardIds.SOUND
    GuideHighlightTarget.HOME_LOCALSEND -> cardId == HomeCardIds.LOCAL_SEND
    GuideHighlightTarget.HOME_CLIPBOARD_HISTORY -> cardId == HomeCardIds.CLIPBOARD
    GuideHighlightTarget.HOME_TIMELINE -> cardId == HomeCardIds.TIMELINE
    GuideHighlightTarget.HOME_SEND_QUEUE -> cardId == HomeCardIds.SEND_QUEUE
    else -> false
}
