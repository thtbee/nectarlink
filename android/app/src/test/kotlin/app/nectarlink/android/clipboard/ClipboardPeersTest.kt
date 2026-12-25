// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.clipboard

import android.app.Application
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class ClipboardPeersTest {
    private val context = ApplicationProvider.getApplicationContext<Application>()

    @Test
    fun `a device paired again still doesn't get the clipboard`() {
        ClipboardPeers.setShared(context, "old", false)
        ClipboardPeers.move(context, mapOf("old" to "new"))
        assertFalse(ClipboardPeers.shares(context, "new"))
        assertTrue(ClipboardPeers.shares(context, "other"))
        // Kept for the next start, and turned on again by hand like any other.
        assertTrue(
            "new" in context.getSharedPreferences("clipboard_peers", 0).getStringSet("not_shared", emptySet()).orEmpty(),
        )
        ClipboardPeers.setShared(context, "new", true)
        ClipboardPeers.move(context, mapOf("old" to "new"))
        assertTrue(ClipboardPeers.shares(context, "new"))
    }
}
