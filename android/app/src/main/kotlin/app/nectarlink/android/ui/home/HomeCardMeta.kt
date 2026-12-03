// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import androidx.annotation.StringRes
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R

/** Localized title for a Home card id. */
@StringRes
internal fun homeCardTitleRes(cardId: String): Int = when (cardId) {
    HomeCardIds.PC -> R.string.home_card_pc
    HomeCardIds.PEER -> R.string.home_card_peer
    HomeCardIds.NOW_PLAYING -> R.string.media_center_title
    HomeCardIds.CONTROL -> R.string.home_card_control
    HomeCardIds.SEND -> R.string.home_card_send
    HomeCardIds.SOUND -> R.string.home_card_sound
    HomeCardIds.SYSTEM_POWER -> R.string.home_card_system_power
    HomeCardIds.LOCAL_SEND -> R.string.localsend_card_title
    HomeCardIds.CLIPBOARD -> R.string.clipboard_history_title
    HomeCardIds.TIMELINE -> R.string.timeline_title
    else -> R.string.home_card_pc
}

/** One-line description shown in the Add cards sheet. */
@StringRes
internal fun homeCardDescriptionRes(cardId: String): Int = when (cardId) {
    HomeCardIds.NOW_PLAYING -> R.string.home_card_desc_now_playing
    HomeCardIds.CONTROL -> R.string.home_card_desc_control
    HomeCardIds.SEND -> R.string.home_card_desc_send
    HomeCardIds.SOUND -> R.string.home_card_desc_sound
    HomeCardIds.SYSTEM_POWER -> R.string.home_card_desc_system_power
    HomeCardIds.LOCAL_SEND -> R.string.home_card_desc_localsend
    HomeCardIds.CLIPBOARD -> R.string.home_card_desc_clipboard
    HomeCardIds.TIMELINE -> R.string.home_card_desc_timeline
    else -> R.string.home_card_desc_control
}

/** Short chip label for a [CardSize] (S / M / L). */
@StringRes
internal fun cardSizeShortRes(size: CardSize): Int = when (size) {
    CardSize.S -> R.string.home_size_s_short
    CardSize.M -> R.string.home_size_m_short
    CardSize.L -> R.string.home_size_l_short
}

/** Full spoken/menu label for a [CardSize] (Small / Medium / Large). */
@StringRes
internal fun cardSizeNameRes(size: CardSize): Int = when (size) {
    CardSize.S -> R.string.home_size_small
    CardSize.M -> R.string.home_size_medium
    CardSize.L -> R.string.home_size_large
}

/** Localized label for an item inside a card's "Choose what it shows" sheet. */
@StringRes
internal fun homeCardItemLabelRes(cardId: String, itemId: String): Int = when (cardId) {
    HomeCardIds.CONTROL -> when (itemId) {
        HomeCardItemIds.REMOTE -> R.string.action_remote_pc
        HomeCardItemIds.DECK -> R.string.action_deck_pc
        HomeCardItemIds.DESK -> R.string.action_desk_pc
        HomeCardItemIds.WEBCAM -> R.string.action_webcam_pc
        else -> R.string.action_remote_pc
    }
    HomeCardIds.SEND -> when (itemId) {
        HomeCardItemIds.SEND_FILES -> R.string.action_send_files
        HomeCardItemIds.SEND_FOLDER -> R.string.action_send_folder
        HomeCardItemIds.SEND_CLIPBOARD -> R.string.action_send_clipboard
        HomeCardItemIds.BROWSE_PC_FILES -> R.string.action_browse_pc_files
        HomeCardItemIds.CHAT -> R.string.action_chat
        else -> R.string.action_send_files
    }
    HomeCardIds.SYSTEM_POWER -> when (itemId) {
        HomeCardItemIds.RADIOS -> R.string.home_item_radios
        HomeCardItemIds.RECORD -> R.string.action_record_pc
        HomeCardItemIds.RING -> R.string.action_ring_pc
        HomeCardItemIds.UNLOCK -> R.string.action_unlock_pc
        HomeCardItemIds.LOCK -> R.string.action_lock_pc
        HomeCardItemIds.SLEEP -> R.string.action_sleep_pc
        HomeCardItemIds.HIBERNATE -> R.string.action_hibernate_pc
        HomeCardItemIds.SHUTDOWN -> R.string.action_shutdown_pc
        HomeCardItemIds.RESTART -> R.string.action_restart_pc
        else -> R.string.action_lock_pc
    }
    HomeCardIds.PEER -> when (itemId) {
        HomeCardItemIds.PEER_RING -> R.string.action_ring_device
        HomeCardItemIds.PEER_SEND_FILES -> R.string.action_send_files
        HomeCardItemIds.PEER_SEND_CLIPBOARD -> R.string.action_send_clipboard
        HomeCardItemIds.PEER_CHAT -> R.string.action_chat
        HomeCardItemIds.PEER_CONTROL -> R.string.peer_control
        else -> R.string.action_send_files
    }
    else -> R.string.action_remote_pc
}

/** Schematic vector icon for each Home card id (used in Add cards previews). */
internal fun homeCardIcon(cardId: String): ImageVector = when (cardId) {
    HomeCardIds.PC, HomeCardIds.PEER -> RemotePcIcon
    HomeCardIds.NOW_PLAYING -> MusicNoteIcon
    HomeCardIds.CONTROL -> DeckGridIcon
    HomeCardIds.SEND -> SendArrowIcon
    HomeCardIds.SOUND -> SpeakerWaveIcon
    HomeCardIds.SYSTEM_POWER -> PowerButtonIcon
    HomeCardIds.LOCAL_SEND -> WifiRadioIcon
    HomeCardIds.CLIPBOARD -> ClipboardIcon
    HomeCardIds.TIMELINE -> HistoryClockIcon
    else -> DashboardGridIcon
}

internal fun homeStrokeVector(name: String, svgPath: String, strokeWidth: Float = 1.9f): ImageVector {
    val nodes = PathParser().parsePathString(svgPath).toNodes()
    return ImageVector.Builder(
        name = name,
        defaultWidth = 24.dp,
        defaultHeight = 24.dp,
        viewportWidth = 24f,
        viewportHeight = 24f,
    ).addPath(
        pathData = nodes,
        fill = null,
        stroke = SolidColor(Color.White),
        strokeLineWidth = strokeWidth,
        strokeLineCap = StrokeCap.Round,
        strokeLineJoin = StrokeJoin.Round,
    ).build()
}

internal val EditPencilIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "EditPencil",
        svgPath = "M4,20H8L19,9L15,5L4,16Z M13.5,6.5L17.5,10.5",
    )
}

internal val UndoArrowIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "UndoArrow",
        svgPath = "M9,14L4,9L9,4 M4,9H14.5A5.5,5.5 0 0,1 14.5,20H11",
    )
}

internal val RedoArrowIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "RedoArrow",
        svgPath = "M15,14L20,9L15,4 M20,9H9.5A5.5,5.5 0 0,0 9.5,20H13",
    )
}

internal val PlusActionIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "PlusAction",
        svgPath = "M12,5V19 M5,12H19",
    )
}

internal val CheckMarkIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "CheckMark",
        svgPath = "M5,12.5L9.8,17.2L19,7.5",
        strokeWidth = 2.1f,
    )
}

internal val GripDotsIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "GripDots",
        svgPath = "M9,6H9.01 M15,6H15.01 M9,12H9.01 M15,12H15.01 M9,18H9.01 M15,18H15.01",
        strokeWidth = 2.6f,
    )
}

internal val ArrowUpIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "ArrowUp",
        svgPath = "M12,19V5 M6.5,10.5L12,5L17.5,10.5",
    )
}

internal val ArrowDownIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "ArrowDown",
        svgPath = "M12,5V19 M6.5,13.5L12,19L17.5,13.5",
    )
}

internal val EyeOffIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "EyeOff",
        svgPath = "M3,3L21,21 M10.6,6.1A9.8,9.8 0 0,1 12,6C17,6 20.5,10.5 21,12C20.7,12.8 19.8,14.3 18.4,15.6 M6.5,7.6C4.5,9 3.3,10.9 3,12C3.5,13.5 7,18 12,18A9.6,9.6 0 0,0 16.4,17",
    )
}

internal val SlidersTuneIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "SlidersTune",
        svgPath = "M4,7H14 M18,7H20 M16,5A2,2 0 1,1 15.99,5Z M4,17H8 M12,17H20 M10,15A2,2 0 1,1 9.99,15Z",
    )
}

internal val LockPadlockIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "LockPadlock",
        svgPath = "M5,11H19A2,2 0 0,1 21,13V19A2,2 0 0,1 19,21H5A2,2 0 0,1 3,19V13A2,2 0 0,1 5,11Z M8,11V8A4,4 0 0,1 16,8V11",
    )
}

internal val UnlockPadlockIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "UnlockPadlock",
        svgPath = "M5,11H19A2,2 0 0,1 21,13V19A2,2 0 0,1 19,21H5A2,2 0 0,1 3,19V13A2,2 0 0,1 5,11Z M8,11V8A4,4 0 0,1 15.6,6.4",
    )
}

internal val SleepMoonIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "SleepMoon",
        svgPath = "M20,14A8,8 0 1,1 10,4A6.5,6.5 0 0,0 20,14Z",
    )
}

internal val PowerButtonIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "PowerButton",
        svgPath = "M12,3V11 M7.2,6.2A7.5,7.5 0 1,0 16.8,6.2",
    )
}

internal val RestartLoopIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "RestartLoop",
        svgPath = "M20,12A8,8 0 1,1 17.6,6.3L20,8.5 M20,4V8.5H15.5",
    )
}

internal val WifiRadioIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "WifiRadio",
        svgPath = "M3,9.5A14,14 0 0,1 21,9.5 M6.5,13A9,9 0 0,1 17.5,13 M10,16.5A4,4 0 0,1 14,16.5 M12,19.5H12.01",
    )
}

internal val MusicNoteIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "MusicNote",
        svgPath = "M9,18V6L20,4V16 M9,18A2.5,2.5 0 1,1 6.5,15.5A2.5,2.5 0 0,1 9,18Z M20,16A2.5,2.5 0 1,1 17.5,13.5A2.5,2.5 0 0,1 20,16Z",
    )
}

internal val SpeakerWaveIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "SpeakerWave",
        svgPath = "M4,9.5H8L13,5V19L8,14.5H4Z M16,9.5A4,4 0 0,1 16,14.5 M18.5,7A7.5,7.5 0 0,1 18.5,17",
    )
}

internal val HistoryClockIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "HistoryClock",
        svgPath = "M4,12A8,8 0 1,0 6.4,6.3L4,8.5 M4,4V8.5H8.5 M12,8V12L15,14",
    )
}

internal val DashboardGridIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "DashboardGrid",
        svgPath = "M4,4H10A1.5,1.5 0 0,1 11.5,5.5V11.5A1.5,1.5 0 0,1 10,13H4A1.5,1.5 0 0,1 2.5,11.5V5.5A1.5,1.5 0 0,1 4,4Z M14,4H20A1.5,1.5 0 0,1 21.5,5.5V8.5A1.5,1.5 0 0,1 20,10H14A1.5,1.5 0 0,1 12.5,8.5V5.5A1.5,1.5 0 0,1 14,4Z M14,13H20A1.5,1.5 0 0,1 21.5,14.5V18.5A1.5,1.5 0 0,1 20,20H14A1.5,1.5 0 0,1 12.5,18.5V14.5A1.5,1.5 0 0,1 14,13Z M4,16H10A1.5,1.5 0 0,1 11.5,17.5V18.5A1.5,1.5 0 0,1 10,20H4A1.5,1.5 0 0,1 2.5,18.5V17.5A1.5,1.5 0 0,1 4,16Z",
    )
}

internal val ChatBubbleIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "ChatBubble",
        svgPath = "M5,5H19A1.5,1.5 0 0,1 20.5,6.5V15.5A1.5,1.5 0 0,1 19,17H9L4.5,20V6.5A1.5,1.5 0 0,1 5,5Z",
    )
}

internal val RemotePcIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "RemotePc",
        svgPath = "M2,6A2.5,2.5 0 0,1 4.5,3.5H19.5A2.5,2.5 0 0,1 22,6V15A2.5,2.5 0 0,1 19.5,17.5H4.5A2.5,2.5 0 0,1 2,15Z M8,21H16 M12,17.5V21",
    )
}

internal val DeckGridIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "DeckGrid",
        svgPath = "M3.5,5.5A2,2 0 0,1 5.5,3.5H9.5A2,2 0 0,1 11.5,5.5V9.5A2,2 0 0,1 9.5,11.5H5.5A2,2 0 0,1 3.5,9.5Z M12.5,5.5A2,2 0 0,1 14.5,3.5H18.5A2,2 0 0,1 20.5,5.5V9.5A2,2 0 0,1 18.5,11.5H14.5A2,2 0 0,1 12.5,9.5Z M3.5,14.5A2,2 0 0,1 5.5,12.5H9.5A2,2 0 0,1 11.5,14.5V18.5A2,2 0 0,1 9.5,20.5H5.5A2,2 0 0,1 3.5,18.5Z M12.5,14.5A2,2 0 0,1 14.5,12.5H18.5A2,2 0 0,1 20.5,14.5V18.5A2,2 0 0,1 18.5,20.5H14.5A2,2 0 0,1 12.5,18.5Z",
    )
}

internal val CameraLensIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "CameraLens",
        svgPath = "M15.5,10.2L20.2,7.3A1,1 0 0,1 21.7,8.1V15.9A1,1 0 0,1 20.2,16.7L15.5,13.8 M2.5,8A2.5,2.5 0 0,1 5,5.5H13A2.5,2.5 0 0,1 15.5,8V16A2.5,2.5 0 0,1 13,18.5H5A2.5,2.5 0 0,1 2.5,16Z",
    )
}

internal val SendArrowIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "SendArrow",
        svgPath = "M12,16V4 M7,9L12,4L17,9 M4,20H20",
    )
}

internal val ChevronDownIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "ChevronDown",
        svgPath = "M6,9L12,15L18,9",
        strokeWidth = 2.2f,
    )
}

internal val DeskClockIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "DeskClock",
        svgPath = "M3,7A2.5,2.5 0 0,1 5.5,4.5H18.5A2.5,2.5 0 0,1 21,7V17A2.5,2.5 0 0,1 18.5,19.5H5.5A2.5,2.5 0 0,1 3,17Z M12,8.5V12L14.5,13.5",
    )
}

internal val FolderIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "Folder",
        svgPath = "M20,19.5A2,2 0 0,0 22,17.5V8.5A2,2 0 0,0 20,6.5H12.1A2,2 0 0,1 10.4,5.6L9.5,4.4A2,2 0 0,0 7.9,3.5H4A2,2 0 0,0 2,5.5V17.5A2,2 0 0,0 4,19.5Z",
    )
}

internal val ClipboardIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "Clipboard",
        svgPath = "M9,3.5H15A1.5,1.5 0 0,1 16.5,5V5.5A1.5,1.5 0 0,1 15,7H9A1.5,1.5 0 0,1 7.5,5.5V5A1.5,1.5 0 0,1 9,3.5Z M16.5,5H18A2.5,2.5 0 0,1 20.5,7.5V19A2.5,2.5 0 0,1 18,21.5H6A2.5,2.5 0 0,1 3.5,19V7.5A2.5,2.5 0 0,1 6,5H7.5",
    )
}

internal val PcFolderIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "PcFolder",
        svgPath = "M20,19.5A2,2 0 0,0 22,17.5V8.5A2,2 0 0,0 20,6.5H12.1A2,2 0 0,1 10.4,5.6L9.5,4.4A2,2 0 0,0 7.9,3.5H4A2,2 0 0,0 2,5.5V17.5A2,2 0 0,0 4,19.5Z M9,13H15 M12,10.5L14.5,13L12,15.5",
    )
}

internal val MicIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "Mic",
        svgPath = "M12,2.5A3.2,3.2 0 0,1 15.2,5.7V11.3A3.2,3.2 0 0,1 8.8,11.3V5.7A3.2,3.2 0 0,1 12,2.5Z M18.5,10.5V11.3A6.5,6.5 0 0,1 5.5,11.3V10.5 M12,17.8V21.5 M8.5,21.5H15.5",
    )
}

internal val BellIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "Bell",
        svgPath = "M6,8.5A6,6 0 0,1 18,8.5C18,14.5 20.2,16.5 20.2,16.5H3.8C3.8,16.5 6,14.5 6,8.5 M10.2,20A2.1,2.1 0 0,0 13.8,20",
    )
}

internal val LinkChainIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "LinkChain",
        svgPath = "M10,14A4.5,4.5 0 0,0 16.4,14L19.2,11.2A4.5,4.5 0 0,0 12.8,4.8L11.2,6.4 M14,10A4.5,4.5 0 0,0 7.6,10L4.8,12.8A4.5,4.5 0 0,0 11.2,19.2L12.8,17.6",
    )
}

internal val CloseQueueIcon: ImageVector by lazy {
    homeStrokeVector(
        name = "CloseQueue",
        svgPath = "M6,6L18,18 M18,6L6,18",
    )
}
