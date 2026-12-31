// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import androidx.annotation.PluralsRes
import androidx.annotation.StringRes
import app.nectarlink.android.R
import app.nectarlink.android.ui.guide.GuideHighlightTarget

/** This phone's power level, as Settings shows it. */
internal enum class PowerLevel(@StringRes val title: Int) {
    STANDARD(R.string.walkthrough_power_standard_title),
    ASSIST(R.string.walkthrough_power_assist_title),
    ELEVATED(R.string.walkthrough_power_elevated_title),
}

/**
 * The level the phone is at: Elevated while its helper runs (or the system add-on covers
 * it), Assist while the accessibility service is on, else Standard.
 */
internal fun powerLevel(elevatedRunning: Boolean, assistOn: Boolean): PowerLevel = when {
    elevatedRunning -> PowerLevel.ELEVATED
    assistOn -> PowerLevel.ASSIST
    else -> PowerLevel.STANDARD
}

/** Something the phone needs from the user, for the card at the top of Settings. */
internal enum class NeedsYou(
    @StringRes val title: Int,
    @StringRes val body: Int,
    @StringRes val action: Int,
    /** The row that fixes it, where "And N more" and the row's own page agree. */
    val row: SettingRow,
    /**
     * A permission only some features use, listed only once something wants it ([NeedsInputs.wanted]).
     * Until then its section says "1 off" quietly.
     */
    val optional: Boolean = false,
    /** What a paired PC's `perm.ask` calls it (`permission:sms`), for the optional ones. */
    val askedAs: String? = null,
) {
    NOTIFICATIONS(R.string.needs_notifications_title, R.string.needs_notifications_body, R.string.action_allow, SettingRow.PERM_NOTIFICATIONS),
    BACKGROUND(R.string.needs_background_title, R.string.needs_background_body, R.string.action_allow, SettingRow.PERM_BACKGROUND),
    ELEVATED_STOPPED(R.string.needs_elevated_title, R.string.needs_elevated_body, R.string.clip_action_open, SettingRow.POWER_ELEVATED),
    SMS(R.string.needs_sms_title, R.string.needs_sms_body, R.string.action_allow, SettingRow.PERM_SMS, optional = true, askedAs = "sms"),
    CALLS(R.string.needs_calls_title, R.string.needs_calls_body, R.string.action_allow, SettingRow.PERM_CALLS, optional = true, askedAs = "phone"),
    CONTACTS(R.string.needs_contacts_title, R.string.needs_contacts_body, R.string.action_allow, SettingRow.PERM_CONTACTS, optional = true, askedAs = "contacts"),
    PHOTOS(R.string.needs_photos_title, R.string.needs_photos_body, R.string.action_allow, SettingRow.PERM_PHOTOS, optional = true, askedAs = "photos"),
}

/** What [needsYou] looks at: the phone's permissions, whether Elevated stopped, and what's wanted. */
internal data class NeedsInputs(
    val notificationAccess: Boolean,
    val backgroundUnrestricted: Boolean,
    val smsAccess: Boolean,
    val callAccess: Boolean,
    val contactsAccess: Boolean,
    val photoAccess: Boolean,
    /** Elevated was set up and has stopped or failed, and the add-on doesn't cover it. */
    val elevatedStopped: Boolean,
    /** The optional ones something wants: a paired PC asked for them when someone tried the feature there. */
    val wanted: Set<NeedsYou> = emptySet(),
)

/** Everything that's off, wanted or not, most important first: what Power's "N off" counts. */
internal fun everythingOff(inputs: NeedsInputs): List<NeedsYou> = buildList {
    if (!inputs.notificationAccess) add(NeedsYou.NOTIFICATIONS)
    if (!inputs.backgroundUnrestricted) add(NeedsYou.BACKGROUND)
    if (inputs.elevatedStopped) add(NeedsYou.ELEVATED_STOPPED)
    if (!inputs.smsAccess) add(NeedsYou.SMS)
    if (!inputs.callAccess) add(NeedsYou.CALLS)
    if (!inputs.contactsAccess) add(NeedsYou.CONTACTS)
    if (!inputs.photoAccess) add(NeedsYou.PHOTOS)
}

/**
 * What needs the user, most important first. A power level the user hasn't picked is a
 * choice, not a problem: Standard and Assist never show here, only Elevated that stopped.
 * Texts, calls, contacts and photos show only once something wants them: someone who never
 * sends texts from a PC isn't told "Texts don't reach your PC" forever.
 */
internal fun needsYou(inputs: NeedsInputs): List<NeedsYou> =
    everythingOff(inputs).filter { !it.optional || it in inputs.wanted }

/** The optional needs for the permissions paired PCs asked for ([NeedsYou.askedAs]). */
internal fun wantedFor(asked: Set<String>): Set<NeedsYou> =
    NeedsYou.entries.filterTo(mutableSetOf()) { it.optional && it.askedAs in asked }

/** The card shows up to this many, then "And N more". */
internal const val NEEDS_YOU_SHOWN = 3

/** The card's rows and how many more there are past them. */
internal fun needsYouCard(all: List<NeedsYou>): Pair<List<NeedsYou>, Int> =
    all.take(NEEDS_YOU_SHOWN) to (all.size - NEEDS_YOU_SHOWN).coerceAtLeast(0)

/** A string resource used as another string's argument ("Low" in "Low buffer"). */
internal data class ResArg(@StringRes val id: Int)

/** One part of a section's summary line; parts join with " · ". */
internal sealed interface SummaryPart {
    data class Res(@StringRes val id: Int, val args: List<Any> = emptyList()) : SummaryPart
    data class Plural(@PluralsRes val id: Int, val count: Int) : SummaryPart
    data class Text(val text: String) : SummaryPart
}

/** What the section summaries say, read from the phone's state and the app's settings. */
internal data class SummaryInputs(
    val level: PowerLevel,
    /** Everything off on Power's page ([everythingOff]), wanted or not. */
    val off: Int,
    val notificationAccess: Boolean,
    val quietWhileUsingPc: Boolean,
    val callsOff: Int,
    val clipboardInBackground: Boolean,
    val localSend: Boolean,
    /** The app received files show in, or null for Android's Downloads. */
    val receivedIn: String?,
    val resolution: Int,
    val frameRate: Int,
    val touchpad: Float,
    @StringRes val buffer: Int,
    val pcMedia: Boolean,
    val usbOnly: Boolean,
    val mobileData: Boolean,
    val bluetooth: Boolean,
    val runInBackground: Boolean,
    val backgroundUnrestricted: Boolean,
    /** The unplug alert's level while alerts are on, else null. */
    val unplugAt: Int?,
    val themeName: String,
    @StringRes val mode: Int,
    val language: String?,
    @StringRes val timeline: Int,
    val dailyCount: Boolean,
    val version: String,
)

/** The one line under a section on the home list: what's inside, or what's off. */
internal fun sectionSummary(section: SettingsSection, s: SummaryInputs): List<SummaryPart> = when (section) {
    SettingsSection.POWER -> listOf(
        SummaryPart.Res(s.level.title),
        if (s.off > 0) SummaryPart.Plural(R.plurals.settings_sum_off, s.off) else SummaryPart.Res(R.string.settings_sum_all_allowed),
    )
    SettingsSection.NOTIFICATIONS -> when {
        !s.notificationAccess -> listOf(SummaryPart.Res(R.string.needs_notifications_body))
        s.quietWhileUsingPc -> listOf(SummaryPart.Res(R.string.settings_sum_on), SummaryPart.Res(R.string.settings_quiet_while_using_pc))
        else -> listOf(SummaryPart.Res(R.string.settings_sum_on))
    }
    SettingsSection.CALLS -> listOf(
        if (s.callsOff > 0) SummaryPart.Plural(R.plurals.settings_sum_off, s.callsOff) else SummaryPart.Res(R.string.settings_sum_calls_allowed),
    )
    SettingsSection.CLIPBOARD -> listOf(
        SummaryPart.Res(if (s.clipboardInBackground) R.string.settings_sum_clip_background else R.string.settings_sum_clip_by_hand),
    )
    SettingsSection.FILES -> buildList {
        if (s.localSend) add(SummaryPart.Res(R.string.settings_sum_localsend_on))
        add(
            if (s.receivedIn == null) {
                SummaryPart.Res(R.string.settings_sum_received_downloads)
            } else {
                SummaryPart.Res(R.string.settings_sum_received_in, listOf(s.receivedIn))
            },
        )
    }
    SettingsSection.SCREEN -> listOf(
        SummaryPart.Res(
            when (s.resolution) {
                480 -> R.string.pc_mirror_quality_480p
                1080 -> R.string.pc_mirror_quality_1080p
                1440 -> R.string.pc_mirror_quality_1440p
                else -> R.string.pc_mirror_quality_720p
            },
        ),
        SummaryPart.Res(R.string.pc_mirror_fps, listOf(s.frameRate)),
        SummaryPart.Res(R.string.settings_sum_touchpad, listOf(s.touchpad)),
    )
    SettingsSection.SOUND -> buildList {
        if (s.pcMedia) add(SummaryPart.Res(R.string.settings_sum_pc_media))
        add(SummaryPart.Res(R.string.settings_sum_buffer, listOf(ResArg(s.buffer))))
    }
    SettingsSection.CONNECTION -> when {
        s.usbOnly -> listOf(SummaryPart.Res(R.string.settings_usb_only_title))
        else -> buildList {
            add(SummaryPart.Res(if (s.mobileData) R.string.settings_sum_wifi_and_data else R.string.settings_sum_wifi))
            if (s.bluetooth) add(SummaryPart.Res(R.string.settings_sum_bluetooth))
        }
    }
    SettingsSection.BATTERY -> buildList {
        add(
            SummaryPart.Res(
                when {
                    !s.runInBackground -> R.string.settings_sum_only_while_open
                    !s.backgroundUnrestricted -> R.string.needs_background_title
                    else -> R.string.settings_sum_runs_in_background
                },
            ),
        )
        s.unplugAt?.let { add(SummaryPart.Res(R.string.settings_sum_unplug_at, listOf(it))) }
    }
    SettingsSection.APPEARANCE -> buildList {
        add(SummaryPart.Text(s.themeName))
        add(SummaryPart.Res(s.mode))
        s.language?.let { add(SummaryPart.Text(it)) }
    }
    SettingsSection.STORAGE -> buildList {
        add(SummaryPart.Res(R.string.settings_sum_timeline, listOf(ResArg(s.timeline))))
        if (s.dailyCount) add(SummaryPart.Res(R.string.settings_sum_daily_count))
    }
    SettingsSection.HELP -> listOf(SummaryPart.Res(R.string.about_version, listOf(s.version)))
}

/**
 * Where a guide's "Show me" or a PC's ask opens. [row] picks a permission's own row when
 * the ask names one; [pcId] opens that device's page for its "allow:" asks.
 */
internal fun settingsLinkFor(target: GuideHighlightTarget, row: String? = null, pcId: String? = null): SettingsLink? {
    fun section(s: SettingsSection, default: SettingRow) = SettingsLink(SettingsPage.Section(s), row ?: default.key)
    return when (target) {
        GuideHighlightTarget.SETTINGS_DEVICES ->
            if (pcId != null) SettingsLink(SettingsPage.Device(pcId), row) else SettingsLink(SettingsPage.Home, SettingRow.PAIR.key)
        GuideHighlightTarget.SETTINGS_NOTIFICATIONS -> section(SettingsSection.NOTIFICATIONS, SettingRow.PERM_NOTIFICATIONS)
        GuideHighlightTarget.SETTINGS_CONTROL -> {
            // A permission ask names its row; it may sit in Screen and control.
            val place = row?.let(SettingRow::byKey)?.place as? RowPlace.InSection
            SettingsLink(SettingsPage.Section(place?.section ?: SettingsSection.POWER), row ?: SettingRow.POWER_LEVEL.key)
        }
        GuideHighlightTarget.SETTINGS_BACKGROUND -> section(SettingsSection.BATTERY, SettingRow.PERM_BACKGROUND)
        GuideHighlightTarget.SETTINGS_CALLS_CONTACTS -> section(SettingsSection.CALLS, SettingRow.PERM_CALLS)
        GuideHighlightTarget.SETTINGS_PHOTOS_STORAGE -> section(SettingsSection.FILES, SettingRow.PERM_PHOTOS)
        GuideHighlightTarget.SETTINGS_CLIPBOARD -> section(SettingsSection.CLIPBOARD, SettingRow.CLIP_BACKGROUND)
        GuideHighlightTarget.SETTINGS_LOCALSEND -> section(SettingsSection.FILES, SettingRow.LOCALSEND)
        GuideHighlightTarget.SETTINGS_SCREEN -> section(SettingsSection.SCREEN, SettingRow.PERM_DND)
        GuideHighlightTarget.SETTINGS_CONNECTION -> section(SettingsSection.CONNECTION, SettingRow.MOBILE_DATA)
        GuideHighlightTarget.SETTINGS_WIDGETS -> section(SettingsSection.APPEARANCE, SettingRow.WIDGETS)
        else -> null
    }
}

/** A PC's "Ask on phone" for its away limits (#862): that PC's own page for them. */
internal fun awayLinkFor(pcId: String): SettingsLink =
    SettingsLink(SettingsPage.Sub(SettingsSub.AWAY, pcId), SettingRow.AWAY_NOTIFY.key)

/** Home's Share Wi-Fi: that PC's page for it. */
internal fun wifiLinkFor(pcId: String): SettingsLink = SettingsLink(SettingsPage.Sub(SettingsSub.WIFI, pcId))

/** A settings file opened with NectarLink: the row that imports one. */
internal fun importLink(): SettingsLink =
    SettingsLink(SettingsPage.Section(SettingsSection.STORAGE), SettingRow.IMPORT_SETTINGS.key)

/** An "update available" notification: Help and about, landed on the update card. */
internal fun updateLink(): SettingsLink =
    SettingsLink(SettingsPage.Section(SettingsSection.HELP), SettingRow.UPDATE_CHECK.key)
