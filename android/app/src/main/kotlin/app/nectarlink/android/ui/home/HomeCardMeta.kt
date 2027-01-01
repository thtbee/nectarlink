// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIcons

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
    HomeCardIds.SEND_QUEUE -> R.string.home_card_send_queue
    HomeCardIds.TRANSFERS -> R.string.transfers_title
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
    HomeCardIds.PEER -> when (itemId) {
        HomeCardItemIds.PEER_RING -> R.string.action_ring_device
        HomeCardItemIds.PEER_SEND_FILES -> R.string.action_send_files
        HomeCardItemIds.PEER_SEND_CLIPBOARD -> R.string.action_send_clipboard
        HomeCardItemIds.PEER_CHAT -> R.string.action_chat
        HomeCardItemIds.PEER_CONTROL -> R.string.peer_control
        HomeCardItemIds.PEER_SCREEN -> R.string.see_screen
        else -> R.string.action_send_files
    }
    else -> pcActionLabel(itemId)
}

/** An action's label, the same on whichever of a PC's cards it sits. */
@StringRes
internal fun pcActionLabel(itemId: String): Int = when (itemId) {
    HomeCardItemIds.REMOTE -> R.string.action_remote_pc
    HomeCardItemIds.DECK -> R.string.action_deck_pc
    HomeCardItemIds.DESK -> R.string.action_desk_pc
    HomeCardItemIds.WEBCAM -> R.string.action_webcam_pc
    HomeCardItemIds.RECORD -> R.string.action_record_pc
    HomeCardItemIds.SEND_FILES -> R.string.action_send_files
    HomeCardItemIds.SEND_FOLDER -> R.string.action_send_folder
    HomeCardItemIds.SEND_CLIPBOARD -> R.string.action_send_clipboard
    HomeCardItemIds.BROWSE_PC_FILES -> R.string.action_browse_pc_files
    HomeCardItemIds.CHAT -> R.string.action_chat
    HomeCardItemIds.SHARE_WIFI -> R.string.action_share_wifi
    HomeCardItemIds.RADIOS -> R.string.home_item_radios
    HomeCardItemIds.BRIGHTNESS -> R.string.home_item_brightness
    HomeCardItemIds.RING -> R.string.action_ring_pc
    HomeCardItemIds.UNLOCK -> R.string.action_unlock_pc
    HomeCardItemIds.LOCK -> R.string.action_lock_pc
    HomeCardItemIds.SLEEP -> R.string.action_sleep_pc
    HomeCardItemIds.HIBERNATE -> R.string.action_hibernate_pc
    HomeCardItemIds.SHUTDOWN -> R.string.action_shutdown_pc
    HomeCardItemIds.RESTART -> R.string.action_restart_pc
    HomeCardItemIds.SCREEN_OFF -> R.string.action_screen_off_pc
    else -> R.string.action_remote_pc
}

/** Material Symbols Rounded icon for each Home card id (used in Add cards previews). */
@DrawableRes
internal fun homeCardIcon(cardId: String): Int = when (cardId) {
    HomeCardIds.PC, HomeCardIds.PEER -> NectarIcons.Desktop
    HomeCardIds.NOW_PLAYING -> NectarIcons.Music
    HomeCardIds.CONTROL -> NectarIcons.Dashboard
    HomeCardIds.SEND -> NectarIcons.Send
    HomeCardIds.SOUND -> NectarIcons.Speaker
    HomeCardIds.SYSTEM_POWER -> NectarIcons.Power
    HomeCardIds.LOCAL_SEND -> NectarIcons.Wifi
    HomeCardIds.CLIPBOARD -> NectarIcons.Clipboard
    HomeCardIds.TIMELINE -> NectarIcons.History
    HomeCardIds.SEND_QUEUE -> NectarIcons.Schedule
    HomeCardIds.TRANSFERS -> NectarIcons.Send
    else -> NectarIcons.Dashboard
}
