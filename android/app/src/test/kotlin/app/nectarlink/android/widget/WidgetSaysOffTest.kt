// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.widget

import android.app.Application
import app.nectarlink.android.R
import app.nectarlink.android.ui.Preferences
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.shadows.ShadowToast

/** After Quit a tap on a widget, its menus too, says that NectarLink is off. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class WidgetSaysOffTest {
    private val context = RuntimeEnvironment.getApplication()

    @Test
    fun itSaysSoAfterQuitOnly() {
        assertFalse(Widgets.saysOff(context, resumed = false))
        assertNull(ShadowToast.getLatestToast())
        Preferences.setAppQuit(context, true)
        assertFalse("the tap started it again", Widgets.saysOff(context, resumed = true))
        assertNull(ShadowToast.getLatestToast())
        assertTrue(Widgets.saysOff(context, resumed = false))
        assertEquals(context.getString(R.string.widget_app_off), ShadowToast.getTextOfLatestToast())
    }
}
