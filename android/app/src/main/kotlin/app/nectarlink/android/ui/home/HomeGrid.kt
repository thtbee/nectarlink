// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import androidx.compose.animation.core.VisibilityThreshold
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
import androidx.compose.material3.TextButton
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
import app.nectarlink.android.ui.theme.Motion
import app.nectarlink.core.MediaAction

/**
 * Home's cards in the order their owner gave them ([HomeLayoutRules.visibleReadingOrder]), each
 * with a key of its own so it keeps its state when it moves. A wide screen shows the same one
 * column, no wider than a page.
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
    /**
     * Cards slide to a new place only while one is moved, hidden or shown. When a card folds or
     * opens, those under it move with its edge: a spring of their own would leave a hole.
     */
    slides: Boolean,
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
    pcActions: PcActions,
    onSetPcAudio: (String, Int?, Boolean?) -> Unit,
    onPhoneSoundOnPc: (String) -> Unit,
    onStopSound: () -> Unit,
    onToggleMic: (Boolean) -> Unit,
    onSetPcRadio: (String, Boolean?, Boolean?) -> Unit,
    onSetPcBrightness: (String, String, Int) -> Unit,
    onRefreshLocalSend: () -> Unit,
    onAllowUnencryptedLocalSend: (String) -> Unit,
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
            fadeInSpec = Motion.fade(),
            placementSpec = if (slides) Motion.standard(IntOffset.VisibilityThreshold) else null,
            fadeOutSpec = Motion.fade(Motion.FAST),
        )

        val headerAction: (@Composable () -> Unit)? = when (entry.id) {
            HomeCardIds.LOCAL_SEND -> {
                {
                    IconButton(onClick = onRefreshLocalSend, modifier = Modifier.size(28.dp)) {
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
                    onRing = pcActions.onRing,
                    onSendFiles = pcActions.onSendFiles,
                    onRemote = pcActions.onRemote,
                    onChat = pcActions.onChat,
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
                HomeCardIds.CONTROL, HomeCardIds.SEND -> PcActionsCardBody(
                    cardId = entry.id,
                    device = device,
                    size = entry.size,
                    items = entry.items.orEmpty(),
                    ringing = device.id in ui.devices.ringingDevices,
                    actions = pcActions,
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
                    actions = pcActions,
                    onSetPcRadio = onSetPcRadio,
                    onSetPcBrightness = onSetPcBrightness,
                )
                HomeCardIds.LOCAL_SEND -> LocalSendCardBody(
                    peers = ui.localSend.peers,
                    pairedHidden = ui.localSend.pairedHidden,
                    onSendFiles = pcActions.onSendFiles,
                    onAllowUnencrypted = onAllowUnencryptedLocalSend,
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
    GuideHighlightTarget.HOME_CLIPBOARD_HISTORY -> cardId == HomeCardIds.CLIPBOARD
    GuideHighlightTarget.HOME_TIMELINE -> cardId == HomeCardIds.TIMELINE
    GuideHighlightTarget.HOME_SEND_QUEUE -> cardId == HomeCardIds.SEND_QUEUE
    else -> false
}
