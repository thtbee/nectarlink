// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PairingCodeTest {
    @Test
    fun sixDigitsAreACode() {
        assertEquals("123456", PairingCode.parse("123456"))
        assertEquals("000042", PairingCode.parse("000042"))
    }

    @Test
    fun spacesAndDashesAsTypedOrPastedAreLeftOut() {
        assertEquals("123456", PairingCode.parse("123 456"))
        assertEquals("123456", PairingCode.parse(" 123-456\n"))
        assertEquals("123456", PairingCode.parse("1 2 3 4 5 6"))
    }

    @Test
    fun digitsOfOtherScriptsBecomeTheDigitsAdbTakes() {
        // Arabic-Indic and full-width digits, as some keyboards type them.
        assertEquals("123456", PairingCode.parse("١٢٣٤٥٦"))
        assertEquals("123456", PairingCode.parse("１２３４５６"))
    }

    @Test
    fun anythingElseIsNotACode() {
        assertNull(PairingCode.parse(null))
        assertNull(PairingCode.parse(""))
        assertNull(PairingCode.parse("   "))
        assertNull(PairingCode.parse("12345"))
        assertNull(PairingCode.parse("1234567"))
        assertNull(PairingCode.parse("12a456"))
        assertNull(PairingCode.parse("123.456"))
        // A Wi-Fi pairing QR's text or an address isn't a code either.
        assertNull(PairingCode.parse("192.168.1.2:37000"))
    }
}
