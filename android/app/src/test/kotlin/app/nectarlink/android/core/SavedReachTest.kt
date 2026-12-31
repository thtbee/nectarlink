// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.app.Application
import android.content.Context
import app.nectarlink.android.ui.Preferences
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** USB only and the like, changed while the core starts, show as they were changed. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class SavedReachTest {
    private val context: Context = RuntimeEnvironment.getApplication()

    @Test
    fun theStateTakesWhatIsSavedNow() {
        assertEquals(CoreState(), CoreState().withSavedReach(context))

        Preferences.setUsbOnlyEnabled(context, true)
        Preferences.setAwayModeEnabled(context, true)
        Preferences.setBluetoothLinkEnabled(context, true)
        val state = CoreState().withSavedReach(context)
        assertTrue(state.usbOnly && state.awayMode && state.bluetoothLink)

        Preferences.setUsbOnlyEnabled(context, false)
        assertFalse(state.withSavedReach(context).usbOnly)
    }

    /** Core can't be built in a unit test: what its start puts in the state is read from the source. */
    @Test
    fun theStartShowsWhatIsSavedAtItsEnd() {
        val begin = File("src/main/kotlin/app/nectarlink/android/core/Core.kt").readText()
            .substringAfter("private suspend fun begin(").substringBefore("run.workQueues(started)")
        // What the start began with is for the node alone, which hears of a change by itself.
        val afterNode = begin.substringAfter("val started = run.open {")
        assertTrue(".withSavedReach(context)" in afterNode)
        assertFalse("initialUsbOnly" in afterNode || "initialAwayMode" in afterNode)
    }
}
