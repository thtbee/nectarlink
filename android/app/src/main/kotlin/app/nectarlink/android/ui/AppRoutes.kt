// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
    data object Timeline : ScreenRoute
    data object ClipboardHistory : ScreenRoute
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

/**
 * Which screens are open over the tabs, whichever of them is on top. The top one is the
 * [route]; [without] it, the next one is: where Back leads.
 */
internal data class NavPlace(
    val walkthrough: Boolean = false,
    val featuresGuide: Boolean = false,
    /** Your reports at a report ("" for the list), or null while closed. */
    val yourReports: String? = null,
    val report: Boolean = false,
    val pairing: Boolean = false,
    val chat: String? = null,
    val timeline: Boolean = false,
    val clipboard: Boolean = false,
    val webcam: String? = null,
    val record: String? = null,
    val deck: String? = null,
    val remote: String? = null,
    val desk: String? = null,
) {
    val route: ScreenRoute
        get() = when {
            walkthrough -> ScreenRoute.Walkthrough
            featuresGuide -> ScreenRoute.FeaturesGuide
            yourReports != null -> ScreenRoute.YourReports(yourReports)
            report -> ScreenRoute.Report
            pairing -> ScreenRoute.Pairing
            else -> chat?.let { ScreenRoute.Chat(it) }
                ?: ScreenRoute.Timeline.takeIf { timeline }
                ?: ScreenRoute.ClipboardHistory.takeIf { clipboard }
                ?: pcFeatureRoute(chat = null, webcam = webcam, record = record, deck = deck, remote = remote, desk = desk)
                ?: ScreenRoute.Main
        }

    /** The same with [closed] gone from the top. */
    fun without(closed: ScreenRoute): NavPlace = when (closed) {
        ScreenRoute.Walkthrough -> copy(walkthrough = false)
        ScreenRoute.FeaturesGuide -> copy(featuresGuide = false)
        is ScreenRoute.YourReports -> copy(yourReports = null)
        ScreenRoute.Report -> copy(report = false)
        ScreenRoute.Pairing -> copy(pairing = false)
        is ScreenRoute.Chat -> copy(chat = null)
        ScreenRoute.Timeline -> copy(timeline = false)
        ScreenRoute.ClipboardHistory -> copy(clipboard = false)
        is ScreenRoute.Webcam -> copy(webcam = null)
        is ScreenRoute.Recorder -> copy(record = null)
        is ScreenRoute.Deck -> copy(deck = null)
        is ScreenRoute.Remote -> copy(remote = null)
        is ScreenRoute.Desk -> copy(desk = null)
        ScreenRoute.Starting, is ScreenRoute.Failed, ScreenRoute.Main -> this
    }
}

/** The tab a guide or permission target sits on. */
internal fun tabFor(target: GuideHighlightTarget): Tab = when (target) {
    GuideHighlightTarget.HOME_PAIR_PC,
    GuideHighlightTarget.HOME_PC_CARD,
    GuideHighlightTarget.HOME_PC_AUDIO,
    GuideHighlightTarget.HOME_CLIPBOARD_HISTORY,
    GuideHighlightTarget.HOME_TIMELINE,
    GuideHighlightTarget.HOME_SEND_QUEUE,
    GuideHighlightTarget.HOME_SETUP_PERMISSIONS -> Tab.Home
    GuideHighlightTarget.SETTINGS_DEVICES,
    GuideHighlightTarget.SETTINGS_NOTIFICATIONS,
    GuideHighlightTarget.SETTINGS_CONTROL,
    GuideHighlightTarget.SETTINGS_BACKGROUND,
    GuideHighlightTarget.SETTINGS_CALLS_CONTACTS,
    GuideHighlightTarget.SETTINGS_PHOTOS_STORAGE,
    GuideHighlightTarget.SETTINGS_CLIPBOARD,
    GuideHighlightTarget.SETTINGS_LOCALSEND,
    GuideHighlightTarget.SETTINGS_SCREEN,
    GuideHighlightTarget.SETTINGS_CONNECTION,
    GuideHighlightTarget.SETTINGS_WIDGETS -> Tab.Settings
}
