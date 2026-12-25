// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.view.KeyEvent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SlideKeysTest {
    @Test
    fun volumeButtonsTurnSlidesOnlyWhilePresenting() {
        assertEquals("next", slideForKey(KeyEvent.KEYCODE_VOLUME_DOWN, presenting = true))
        assertEquals("previous", slideForKey(KeyEvent.KEYCODE_VOLUME_UP, presenting = true))
        assertNull(slideForKey(KeyEvent.KEYCODE_VOLUME_MUTE, presenting = true))
        assertNull(slideForKey(KeyEvent.KEYCODE_VOLUME_DOWN, presenting = false))
        assertNull(slideForKey(KeyEvent.KEYCODE_VOLUME_UP, presenting = false))
    }
}
