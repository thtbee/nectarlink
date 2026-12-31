// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.files

import android.app.Application
import android.os.Bundle
import androidx.activity.result.contract.ActivityResultContracts
import app.nectarlink.android.R
import app.nectarlink.android.storage.PickFolderActivity
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.shadows.ShadowToast

/** A phone that comes without Android's own Files app, or has it turned off. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class FilePickersTest {
    private val app = RuntimeEnvironment.getApplication()

    // Starting what isn't there throws, as on a phone.
    private fun withoutFilesApp() = shadowOf(app).checkActivities(true)

    /** A screen that asked for nothing itself: it was open before. */
    private fun screen() = Robolectric.buildActivity(PickFolderActivity::class.java).create(Bundle()).get()

    @Test
    fun `picking files says there is no picker instead of closing the app`() {
        withoutFilesApp()
        val screen = screen()
        val picker = screen.activityResultRegistry.register("files", ActivityResultContracts.OpenMultipleDocuments()) {}
        assertFalse(picker.pick(screen, ANY_FILE))
        assertEquals(app.getString(R.string.no_file_picker), ShadowToast.getTextOfLatestToast())
    }

    @Test
    fun `picking a folder says so and closes its screen`() {
        withoutFilesApp()
        val screen = Robolectric.buildActivity(PickFolderActivity::class.java).create().get()
        assertTrue(screen.isFinishing)
        assertEquals(app.getString(R.string.no_file_picker), ShadowToast.getTextOfLatestToast())
    }

    @Test
    fun `a phone with a picker opens it`() {
        val screen = screen()
        val picker = screen.activityResultRegistry.register("files", ActivityResultContracts.OpenMultipleDocuments()) {}
        assertTrue(picker.pick(screen, ANY_FILE))
    }
}
