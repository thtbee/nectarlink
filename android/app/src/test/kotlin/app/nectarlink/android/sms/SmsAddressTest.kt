// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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

    /** A stand-in for Android's E.164 formatting, for French numbers only. */
    private val french = { n: String ->
        val digits = n.filter { it in '0'..'9' }
        when {
            n.trim().startsWith("+33") && digits.length == 11 -> "+$digits"
            digits.length == 10 && digits.startsWith("0") -> "+33" + digits.drop(1)
            else -> null
        }
    }

    /** #1616: a text from a PC joins the conversation the number already has. */
    @Test
    fun aNumberIsSentAsItsConversationWritesIt() {
        val stored = listOf("+33612345678", "72975", "AMAZON", "+447700900123")
        assertEquals("+33612345678", SmsAddress.storedForm("+33 6 12 34 56 78", stored, french))
        assertEquals("+33612345678", SmsAddress.storedForm("06 12 34 56 78", stored, french))
        assertEquals("+33612345678", SmsAddress.storedForm("0612345678", stored, french))
        assertEquals("+447700900123", SmsAddress.storedForm("+44 (7700) 900-123", stored, french))
        assertEquals("06 12 34 56 78", SmsAddress.storedForm("0612345678", listOf("06 12 34 56 78"), french))
    }

    @Test
    fun aNumberStoredAsItIsOrUnknownStaysAsItIs() {
        val stored = listOf("+33612345678", "0612345678")
        assertEquals("0612345678", SmsAddress.storedForm("0612345678", stored, french))
        assertEquals("+33699999999", SmsAddress.storedForm("+33699999999", stored, french))
        assertEquals("0699999999", SmsAddress.storedForm("0699999999", stored, french))
        // No conversations, or no way to tell the international form.
        assertEquals("06 12 34 56 78", SmsAddress.storedForm("06 12 34 56 78", emptyList(), french))
        assertEquals("06 12 34 56 78", SmsAddress.storedForm("06 12 34 56 78", listOf("+33612345678")) { null })
    }

    @Test
    fun shortCodesNamesAndUnclearMatchesAreLeftAlone() {
        assertEquals("72 975", SmsAddress.storedForm("72 975", listOf("72975"), french))
        assertEquals("amazon", SmsAddress.storedForm("amazon", listOf("AMAZON"), french))
        // The same digits win over the same international form.
        val both = listOf("+33612345678", "06 12 34 56 78")
        assertEquals("06 12 34 56 78", SmsAddress.storedForm("06.12.34.56.78", both, french))
        // Two conversations hold the number written two ways: neither is picked.
        val national = listOf("0612345678", "06 12 34 56 78")
        assertEquals("+33 6 12 34 56 78", SmsAddress.storedForm("+33 6 12 34 56 78", national, french))
        val twoPlain = listOf("+33 6 12 34 56 78", "+33612345678")
        assertEquals("+33-6-12-34-56-78", SmsAddress.storedForm("+33-6-12-34-56-78", twoPlain, french))
    }

    @Test
    fun staleDeletedThreadVariantsAndUriPrefixesDoNotDefeatStoredForm() {
        // Some phones keep a deleted thread's way of writing a number.
        val canonical = mapOf(
            1L to "0612345678", // stale variant from a deleted thread
            2L to "tel:+33612345678", // active 1-on-1 thread stored with URI prefix
            3L to "06 12 34 56 78", // older formatting in an active group thread
            4L to "sip:+33699999999@ims.example;user=phone", // only in active group thread
        )
        val (direct, group) = SmsAddress.activeConversationAddresses(
            recipientRows = listOf("2", "3 4"),
            canonical = canonical,
        )
        // 1-on-1 active thread wins over deleted-thread row 1 and group-thread row 3,
        // and URI prefixes are stripped cleanly (including on exact matches).
        assertEquals("+33612345678", SmsAddress.storedFormIn("06 12 34 56 78", listOf(direct, group), french))
        assertEquals("+33612345678", SmsAddress.storedFormIn("0612345678", listOf(direct, group), french))
        assertEquals("+33612345678", SmsAddress.storedFormIn("tel:+33612345678", listOf(direct, group), french))
        // A number only present in an active group thread still matches via fallback.
        assertEquals("+33699999999", SmsAddress.storedFormIn("06 99 99 99 99", listOf(direct, group), french))
        // Replying to a group thread prefers group addresses so an existing group
        // participant keeps their group formatting instead of splitting the thread.
        assertEquals("06 12 34 56 78", SmsAddress.storedFormIn("06 12 34 56 78", listOf(group, direct), french))
        assertEquals("+33699999999", SmsAddress.storedFormIn("+33699999999", listOf(group, direct), french))
    }

    /** A conversation without texts here (RCS only) isn't among the live ones, but its number is still known. */
    @Test
    fun aNumberInNoLiveConversationIsStillFound() {
        val known = listOf("+33612345678", "+33699999999")
        val live = listOf("+33699999999")
        assertEquals("+33612345678", SmsAddress.storedFormIn("06 12 34 56 78", listOf(live, emptyList(), known), french))
        // Known in two ways there: as typed.
        val twice = listOf("+33612345678", "06 12 34 56 78")
        assertEquals("06.12.34.56.78", SmsAddress.storedFormIn("06.12.34.56.78", listOf(live, twice + "0612345678"), french))
    }

    /**
     * Two SIMs from different countries: a national number is another person's on the other SIM, so
     * the country has to be that of the SIM that sends.
     */
    @Test
    fun aNumberOfAnotherCountryThanTheSendingSimsKeepsItsForm() {
        val belgian = { number: String ->
            when {
                number.startsWith("+") -> "+" + number.filter(Char::isDigit)
                number.startsWith("0") -> "+32" + number.filter(Char::isDigit).drop(1)
                else -> null
            }
        }
        val direct = listOf("0612345678")
        val group = listOf("+33612345678")
        assertEquals("+33612345678", SmsAddress.storedFormIn("+33612345678", listOf(direct, group), belgian))
        assertEquals("0612345678", SmsAddress.storedFormIn("+33612345678", listOf(direct, group), french))
    }
}
