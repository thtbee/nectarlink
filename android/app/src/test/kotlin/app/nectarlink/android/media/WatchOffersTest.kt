// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.media

import android.Manifest
import android.app.ActivityManager
import android.app.Application
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** What the PC hears about its offer: whether anybody can see it. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class WatchOffersTest {
    private val app = RuntimeEnvironment.getApplication()

    private fun shown(inFront: Boolean, notifications: Boolean): Boolean {
        val process = ActivityManager.RunningAppProcessInfo().apply {
            pid = android.os.Process.myPid()
            importance = if (inFront) {
                ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND
            } else {
                ActivityManager.RunningAppProcessInfo.IMPORTANCE_CACHED
            }
        }
        shadowOf(app.getSystemService(ActivityManager::class.java)).setProcesses(listOf(process))
        if (notifications) {
            shadowOf(app).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        } else {
            shadowOf(app).denyPermissions(Manifest.permission.POST_NOTIFICATIONS)
        }
        return WatchOffers.show(app, "pc", "PC", "player", "Title")
    }

    @Test
    fun `an offer nobody can see isn't called shown`() {
        assertEquals(false, shown(inFront = false, notifications = false))
        assertEquals(true, shown(inFront = true, notifications = false))
        assertEquals(true, shown(inFront = false, notifications = true))
    }
}
