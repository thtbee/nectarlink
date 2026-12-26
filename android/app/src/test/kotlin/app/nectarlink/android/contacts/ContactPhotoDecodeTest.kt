// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.contacts

import org.junit.Assert.assertEquals
import org.junit.Test

class ContactPhotoDecodeTest {
    @Test
    fun `photo sample size bounds huge source dimensions`() {
        assertEquals(1, ContactPhotoDecode.sampleSize(512, 512, 512))
        assertEquals(2, ContactPhotoDecode.sampleSize(1024, 512, 512))
        assertEquals(16, ContactPhotoDecode.sampleSize(8192, 4096, 512))
        assertEquals(0, ContactPhotoDecode.sampleSize(0, 4096, 512))
    }
}
