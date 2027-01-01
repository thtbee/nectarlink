// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import android.Manifest
import app.nectarlink.android.calls.PhoneCalls
import app.nectarlink.android.contacts.PhoneContacts
import app.nectarlink.android.sms.PhoneSms
import app.nectarlink.android.ui.Disclosures.Kind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class DisclosuresTest {
    @Test
    fun contactsAreSeparateFromTextsAndCalls() {
        for ((permissions, kind) in listOf(PhoneSms.permissions to Kind.Messages, PhoneCalls.permissions to Kind.Calls)) {
            assertFalse(Manifest.permission.READ_CONTACTS in permissions)
            assertEquals(listOf(kind), Disclosures.kindsOf(permissions))
            assertEquals(listOf(kind), Disclosures.kindsOf(Disclosures.withoutContacts(permissions + Manifest.permission.READ_CONTACTS)))
        }
    }

    @Test
    fun each_permission_has_the_disclosure_for_its_data() {
        assertEquals(
            listOf(Kind.Messages, Kind.Contacts),
            Disclosures.kindsOf(arrayOf(Manifest.permission.READ_SMS, Manifest.permission.SEND_SMS, Manifest.permission.READ_CONTACTS)),
        )
        assertEquals(
            listOf(Kind.Calls),
            Disclosures.kindsOf(arrayOf(Manifest.permission.READ_PHONE_STATE, Manifest.permission.READ_CALL_LOG, Manifest.permission.ANSWER_PHONE_CALLS)),
        )
        assertEquals(
            listOf(Kind.Photos),
            Disclosures.kindsOf(arrayOf(Manifest.permission.READ_MEDIA_IMAGES, Manifest.permission.READ_MEDIA_VIDEO)),
        )
        assertEquals(listOf(Kind.Photos), Disclosures.kindsOf(arrayOf(Manifest.permission.ACCESS_MEDIA_LOCATION)))
    }

    @Test
    fun permissions_that_share_nothing_need_none() {
        assertEquals(emptyList<Kind>(), Disclosures.kindsOf(arrayOf(Manifest.permission.CAMERA, Manifest.permission.RECORD_AUDIO)))
    }

    /** Play wants the Accessibility service said on its own, never bundled with data sent to PCs. */
    @Test
    fun control_and_elevated_are_never_in_a_dialog_with_another_kind() {
        val everything = Kind.entries.toList()
        val groups = Disclosures.groups(everything)
        for (group in groups) {
            if (group.any { it.alone }) assertEquals(group.toString(), 1, group.size)
        }
        // Nothing is lost or shown twice.
        assertEquals(everything.toSet(), groups.flatten().toSet())
        assertEquals(everything.size, groups.flatten().size)
        assertEquals(listOf(listOf(Kind.Control), listOf(Kind.Messages, Kind.Calls)), Disclosures.groups(listOf(Kind.Messages, Kind.Control, Kind.Calls, Kind.Messages)))
        assertEquals(emptyList<List<Kind>>(), Disclosures.groups(emptyList()))
    }

    @Test
    fun only_data_sent_to_pcs_carries_the_end_to_end_line() {
        // "It goes only to your own paired devices" would contradict "runs only on this phone".
        assertFalse(Kind.Control.sharedWithPcs)
        assertFalse(Kind.Elevated.sharedWithPcs)
        listOf(Kind.Messages, Kind.Calls, Kind.Contacts, Kind.Photos, Kind.Notifications, Kind.Apps).forEach { assertTrue(it.name, it.sharedWithPcs) }
    }

    @Test
    fun only_consents_without_an_android_permission_are_remembered() {
        assertEquals(setOf(Kind.Apps, Kind.Elevated), Kind.entries.filter { it.remembered }.toSet())
    }

    /** The Accessibility service and Elevated keep a dialog with nothing else in it. */
    @Test
    fun control_and_elevated_are_never_said_on_a_card() {
        assertEquals(setOf(Kind.Control, Kind.Elevated), Kind.entries.filterNot { Disclosures.onCard(it, play = true) }.toSet())
    }

    @Test
    fun a_card_asks_without_a_dialog_only_for_what_it_says() {
        val cards = listOf(
            Kind.Messages to PhoneSms.permissions,
            Kind.Calls to PhoneCalls.permissions,
            Kind.Contacts to PhoneContacts.permissions,
            Kind.Photos to arrayOf(Manifest.permission.READ_MEDIA_IMAGES, Manifest.permission.READ_MEDIA_VIDEO),
        )
        for ((kind, permissions) in cards) assertTrue(kind.name, Disclosures.onCard(kind, permissions, play = true))
        // Anything more than the card says gets its dialog.
        assertFalse(Disclosures.onCard(Kind.Messages, PhoneSms.permissions + Manifest.permission.READ_CONTACTS, play = true))
        assertFalse(Disclosures.onCard(Kind.Photos, PhoneCalls.permissions, play = true))
    }

    @Test
    fun outside_play_no_card_carries_a_disclosure() {
        Kind.entries.forEach { assertFalse(it.name, Disclosures.onCard(it, play = false)) }
    }

    /** What lets a card skip the dialog: it shows the whole text, where the data goes, and both answers. */
    @Test
    fun cards_that_skip_the_dialog_show_the_disclosure_with_accept_and_not_now() {
        val ui = File("src/main/kotlin/app/nectarlink/android/ui")
        val home = File(ui, "home/HomePermissions.kt").readText()
            .substringAfter("private fun DataCard(").substringBefore("internal fun SetupCard(")
        val setup = File(ui, "walkthrough/WalkthroughPermissionsStep.kt").readText()
        for ((name, source) in listOf("Home" to home, "setup" to setup)) {
            for (shown in listOf("R.string.disclosure_private", "R.string.action_accept", "R.string.action_not_now")) {
                assertTrue("$name shows $shown", source.contains(shown))
            }
        }
        assertTrue(home.contains("text = stringResource(kind.text)"))
        assertTrue(setup.contains("text = stringResource(spec.said?.text ?: spec.whatItDoesRes)"))
    }

    /** Pause for banking apps says on its own page what usage access is for, before it leads there. */
    @Test
    fun the_banking_page_says_what_usage_access_is_for() {
        val page = File("src/main/kotlin/app/nectarlink/android/ui/settings/BankingPauseSettings.kt").readText()
        val said = page.indexOf("if (BuildConfig.PLAY && !usage) Note(stringResource(R.string.disclosure_usage_text))")
        assertTrue(said >= 0)
        assertTrue(said < page.indexOf("openUsageAccessSettings(context)"))
    }
}
