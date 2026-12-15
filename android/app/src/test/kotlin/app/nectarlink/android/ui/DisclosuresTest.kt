// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui

import android.Manifest
import app.nectarlink.android.calls.PhoneCalls
import app.nectarlink.android.sms.PhoneSms
import app.nectarlink.android.ui.Disclosures.Kind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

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
    }

    @Test
    fun permissions_that_share_nothing_need_none() {
        assertEquals(emptyList<Kind>(), Disclosures.kindsOf(arrayOf(Manifest.permission.CAMERA, Manifest.permission.RECORD_AUDIO)))
    }

    /** Play wants Control, Elevated and usage access said on their own, never bundled with data sent to PCs. */
    @Test
    fun control_elevated_and_usage_access_are_never_in_a_dialog_with_another_kind() {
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
        assertFalse(Kind.UsageAccess.sharedWithPcs)
        listOf(Kind.Messages, Kind.Calls, Kind.Contacts, Kind.Photos, Kind.Notifications, Kind.Apps).forEach { assertTrue(it.name, it.sharedWithPcs) }
    }

    @Test
    fun only_consents_without_an_android_permission_are_remembered() {
        assertEquals(setOf(Kind.Apps, Kind.Elevated), Kind.entries.filter { it.remembered }.toSet())
    }
}
