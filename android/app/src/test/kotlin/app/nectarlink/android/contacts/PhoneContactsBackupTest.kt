// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.contacts

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PhoneContactsBackupTest {
    private fun card(name: String, bytes: Int = 0) =
        "BEGIN:VCARD\r\nVERSION:2.1\r\nFN:$name\r\nNOTE:${"x".repeat(bytes)}\r\nEND:VCARD\r\n".toByteArray()

    private fun people(vararg ids: Long) = ids.map { it to "key$it" }.iterator()

    private fun fill(
        people: Iterator<Pair<Long, String>>,
        limit: Int = 100,
        late: () -> Boolean = { false },
        read: (String, Boolean) -> ByteArray? = { key, _ -> card(key) },
    ) = PhoneContactsBackup.fill(people, limit, late, read)

    @Test
    fun aPageEndsAtItsLimitAndSaysWhereToGoOn() {
        val first = fill(people(2, 5, 9), limit = 2)
        assertEquals(listOf(2L, 5L), first.cards.map { it.id })
        assertEquals(5L, first.next)
        val exact = fill(people(2, 5), limit = 2)
        assertEquals(2, exact.cards.size)
        assertNull("nobody is left", exact.next)
        assertNull(fill(people()).next)
    }

    @Test
    fun aPageStopsGrowingOnceItsLargeOrLateButAlwaysMovesOn() {
        val large = fill(people(1, 2, 3, 4)) { key, _ -> card(key, 200 * 1024) }
        assertEquals(3, large.cards.size)
        assertEquals(3L, large.next)
        val late = fill(people(1, 2), late = { true })
        assertEquals(listOf(1L), late.cards.map { it.id })
        assertEquals(1L, late.next)
    }

    @Test
    fun oneThatCantBeReadIsCountedAndPassedOver() {
        val page = fill(people(1, 2, 3)) { key, _ -> if (key == "key2") null else card(key) }
        assertEquals(listOf(1L, 3L), page.cards.map { it.id })
        assertEquals(1u, page.leftOut)
        val nobody = fill(people(1, 2, 3), limit = 2) { _, _ -> null }
        assertEquals(2L, nobody.next)
        assertEquals(2u, nobody.leftOut)
    }

    @Test
    fun aPhotoTooLargeIsLeftOutAndTheContactKept() {
        val asked = mutableListOf<Boolean>()
        val page = fill(people(1)) { key, photo ->
            asked += photo
            if (photo) card(key, PhoneContactsBackup.MAX_CARD_BYTES) else card(key)
        }
        assertEquals(listOf(true, false), asked)
        assertArrayEquals(card("key1"), page.cards.single().card)
        assertEquals(0u, page.leftOut)
    }

    @Test
    fun onlyAWholeCardCounts() {
        assertTrue(PhoneContactsBackup.isCard(card("Ada")))
        assertFalse(PhoneContactsBackup.isCard(ByteArray(0)))
        assertFalse(PhoneContactsBackup.isCard("BEGIN:VCARD\r\nFN:Ada".toByteArray()))
        assertFalse(PhoneContactsBackup.isCard(card("Ada", PhoneContactsBackup.MAX_CARD_BYTES)))
        assertEquals(10, PhoneContactsBackup.readUpTo(ByteArray(10).inputStream(), 10)?.size)
        assertNull(PhoneContactsBackup.readUpTo(ByteArray(11).inputStream(), 10))
    }

    @Test
    fun theMarkChangesWithAnyContactAddedChangedOrRemoved() {
        val mark = PhoneContactsBackup.markOf(sequenceOf(1L to 10L, 2L to 20L))
        assertEquals(32, mark.length)
        assertEquals(mark, PhoneContactsBackup.markOf(sequenceOf(1L to 10L, 2L to 20L)))
        for (other in listOf(
            sequenceOf(1L to 10L, 2L to 21L),
            sequenceOf(1L to 10L),
            sequenceOf(1L to 10L, 2L to 20L, 3L to 1L),
            emptySequence(),
        )) {
            assertNotEquals(mark, PhoneContactsBackup.markOf(other))
        }
    }
}
