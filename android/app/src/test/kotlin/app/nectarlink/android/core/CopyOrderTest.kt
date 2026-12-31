// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class CopyOrderTest {
    @Test
    fun `an older copy stops once a newer one goes out`() {
        val copies = CopyOrder()
        val picture = copies.next()
        copies.goes(picture)
        val text = copies.next()
        assertFalse("copied, but maybe never sent", copies.isReplaced(picture))
        copies.goes(text)
        assertTrue(copies.isReplaced(picture))
        assertFalse(copies.isReplaced(text))
    }

    @Test
    fun `a picture that was slow to read doesn't stop the text copied after it`() {
        val copies = CopyOrder()
        val picture = copies.next()
        val text = copies.next()
        copies.goes(text)
        copies.goes(picture)
        assertTrue(copies.isReplaced(picture))
        assertFalse(copies.isReplaced(text))
    }
}
