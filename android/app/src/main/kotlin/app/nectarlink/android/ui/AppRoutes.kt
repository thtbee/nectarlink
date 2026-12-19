// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui

import app.nectarlink.android.ui.guide.GuideHighlightTarget

internal enum class Tab { Home, Settings }

internal sealed interface ScreenRoute {
    data object Starting : ScreenRoute
    data class Failed(val message: String) : ScreenRoute
    data object Walkthrough : ScreenRoute
    data object FeaturesGuide : ScreenRoute
    data object Report : ScreenRoute
    data class YourReports(val focus: String) : ScreenRoute
    data object Pairing : ScreenRoute
    data class Webcam(val pcId: String) : ScreenRoute
    data class Recorder(val pcId: String) : ScreenRoute
    data class Deck(val pcId: String) : ScreenRoute
    data class Desk(val pcId: String) : ScreenRoute
    data class Remote(val pcId: String) : ScreenRoute
    data class Chat(val deviceId: String) : ScreenRoute
    data object Main : ScreenRoute
}

/**
 * The screen for a PC's feature, if one is open. The Desk clock stays open under
 * the Deck and the remote it opens, so Back from either lands on the clock (#1356).
 */
internal fun pcFeatureRoute(
    chat: String?,
    webcam: String?,
    record: String?,
    deck: String?,
    remote: String?,
    desk: String?,
): ScreenRoute? = when {
    chat != null -> ScreenRoute.Chat(chat)
    webcam != null -> ScreenRoute.Webcam(webcam)
    record != null -> ScreenRoute.Recorder(record)
    deck != null -> ScreenRoute.Deck(deck)
    remote != null -> ScreenRoute.Remote(remote)
    desk != null -> ScreenRoute.Desk(desk)
    else -> null
}

/** The tab a guide or permission target sits on. */
internal fun tabFor(target: GuideHighlightTarget): Tab = when (target) {
    GuideHighlightTarget.HOME_PAIR_PC,
    GuideHighlightTarget.HOME_PC_CARD,
    GuideHighlightTarget.HOME_PC_AUDIO,
    GuideHighlightTarget.HOME_CLIPBOARD_HISTORY,
    GuideHighlightTarget.HOME_TIMELINE,
    GuideHighlightTarget.HOME_SEND_QUEUE,
    GuideHighlightTarget.HOME_SETUP_PERMISSIONS,
    GuideHighlightTarget.HOME_LOCALSEND -> Tab.Home
    GuideHighlightTarget.SETTINGS_DEVICES,
    GuideHighlightTarget.SETTINGS_NOTIFICATIONS,
    GuideHighlightTarget.SETTINGS_CONTROL,
    GuideHighlightTarget.SETTINGS_BACKGROUND,
    GuideHighlightTarget.SETTINGS_CALLS_CONTACTS,
    GuideHighlightTarget.SETTINGS_PHOTOS_STORAGE,
    GuideHighlightTarget.SETTINGS_CLIPBOARD,
    GuideHighlightTarget.SETTINGS_LOCALSEND,
    GuideHighlightTarget.SETTINGS_DATA_STORAGE,
    GuideHighlightTarget.SETTINGS_SCREEN,
    GuideHighlightTarget.SETTINGS_CONNECTION -> Tab.Settings
}
