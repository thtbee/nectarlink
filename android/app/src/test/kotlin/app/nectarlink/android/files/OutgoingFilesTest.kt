// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.files

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

class OutgoingFilesTest {

    @Test
    fun `openAndNotify finishes opening every item before onOpened revokes grants`() {
        var grantsAlive = true
        var tooManyCount = 0
        var openedCalls = 0
        val openedOrder = mutableListOf<String>()

        val result = OutgoingFiles.openAndNotify(
            open = {
                listOf("img1.jpg", "img2.jpg", "img3.jpg").also { items ->
                    items.forEach { name ->
                        assertTrue("temporary read grant revoked before $name finished opening", grantsAlive)
                        openedOrder += name
                    }
                }
            },
            onTooMany = { tooManyCount++ },
            onOpened = {
                assertEquals(listOf("img1.jpg", "img2.jpg", "img3.jpg"), openedOrder)
                grantsAlive = false
                openedCalls++
            },
        )

        assertEquals(listOf("img1.jpg", "img2.jpg", "img3.jpg"), result)
        assertEquals(0, tooManyCount)
        assertEquals(1, openedCalls)
        assertFalse(grantsAlive)
    }

    @Test
    fun `openAndNotify still runs onOpened when TooManyFiles is thrown`() {
        var tooManyCount = 0
        var openedCalls = 0

        val result = OutgoingFiles.openAndNotify<String>(
            open = { throw OutgoingFiles.TooManyFiles() },
            onTooMany = { tooManyCount++ },
            onOpened = { openedCalls++ },
        )

        assertNull(result)
        assertEquals(1, tooManyCount)
        assertEquals(1, openedCalls)
    }

    @Test
    fun `openAndNotify still runs onOpened and rethrows on unexpected failures`() {
        var tooManyCount = 0
        var openedCalls = 0

        try {
            OutgoingFiles.openAndNotify<String>(
                open = { throw IllegalStateException("boom") },
                onTooMany = { tooManyCount++ },
                onOpened = { openedCalls++ },
            )
            fail("expected IllegalStateException to propagate")
        } catch (e: IllegalStateException) {
            assertEquals("boom", e.message)
        }

        assertEquals(0, tooManyCount)
        assertEquals(1, openedCalls)
    }

    @Test
    fun `openAndNotify returns opened files even when onOpened throws`() {
        var tooManyCount = 0

        val result = OutgoingFiles.openAndNotify(
            open = { listOf("a", "b") },
            onTooMany = { tooManyCount++ },
            onOpened = { throw RuntimeException("ui gone") },
        )

        assertEquals(listOf("a", "b"), result)
        assertEquals(0, tooManyCount)
    }
}
