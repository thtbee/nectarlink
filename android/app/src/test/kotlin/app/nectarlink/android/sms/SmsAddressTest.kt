// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.sms

import app.nectarlink.android.sms.SmsAddress.Kind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** #1198: senders shown by name where the phone has one, and no conversation dropped for how its number is written. */
class SmsAddressTest {
    @Test
    fun uriDressingComesOff() {
        assertEquals("+1 555 0100", SmsAddress.clean(" tel:+1 555 0100 "))
        assertEquals("+15550100", SmsAddress.clean("TEL:+15550100;phone-context=example.com"))
        assertEquals("+15550100", SmsAddress.clean("sip:+15550100@ims.example.com;user=phone"))
        assertEquals("72975", SmsAddress.clean("smsto:72975"))
    }

    @Test
    fun whatIsNoNumberStays() {
        assertEquals("AMAZON", SmsAddress.clean("AMAZON"))
        assertEquals("ann@example.com", SmsAddress.clean("ann@example.com"))
        // A SIP user that is a name keeps its domain: it's an address, not a number.
        assertEquals("ann@voip.example", SmsAddress.clean("sip:ann@voip.example"))
        assertEquals("+44 7700 900123", SmsAddress.clean("+44 7700 900123"))
    }

    @Test
    fun theStandInForNobodyIsEmpty() {
        assertEquals("", SmsAddress.clean("insert-address-token"))
        assertEquals("", SmsAddress.clean(null))
        assertEquals("", SmsAddress.clean("   "))
    }

    @Test
    fun kindsOfSender() {
        assertEquals(Kind.NUMBER, SmsAddress.kind("+1 (555) 010-0100"))
        assertEquals(Kind.NUMBER, SmsAddress.kind("07700 900123"))
        assertEquals(Kind.SHORT_CODE, SmsAddress.kind("72975"))
        assertEquals(Kind.SHORT_CODE, SmsAddress.kind("611"))
        assertEquals(Kind.NAME, SmsAddress.kind("VM-HDFCBK"))
        assertEquals(Kind.NAME, SmsAddress.kind("Google"))
        assertEquals(Kind.EMAIL, SmsAddress.kind("ann@example.com"))
        assertEquals(Kind.EMPTY, SmsAddress.kind(""))
        assertEquals(Kind.NAME, SmsAddress.kind("+"))
    }

    @Test
    fun aNumberIsLookedUpInEachWayItCanBeWritten() {
        // The same form twice is asked once.
        assertEquals(
            listOf("07700 900123", "+447700900123"),
            SmsAddress.lookupForms("07700 900123", "+447700900123", "07700 900123"),
        )
        assertEquals(listOf("+15550100100"), SmsAddress.lookupForms("+15550100100", "+15550100100", null))
        assertEquals(
            listOf("5550100100", "+15550100100", "(555) 010-0100"),
            SmsAddress.lookupForms("5550100100", "+15550100100", "(555) 010-0100"),
        )
    }

    @Test
    fun onlyNumbersAreLookedUpAsNumbers() {
        assertEquals(listOf("72975"), SmsAddress.lookupForms("72975", "+172975", "72975"))
        assertTrue(SmsAddress.lookupForms("AMAZON", null, null).isEmpty())
        assertTrue(SmsAddress.lookupForms("ann@example.com", null, null).isEmpty())
        assertTrue(SmsAddress.lookupForms("", null, null).isEmpty())
    }

    @Test
    fun aConversationsPeopleAreCleanedAndEachOnce() {
        assertEquals(
            listOf("+15550100100", "AMAZON"),
            SmsAddress.people(listOf("+15550100100", "tel:+1 555 010 0100", null, "insert-address-token", "AMAZON", "amazon")),
        )
        assertTrue(SmsAddress.people(listOf("insert-address-token", "", null)).isEmpty())
    }

    @Test
    fun anMmsTextPartIsReadInItsCharacterSet() {
        assertEquals(Charsets.UTF_8, SmsAddress.charsetOf(null))
        assertEquals(Charsets.UTF_8, SmsAddress.charsetOf(106))
        assertEquals(Charsets.ISO_8859_1, SmsAddress.charsetOf(4))
        assertEquals(Charsets.UTF_16, SmsAddress.charsetOf(1015))
        assertEquals(Charsets.UTF_8, SmsAddress.charsetOf(99999))
    }

    @Test
    fun partTypesAreReadWhateverTheirCase() {
        assertTrue(SmsAddress.isText("text/plain"))
        assertTrue(SmsAddress.isText("Text/Plain; charset=utf-8"))
        assertFalse(SmsAddress.isText("text/x-vCard"))
        assertTrue(SmsAddress.isLayout("APPLICATION/SMIL"))
        assertFalse(SmsAddress.isLayout("image/jpeg"))
        assertFalse(SmsAddress.isText(null))
    }
}
