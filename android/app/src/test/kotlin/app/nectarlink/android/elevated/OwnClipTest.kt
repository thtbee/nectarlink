// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.content.ClipDescription
import android.os.PersistableBundle
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.ConscryptMode

/** The helper tells NectarLink's own copies by their description, without reading them (#1955). */
@RunWith(RobolectricTestRunner::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class OwnClipTest {
    /** As Android's clipboard service has it: the caller, its tag, the user and the device. */
    class Clipboard(private val description: ClipDescription?) {
        @Suppress("unused", "UNUSED_PARAMETER")
        fun getPrimaryClipDescription(pkg: String?, tag: String?, user: Int, device: Int): ClipDescription? = description
    }

    private val describe = Clipboard::class.java.methods.first { it.name == "getPrimaryClipDescription" }

    private fun described(label: String, vararg extras: String) =
        ClipDescription(label, arrayOf("image/png")).apply {
            this.extras = PersistableBundle().apply { extras.forEach { putBoolean(it, true) } }
        }

    private fun own(description: ClipDescription?) = HelperClipboard.ownClipThere(Clipboard(description), describe)

    @Test
    fun aReceivedFileIsNectarLinksOwnByItsExtras() {
        assertEquals(true, own(described("holiday.png", "android.content.extra.IS_REMOTE_DEVICE")))
        assertEquals(true, own(described("holiday.png", "com.android.systemui.SUPPRESS_CLIPBOARD_OVERLAY")))
        assertEquals(true, own(described("Nectarlink")))
    }

    @Test
    fun anotherAppsCopyIsnt() {
        assertEquals(false, own(described("url")))
        assertEquals(false, own(described("password", "android.content.extra.IS_SENSITIVE")))
    }

    @Test
    fun withoutADescriptionItIsntKnown() {
        assertNull(own(null))
        assertNull(HelperClipboard.ownClipThere(Clipboard(described("url")), null))
        assertNull("a service that throws", HelperClipboard.ownClipThere(Any(), describe))
    }
}
