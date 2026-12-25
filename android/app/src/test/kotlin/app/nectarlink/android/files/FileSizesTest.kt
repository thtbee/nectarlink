// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.files

import android.app.Application
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "en-rUS")
@ConscryptMode(ConscryptMode.Mode.OFF)
class FileSizesTest {
    private fun short(bytes: Long) = FileSizes.short(RuntimeEnvironment.getApplication(), bytes)

    @Test
    fun `a size reads as it does on the pc`() {
        assertEquals("0 B", short(0))
        assertEquals("1.1 GB", short(1_150_000_000))
        assertEquals("4.0 MB", short(4L shl 20))
        assertEquals("251 MB", short(251L shl 20))
        assertEquals("950 MB", short(950L shl 20))
        assertEquals("1.0 TB", short(1L shl 40))
    }
}
