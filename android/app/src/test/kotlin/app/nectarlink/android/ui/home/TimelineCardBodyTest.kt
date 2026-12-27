// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import android.app.Application
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.test.core.app.ApplicationProvider
import app.nectarlink.android.R
import app.nectarlink.core.TimelineEntry
import app.nectarlink.core.TimelineKind
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** Home's Timeline card says of a note written here whether the PC has it (#698). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class TimelineCardBodyTest {
    @get:Rule val compose = createComposeRule()

    private val app: Application get() = ApplicationProvider.getApplicationContext()

    private fun note(id: Long, text: String, target: String) = TimelineEntry(
        id = id,
        kind = TimelineKind.MESSAGE,
        deviceId = "pc",
        deviceName = "Desk",
        incoming = false,
        timestamp = 1_700_000_000L - id,
        title = "",
        detail = text,
        target = target,
        sizeBytes = 0uL,
        durationSecs = 0uL,
        refId = "chat:$id",
        clipAvailable = false,
        imageDataUrl = null,
    )

    @Test
    fun aNoteThatWaitsOrFailedIsntCalledSent() {
        val notes = listOf(note(1, "milk", "waiting"), note(2, "eggs", "failed"), note(3, "bread", ""))
        compose.setContent { TimelineCardBody(size = CardSize.M, entries = notes, onOpen = {}) }
        compose.onNodeWithText(app.getString(R.string.chat_state_waiting)).assertIsDisplayed()
        compose.onNodeWithText(app.getString(R.string.chat_state_failed)).assertIsDisplayed()
        // The only one that arrived.
        compose.onNodeWithText(app.getString(R.string.clipboard_history_sent_to, "Desk")).assertIsDisplayed()
    }
}
