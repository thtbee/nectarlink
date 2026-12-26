// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import app.nectarlink.android.R
import app.nectarlink.android.notifications.PermissionAsks
import app.nectarlink.android.ui.guide.FeaturesGuideCatalog
import app.nectarlink.android.ui.guide.GuideHighlightTarget
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** The power level, the card for what needs you, section summaries and where links land. */
class SettingsLogicTest {

    private val allAllowed = NeedsInputs(
        notificationAccess = true,
        backgroundUnrestricted = true,
        smsAccess = true,
        callAccess = true,
        contactsAccess = true,
        photoAccess = true,
        elevatedStopped = false,
    )

    @Test
    fun powerLevelIsTheHighestThatRuns() {
        assertEquals(PowerLevel.STANDARD, powerLevel(elevatedRunning = false, assistOn = false))
        assertEquals(PowerLevel.ASSIST, powerLevel(elevatedRunning = false, assistOn = true))
        assertEquals(PowerLevel.ELEVATED, powerLevel(elevatedRunning = true, assistOn = false))
        assertEquals(PowerLevel.ELEVATED, powerLevel(elevatedRunning = true, assistOn = true))
    }

    @Test
    fun nothingNeedsYouWhenEverythingIsAllowed() {
        assertTrue(needsYou(allAllowed).isEmpty())
        assertEquals(emptyList<NeedsYou>() to 0, needsYouCard(emptyList()))
    }

    /** Every optional permission wanted, as if a PC asked for each. */
    private val everyOptional = NeedsYou.entries.filter { it.optional }.toSet()

    @Test
    fun whatNeedsYouComesMostImportantFirst() {
        val all = needsYou(
            allAllowed.copy(
                wanted = everyOptional,
                photoAccess = false,
                smsAccess = false,
                notificationAccess = false,
                elevatedStopped = true,
                backgroundUnrestricted = false,
                callAccess = false,
                contactsAccess = false,
            ),
        )
        assertEquals(
            listOf(
                NeedsYou.NOTIFICATIONS, NeedsYou.BACKGROUND, NeedsYou.ELEVATED_STOPPED,
                NeedsYou.SMS, NeedsYou.CALLS, NeedsYou.CONTACTS, NeedsYou.PHOTOS,
            ),
            all,
        )
    }

    @Test
    fun theCardShowsThreeThenAndNMore() {
        val four = needsYou(
            allAllowed.copy(notificationAccess = false, backgroundUnrestricted = false, smsAccess = false, photoAccess = false, wanted = everyOptional),
        )
        val (shown, more) = needsYouCard(four)
        assertEquals(listOf(NeedsYou.NOTIFICATIONS, NeedsYou.BACKGROUND, NeedsYou.SMS), shown)
        assertEquals(1, more)
        val three = needsYouCard(four.take(3))
        assertEquals(3, three.first.size)
        assertEquals(0, three.second)
    }

    @Test
    fun optionalPermissionsWaitUntilSomethingWantsThem() {
        val off = allAllowed.copy(smsAccess = false, callAccess = false, contactsAccess = false, photoAccess = false)
        // Nobody uses texts, calls, contacts or photos from a PC: nothing nags.
        assertTrue(needsYou(off).isEmpty())
        // They're still off, which Power's summary counts quietly.
        assertEquals(listOf(NeedsYou.SMS, NeedsYou.CALLS, NeedsYou.CONTACTS, NeedsYou.PHOTOS), everythingOff(off))
        // A PC asked for texts: only that one shows.
        assertEquals(listOf(NeedsYou.SMS), needsYou(off.copy(wanted = setOf(NeedsYou.SMS))))
        // Wanted but allowed: nothing to do.
        assertTrue(needsYou(allAllowed.copy(wanted = everyOptional)).isEmpty())
    }

    @Test
    fun whatTheAppNeedsShowsWhetherOrNotAnythingAsked() {
        val off = allAllowed.copy(notificationAccess = false, backgroundUnrestricted = false, elevatedStopped = true)
        assertEquals(listOf(NeedsYou.NOTIFICATIONS, NeedsYou.BACKGROUND, NeedsYou.ELEVATED_STOPPED), needsYou(off))
        assertTrue(NeedsYou.entries.filter { !it.optional }.none { it.askedAs != null })
    }

    @Test
    fun aPcsAskWantsTheMatchingPermission() {
        assertEquals(setOf(NeedsYou.SMS), wantedFor(setOf("sms")))
        assertEquals(setOf(NeedsYou.CALLS, NeedsYou.CONTACTS, NeedsYou.PHOTOS), wantedFor(setOf("phone", "contacts", "photos")))
        assertTrue(wantedFor(setOf("notification_access", "storage")).isEmpty())
        // Every optional need has a name a PC asks by, and the asks kept are exactly those.
        assertEquals(PermissionAsks.OPTIONAL, everyOptional.mapNotNull { it.askedAs }.toSet())
    }

    @Test
    fun theCardsCountIsAlwaysWhatItLists() {
        // Every mix of what's off and what's wanted: the header's count is the rows plus "And N more".
        val optional = everyOptional.toList()
        for (offBits in 0 until (1 shl 7)) {
            for (wantedBits in 0 until (1 shl optional.size)) {
                fun off(bit: Int) = offBits and (1 shl bit) != 0
                val inputs = NeedsInputs(
                    notificationAccess = !off(0),
                    backgroundUnrestricted = !off(1),
                    smsAccess = !off(2),
                    callAccess = !off(3),
                    contactsAccess = !off(4),
                    photoAccess = !off(5),
                    elevatedStopped = off(6),
                    wanted = optional.filterIndexed { i, _ -> wantedBits and (1 shl i) != 0 }.toSet(),
                )
                val needs = needsYou(inputs)
                val (shown, more) = needsYouCard(needs)
                assertEquals(needs.size, shown.size + more)
                assertTrue(shown.isNotEmpty() || needs.isEmpty())
                assertTrue(needs.size <= everythingOff(inputs).size)
            }
        }
    }

    @Test
    fun aRowFoldingAwayKeepsItsPlace() {
        assertEquals(
            listOf(NeedsYou.NOTIFICATIONS, NeedsYou.SMS, NeedsYou.CALLS),
            foldingOrder(listOf(NeedsYou.NOTIFICATIONS, NeedsYou.CALLS), setOf(NeedsYou.SMS, NeedsYou.CALLS)),
        )
        assertEquals(listOf(NeedsYou.BACKGROUND), foldingOrder(emptyList(), setOf(NeedsYou.BACKGROUND)))
    }

    @Test
    fun asksAreKeptPerPcUntilAndroidAllowsThem() {
        var asked = emptySet<String>()
        asked = PermissionAsks.askedWith(asked, "studio", "permission:sms")
        asked = PermissionAsks.askedWith(asked, "laptop", "permission:photos")
        // Not optional, or not a permission: Settings shows those anyway, or elsewhere.
        asked = PermissionAsks.askedWith(asked, "studio", "permission:notification_access")
        asked = PermissionAsks.askedWith(asked, "studio", "allow:storage")
        asked = PermissionAsks.askedWith(asked, "studio", "power")
        asked = PermissionAsks.askedWith(asked, "", "permission:phone")
        assertEquals(setOf("sms/studio", "photos/laptop"), asked)
        // Only PCs still paired count.
        assertEquals(setOf("sms", "photos"), PermissionAsks.wantedBy(asked, setOf("studio", "laptop")))
        assertEquals(setOf("sms"), PermissionAsks.wantedBy(asked, setOf("studio")))
        assertTrue(PermissionAsks.wantedBy(asked, emptySet()).isEmpty())
        // Allowed: forgotten, so turning it off later stays quiet until a PC asks again.
        assertEquals(setOf("photos/laptop"), PermissionAsks.askedWithout(asked, setOf("sms", "phone")))
    }

    @Test
    fun eachNeedLeadsToTheRowThatFixesIt() {
        for (item in NeedsYou.entries) {
            val place = item.row.place as RowPlace.InSection
            assertTrue(item.name, item.row in rowsOn(SettingsPage.Section(place.section), GITHUB))
        }
    }

    private val inputs = SummaryInputs(
        level = PowerLevel.ASSIST,
        off = 0,
        notificationAccess = true,
        quietWhileUsingPc = false,
        callsOff = 0,
        clipboardInBackground = false,
        localSend = false,
        receivedIn = null,
        resolution = 720,
        frameRate = 30,
        touchpad = 1.0f,
        buffer = R.string.settings_buffer_low,
        pcMedia = true,
        usbOnly = false,
        mobileData = false,
        bluetooth = false,
        runInBackground = true,
        backgroundUnrestricted = true,
        unplugAt = null,
        themeName = "Bloom",
        mode = R.string.mode_system,
        language = null,
        timeline = R.string.settings_keep_90_days,
        dailyCount = true,
        version = "0.1.7",
    )

    @Test
    fun powerSummarySaysTheLevelAndWhatsOff() {
        assertEquals(
            listOf(SummaryPart.Res(R.string.walkthrough_power_assist_title), SummaryPart.Res(R.string.settings_sum_all_allowed)),
            sectionSummary(SettingsSection.POWER, inputs),
        )
        assertEquals(
            SummaryPart.Plural(R.plurals.settings_sum_off, 2),
            sectionSummary(SettingsSection.POWER, inputs.copy(off = 2))[1],
        )
    }

    @Test
    fun summariesFollowWhatsInside() {
        assertEquals(
            listOf(SummaryPart.Res(R.string.needs_notifications_body)),
            sectionSummary(SettingsSection.NOTIFICATIONS, inputs.copy(notificationAccess = false)),
        )
        assertEquals(
            listOf(SummaryPart.Res(R.string.settings_sum_on), SummaryPart.Res(R.string.settings_quiet_while_using_pc)),
            sectionSummary(SettingsSection.NOTIFICATIONS, inputs.copy(quietWhileUsingPc = true)),
        )
        assertEquals(
            listOf(SummaryPart.Plural(R.plurals.settings_sum_off, 1)),
            sectionSummary(SettingsSection.CALLS, inputs.copy(callsOff = 1)),
        )
        assertEquals(
            listOf(SummaryPart.Res(R.string.settings_sum_clip_background)),
            sectionSummary(SettingsSection.CLIPBOARD, inputs.copy(clipboardInBackground = true)),
        )
        assertEquals(
            listOf(SummaryPart.Res(R.string.settings_sum_localsend_on), SummaryPart.Res(R.string.settings_sum_received_in, listOf("Files"))),
            sectionSummary(SettingsSection.FILES, inputs.copy(localSend = true, receivedIn = "Files")),
        )
        assertEquals(
            listOf(
                SummaryPart.Res(R.string.pc_mirror_quality_1080p),
                SummaryPart.Res(R.string.pc_mirror_fps, listOf(60)),
                SummaryPart.Res(R.string.settings_sum_touchpad, listOf(1.5f)),
            ),
            sectionSummary(SettingsSection.SCREEN, inputs.copy(resolution = 1080, frameRate = 60, touchpad = 1.5f)),
        )
        assertEquals(
            listOf(
                SummaryPart.Res(R.string.pc_mirror_quality_1440p),
                SummaryPart.Res(R.string.pc_mirror_fps, listOf(90)),
                SummaryPart.Res(R.string.settings_sum_touchpad, listOf(1.5f)),
            ),
            sectionSummary(SettingsSection.SCREEN, inputs.copy(resolution = 1440, frameRate = 90, touchpad = 1.5f)),
        )
        assertEquals(
            listOf(SummaryPart.Res(R.string.settings_sum_buffer, listOf(ResArg(R.string.settings_buffer_low)))),
            sectionSummary(SettingsSection.SOUND, inputs.copy(pcMedia = false)),
        )
        assertEquals(
            listOf(SummaryPart.Res(R.string.settings_usb_only_title)),
            sectionSummary(SettingsSection.CONNECTION, inputs.copy(usbOnly = true, mobileData = true)),
        )
        assertEquals(
            listOf(SummaryPart.Res(R.string.settings_sum_wifi_and_data), SummaryPart.Res(R.string.settings_sum_bluetooth)),
            sectionSummary(SettingsSection.CONNECTION, inputs.copy(mobileData = true, bluetooth = true)),
        )
        assertEquals(
            listOf(SummaryPart.Res(R.string.needs_background_title), SummaryPart.Res(R.string.settings_sum_unplug_at, listOf(80))),
            sectionSummary(SettingsSection.BATTERY, inputs.copy(backgroundUnrestricted = false, unplugAt = 80)),
        )
        assertEquals(
            listOf(SummaryPart.Res(R.string.settings_sum_only_while_open)),
            sectionSummary(SettingsSection.BATTERY, inputs.copy(runInBackground = false, backgroundUnrestricted = false)),
        )
        assertEquals(
            listOf(SummaryPart.Text("Graphite"), SummaryPart.Res(R.string.mode_dark), SummaryPart.Text("Deutsch")),
            sectionSummary(SettingsSection.APPEARANCE, inputs.copy(themeName = "Graphite", mode = R.string.mode_dark, language = "Deutsch")),
        )
        assertEquals(
            listOf(SummaryPart.Res(R.string.settings_sum_timeline, listOf(ResArg(R.string.settings_keep_90_days)))),
            sectionSummary(SettingsSection.STORAGE, inputs.copy(dailyCount = false)),
        )
        assertEquals(listOf(SummaryPart.Res(R.string.about_version, listOf("0.1.7"))), sectionSummary(SettingsSection.HELP, inputs))
    }

    @Test
    fun everySectionHasASummary() {
        SettingsSection.entries.forEach { assertTrue(it.key, sectionSummary(it, inputs).isNotEmpty()) }
    }

    @Test
    fun everyGuideTargetLandsOnARowThatExists() {
        val settingsTargets = GuideHighlightTarget.entries.filter { it.name.startsWith("SETTINGS_") }
        assertTrue(settingsTargets.isNotEmpty())
        for (target in settingsTargets) {
            val link = requireNotNull(settingsLinkFor(target)) { target.name }
            assertLands(target.name, link, GITHUB)
        }
        // Home's targets aren't Settings'.
        assertEquals(null, settingsLinkFor(GuideHighlightTarget.HOME_TIMELINE))
    }

    @Test
    fun aGuidesShowMeOpensTheSectionItsTextNames() {
        fun showMe(where: Int) = FeaturesGuideCatalog.entries.first { it.whereTextRes == where }.showMeTarget!!
        // "Settings › Connection › Connect over mobile data"
        val away = requireNotNull(settingsLinkFor(showMe(R.string.guide_away_where)))
        assertEquals(SettingsLink(SettingsPage.Section(SettingsSection.CONNECTION), SettingRow.MOBILE_DATA.key), away)
        // Do Not Disturb and Screen brightness: "Settings › Screen and control"
        val quick = requireNotNull(settingsLinkFor(showMe(R.string.guide_quick_where)))
        assertEquals(SettingsLink(SettingsPage.Section(SettingsSection.SCREEN), SettingRow.PERM_DND.key), quick)
        // "Settings › Battery and background"
        val doctor = requireNotNull(settingsLinkFor(showMe(R.string.guide_doctor_where)))
        assertEquals(SettingsPage.Section(SettingsSection.BATTERY), doctor.page)
    }

    @Test
    fun aPcsAskLandsOnTheRowThatAllowsIt() {
        val asks = listOf(
            "power",
            "permission:notification_access",
            "permission:phone",
            "permission:contacts",
            "permission:sms",
            "permission:photos",
            "permission:storage",
            "permission:dnd_access",
            "permission:write_settings",
        )
        for (context in listOf(GITHUB, PLAY)) {
            for (what in asks) {
                val target = requireNotNull(PermissionAsks.targetFor(what)) { what }
                val link = requireNotNull(settingsLinkFor(target, PermissionAsks.rowFor(what, play = context.play))) { what }
                assertTrue(what, link.row != null)
                assertLands(what, link, context)
            }
        }
        // DND and brightness sit in Screen and control.
        val dnd = settingsLinkFor(GuideHighlightTarget.SETTINGS_CONTROL, PermissionAsks.rowFor("permission:dnd_access", play = false))
        assertEquals(SettingsPage.Section(SettingsSection.SCREEN), dnd?.page)
        // What a PC may do opens that PC's page.
        val allow = settingsLinkFor(PermissionAsks.targetFor("allow:storage")!!, PermissionAsks.rowFor("allow:storage", play = false), "studio")
        assertEquals(SettingsPage.Device("studio"), allow?.page)
    }

    @Test
    fun aPcsAskOnPhoneOpensItsAwayLimits() {
        val link = awayLinkFor("studio")
        assertEquals(SettingsPage.Sub(SettingsSub.AWAY, "studio"), link.page)
        assertTrue(SettingRow.byKey(link.row!!) in rowsOn(link.page, GITHUB))
        assertEquals(listOf(SettingsPage.Home, SettingsPage.Device("studio"), link.page), stackFor(link.page))
    }

    /** The switch alone does nothing for a Linux PC whose lock screen isn't set up (#1581). */
    @Test
    fun unlockSaysALinuxPcNeedsSettingUpFirst() {
        assertEquals(R.string.unlock_pc_toggle_hint_linux, unlockHint("linux"))
        assertEquals(R.string.unlock_pc_toggle_hint, unlockHint("windows"))
        assertEquals(R.string.unlock_pc_toggle_hint, unlockHint(""))
    }

    private fun assertLands(what: String, link: SettingsLink, context: RowContext) {
        val row = link.row ?: return
        val onPage = rowsOn(link.page, context).map { it.key }
        assertTrue("$what lands on $row, which isn't on ${link.page.token}", row in onPage)
    }
}
