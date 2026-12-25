// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.sms

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PhoneBackupTest {
    @Test
    fun aRowKeepsEveryColumnThatHoldsSomething() {
        val cols = PhoneBackup.columns(
            arrayOf("_id", "address", "body", "subject", "", "date"),
            arrayOf("7", "+15550100", "hi", null, "x", ""),
        )
        assertEquals(mapOf("_id" to "7", "address" to "+15550100", "body" to "hi"), cols)
        assertEquals(listOf("_id", "address", "body"), cols.keys.toList())
    }

    @Test
    fun overlongNamesAndValuesAreLeftOut() {
        val cols = PhoneBackup.columns(
            arrayOf("n".repeat(65), "body", "huge"),
            arrayOf("a", "kept", "z".repeat(256 * 1024 + 1)),
        )
        assertEquals(mapOf("body" to "kept"), cols)
    }

    @Test
    fun aPieceIsAtMostTheAskedLengthAndNothingPastTheEnd() {
        assertEquals(512, PhoneBackup.chunkLength(size = 2_000, offset = 0, max = 512))
        assertEquals(464, PhoneBackup.chunkLength(size = 2_000, offset = 1_536, max = 512))
        assertEquals(0, PhoneBackup.chunkLength(size = 2_000, offset = 2_000, max = 512))
        assertEquals(0, PhoneBackup.chunkLength(size = 2_000, offset = 5_000, max = 512))
        assertEquals(0, PhoneBackup.chunkLength(size = 10, offset = 0, max = -1))
    }

    @Test
    fun aRangeIsReadFromItsOffset() {
        val bytes = ByteArray(200_000) { (it % 251).toByte() }
        val piece = PhoneBackup.readRange(bytes.inputStream(), offset = 70_000, length = 100_000)
        assertArrayEquals(bytes.copyOfRange(70_000, 170_000), piece)
        val tail = PhoneBackup.readRange(bytes.inputStream(), offset = 199_990, length = 100)
        assertEquals(10, tail.size)
        assertEquals(0, PhoneBackup.readRange(bytes.inputStream(), offset = 300_000, length = 10).size)
    }

    @Test
    fun aPartIsOpenedOncePerPartNotOncePerPiece() {
        val bytes = ByteArray(1_300) { (it % 251).toByte() }
        var opens = 0
        val open = { opens++; bytes.size.toLong() to bytes.inputStream() }
        val read = java.io.ByteArrayOutputStream()
        var offset = 0L
        while (true) {
            val chunk = PhoneBackup.piece(id = 9_001, offset = offset, max = 512, open = open)!!
            assertEquals(1_300uL, chunk.size)
            if (chunk.data.isEmpty()) break
            read.write(chunk.data)
            offset += chunk.data.size
        }
        assertArrayEquals(bytes, read.toByteArray())
        // Three pieces from one opening; asking past the end opens it again to say so.
        assertEquals(2, opens)

        // Asked again from an earlier place (the PC retried), it's opened afresh.
        opens = 0
        PhoneBackup.piece(id = 9_002, offset = 0, max = 512, open = open)
        val again = PhoneBackup.piece(id = 9_002, offset = 0, max = 512, open = open)!!
        assertArrayEquals(bytes.copyOfRange(0, 512), again.data)
        assertEquals(2, opens)
    }

    @Test
    fun aPartThatCantBeOpenedIsNull() {
        assertNull(PhoneBackup.piece(id = 9_003, offset = 0, max = 512) { null })
    }
}
