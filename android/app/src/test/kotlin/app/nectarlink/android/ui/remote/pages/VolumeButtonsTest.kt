// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import android.view.KeyEvent
import app.nectarlink.android.core.Core.RemoteAccess
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The phone's volume buttons on Control PC: Slides turns slides with them, and a page can do anything else. */
class VolumeButtonsTest {
    private val sent = mutableListOf<Order>()
    private val line = object : PressLine {
        override fun send(order: Order.ToPc, done: (Boolean) -> Unit) { sent += order }
        override fun deck(tile: String, done: (Boolean) -> Unit) = Unit
        override fun goTo(page: String) = Unit
        override fun onPhone(what: PhoneAction) = Unit
        override fun refused(why: Lack) = Unit
        override fun hold(held: Held) = Unit
        override fun mouseButton(button: String, down: Boolean) = Unit
    }

    private fun buttons(acts: VolumeActs): VolumeButtons {
        val presses = Presses(line, CoroutineScope(Dispatchers.Unconfined), { PcAbilities("pc", "PC") }) { PageKinds.standard() }
        return VolumeButtons(acts, presses)
    }

    @Test
    fun `on Slides volume down is the next slide, once for each press`() {
        val buttons = buttons(PageKinds.fresh(PageKind.SLIDES).volume)
        assertTrue(buttons.takes(KeyEvent.KEYCODE_VOLUME_DOWN) && buttons.takes(KeyEvent.KEYCODE_VOLUME_UP))
        assertFalse(buttons.takes(KeyEvent.KEYCODE_VOLUME_MUTE))
        assertTrue(buttons.press(KeyEvent.KEYCODE_VOLUME_DOWN, again = false))
        assertFalse(buttons.press(KeyEvent.KEYCODE_VOLUME_DOWN, again = true))
        buttons.press(KeyEvent.KEYCODE_VOLUME_UP, again = false)
        assertEquals(listOf(Order.Slide("next"), Order.Slide("previous")), sent)
    }

    @Test
    fun `one with nothing of its own stays the phone's, and arrows go on while it's held`() {
        val buttons = buttons(VolumeActs(up = Act.Named("up")))
        assertFalse(buttons.takes(KeyEvent.KEYCODE_VOLUME_DOWN))
        repeat(3) { buttons.press(KeyEvent.KEYCODE_VOLUME_UP, again = it > 0) }
        assertEquals(List(3) { Order.Key("up") }, sent)
    }

    @Test
    fun `they're taken only on a page that says so, while it shows and the PC allows it`() {
        for (kind in PageKind.entries) {
            assertEquals(kind == PageKind.SLIDES, takesVolumeButtons(PageKinds.fresh(kind), active = true, online = true, RemoteAccess.Allowed))
        }
        val slides = PageKinds.fresh(PageKind.SLIDES)
        assertFalse(takesVolumeButtons(slides, active = false, online = true, RemoteAccess.Allowed))
        assertFalse(takesVolumeButtons(slides, active = true, online = false, RemoteAccess.Allowed))
        assertFalse(takesVolumeButtons(slides, active = true, online = true, RemoteAccess.Denied))
        assertFalse(takesVolumeButtons(slides, active = true, online = true, RemoteAccess.Unsupported))
        // One press that got no answer in time, with the PC still connected: they go on turning slides.
        assertTrue(takesVolumeButtons(slides, active = true, online = true, RemoteAccess.Offline))
    }
}
