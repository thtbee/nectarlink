// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Application
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import app.nectarlink.android.R
import app.nectarlink.android.core.Device
import app.nectarlink.android.core.WakeState
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Link
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** A PC that didn't connect after Wake may be on, at its sign-in screen: the phone says so (#1291). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w400dp-h900dp")
@ConscryptMode(ConscryptMode.Mode.OFF)
class OfflineWakeBannerTest {
    @get:Rule val compose = createComposeRule()

    private val app = RuntimeEnvironment.getApplication()
    private val away = Device(
        id = "pc",
        name = "Desk",
        kind = DeviceKind.DESKTOP,
        os = "windows",
        model = null,
        pairedAt = 1,
        link = Link.Offline(null),
        canWake = true,
    )

    @Test
    fun `only a wake that went unanswered mentions sign-in, and never says the PC is off`() {
        var state by mutableStateOf(WakeState.Idle)
        compose.setContent { MaterialTheme { OfflineWakeBanner(away.copy(wakeState = state), onWake = {}) } }
        val signIn = app.getString(R.string.wake_sign_in_text)

        compose.onNodeWithText(signIn).assertDoesNotExist()
        state = WakeState.TimedOut
        compose.waitForIdle()
        compose.onNodeWithText(signIn).assertIsDisplayed()
        compose.onNodeWithText(app.getString(R.string.wake_not_connected_title, "Desk")).assertIsDisplayed()
    }
}
