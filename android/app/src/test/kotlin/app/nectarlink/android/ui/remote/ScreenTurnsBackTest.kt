// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Application
import android.content.pm.ActivityInfo
import androidx.activity.ComponentActivity
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.NectarlinkTheme
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** The Gamepad is landscape, and only the Gamepad: nothing after it stays sideways. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w393dp-h873dp-mdpi")
@ConscryptMode(ConscryptMode.Mode.OFF)
class ScreenTurnsBackTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private enum class Page { Screen, Gamepad, Other }

    private val scene = ControlPcScene(RuntimeEnvironment.getApplication())
    private val pc = ControlPcScene.pc()
    private var page by mutableStateOf(Page.Screen)

    private fun goTo(next: Page): Int {
        page = next
        compose.waitForIdle()
        return compose.activity.requestedOrientation
    }

    @Test
    fun `the pages after the Gamepad and the PC's screen turn as the phone does`() {
        scene.running()
        scene.paired(pc)
        compose.setContent {
            NectarlinkTheme(Appearance(dynamicColor = false)) {
                CompositionLocalProvider(LocalReducedMotion provides true) {
                    when (page) {
                        Page.Screen -> PcMirrorView(pcId = pc.id, pcName = pc.name, core = scene.core)
                        Page.Gamepad -> GamepadScreen(pc, scene.core, onClose = {})
                        Page.Other -> Unit
                    }
                }
            }
        }
        compose.waitForIdle()
        repeat(2) {
            assertEquals(ActivityInfo.SCREEN_ORIENTATION_USER_LANDSCAPE, goTo(Page.Gamepad))
            assertEquals(ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED, goTo(Page.Screen))
            assertEquals(ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED, goTo(Page.Other))
            goTo(Page.Screen)
        }
    }
}
