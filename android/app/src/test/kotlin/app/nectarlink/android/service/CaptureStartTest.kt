// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.service

import android.app.Application
import android.content.ComponentName
import android.content.ContextWrapper
import android.content.Intent
import app.nectarlink.android.recorder.RecorderService
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class CaptureStartTest {
    @Test
    fun refusedCaptureAndRecorderControlsNeverArmForegroundDeadline() {
        val refused = IllegalStateException("background")
        val context = object : ContextWrapper(RuntimeEnvironment.getApplication()) {
            var attempts = 0
            var foreground = 0

            override fun startService(service: Intent): ComponentName? {
                attempts++
                throw refused
            }

            override fun startForegroundService(service: Intent): ComponentName? {
                foreground++
                return service.component
            }
        }
        assertEquals(refused, ForegroundServiceStart.capture(context, Intent()).exceptionOrNull())
        RecorderService.pause(context)
        RecorderService.resume(context)
        RecorderService.stop(context)
        assertEquals(4, context.attempts)
        assertEquals(0, context.foreground)
    }
}
