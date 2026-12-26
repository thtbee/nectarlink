// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import android.R
import android.app.Application
import android.content.pm.PackageManager
import android.graphics.Color
import android.view.ContextThemeWrapper
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** A see-through screen of ours never paints the bars of the app under it black (#1657, #1672). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class OverlayThemeTest {
    @Test
    fun seeThroughScreensLeaveTheBarsAlone() {
        val app = RuntimeEnvironment.getApplication()
        @Suppress("DEPRECATION")
        val activities = app.packageManager.getPackageInfo(app.packageName, PackageManager.GET_ACTIVITIES).activities.orEmpty()
        val seeThrough = activities.filter { it.name.startsWith("app.nectarlink.") && it.themeResource != 0 }.filter { activity ->
            val attributes = intArrayOf(
                R.attr.windowIsTranslucent,
                R.attr.windowDrawsSystemBarBackgrounds,
                R.attr.statusBarColor,
                R.attr.navigationBarColor,
            )
            // obtainStyledAttributes wants them in order.
            val sorted = attributes.sortedArray()
            val values = ContextThemeWrapper(app, activity.themeResource).obtainStyledAttributes(sorted)
            try {
                val translucent = values.getBoolean(sorted.indexOf(R.attr.windowIsTranslucent), false)
                if (translucent) {
                    assertTrue(activity.name, values.getBoolean(sorted.indexOf(R.attr.windowDrawsSystemBarBackgrounds), false))
                    assertEquals(activity.name, Color.TRANSPARENT, values.getColor(sorted.indexOf(R.attr.statusBarColor), Color.BLACK))
                    assertEquals(activity.name, Color.TRANSPARENT, values.getColor(sorted.indexOf(R.attr.navigationBarColor), Color.BLACK))
                }
                translucent
            } finally {
                values.recycle()
            }
        }
        assertTrue("SendActivity is one", seeThrough.any { it.name.endsWith(".SendActivity") })
    }
}
