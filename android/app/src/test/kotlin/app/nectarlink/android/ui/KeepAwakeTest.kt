// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import android.app.Application
import android.view.View
import android.view.Window
import androidx.activity.compose.LocalActivity
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.test.junit4.createComposeRule
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class KeepAwakeTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun overlappingScreensShareOneCallbackAndRestoreTheOriginalViewFlag() {
        val first = mutableStateOf(false)
        val second = mutableStateOf(false)
        lateinit var view: View
        lateinit var window: Window
        compose.setContent {
            view = LocalView.current
            window = LocalActivity.current!!.window
            if (first.value) {
                rememberTouchedRecently()
                KeepScreenOn(true)
            }
            if (second.value) {
                rememberTouchedRecently()
                KeepScreenOn(true)
            }
        }
        val original = compose.runOnIdle { window.callback }
        for (before in listOf(false, true)) {
            compose.runOnIdle {
                view.keepScreenOn = before
                first.value = true
            }
            val watcher = compose.runOnIdle {
                assertNotSame(original, window.callback)
                second.value = true
                window.callback
            }
            compose.runOnIdle {
                assertSame(watcher, window.callback)
                first.value = false
            }
            compose.runOnIdle {
                assertTrue(view.keepScreenOn)
                assertSame(watcher, window.callback)
                second.value = false
            }
            compose.runOnIdle {
                assertEquals(before, view.keepScreenOn)
                assertSame(original, window.callback)
            }
        }
    }
}
