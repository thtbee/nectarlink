// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.widget

import android.app.Application
import android.appwidget.AppWidgetManager
import android.content.Context
import android.os.Bundle
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.ImageView
import app.nectarlink.android.R
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.CoreStatus
import app.nectarlink.android.core.Device
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Link
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/**
 * Every widget draws on Android 9 as it does today (#1686). A launcher shows one that calls what
 * its Android doesn't let widgets call as "Problem loading widget", which only drawing it tells.
 */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class WidgetsOnOldAndroidTest {
    private val context: Context get() = RuntimeEnvironment.getApplication()

    private fun pc(online: Boolean) = Device(
        id = "pc",
        name = "Desk",
        kind = DeviceKind.DESKTOP,
        os = "windows",
        model = null,
        pairedAt = 1,
        link = if (online) Link.Online(relayed = false, usb = false, rttMs = 8u) else Link.Offline(lastSeen = null),
        features = emptyList(),
        unlockEnabled = false,
    )

    private fun options(width: Int, height: Int) = Bundle().apply {
        putInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, width)
        putInt(AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT, height)
        putInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT, height)
    }

    private fun drawAll() {
        val widgets = listOf(
            PcWidgetProvider(),
            ActionsWidgetProvider(),
            NowPlayingWidgetProvider(),
            FromPcWidgetProvider(),
            UnlockWidgetProvider(),
        )
        val states = listOf(null, emptyList(), listOf(pc(online = false)), listOf(pc(online = true)))
            .map { devices -> devices?.let { CoreState(status = CoreStatus.Ready("phone"), devices = it) } }
        val sizes = listOf(Bundle(), options(57, 60), options(110, 60), options(300, 60), options(300, 200), options(300, 420))
        for (widget in widgets) for (state in states) for (size in sizes) for (look in WidgetLook.entries) {
            val kind = WidgetKind.entries.first { it.provider == widget.javaClass }
            // As it starts, and with everything the user can pick.
            for (actions in listOf(null, kind.choices)) {
                val drawn = widget.render(context, 1, size, state, WidgetConfig(look, actions)).apply(context, FrameLayout(context))
                assertNotNull("${widget.javaClass.simpleName} $look", drawn)
            }
        }
    }

    @Test
    @Config(sdk = [28])
    fun everyWidgetDrawsOnAndroid9() = drawAll()

    @Test
    @Config(sdk = [35])
    fun everyWidgetDrawsOnAndroid15() = drawAll()

    @Test
    @Config(sdk = [28])
    fun withNothingPlayingTheButtonsFadeOnAndroid9Too() {
        val drawn = NowPlayingWidgetProvider()
            .render(context, 1, Bundle(), CoreState(status = CoreStatus.Ready("phone"), devices = listOf(pc(online = true))))
            .apply(context, FrameLayout(context))
        val play = drawn.findViewById<ViewGroup>(R.id.np_controls).getChildAt(1)
        assertEquals(97, play.findViewById<ImageView>(R.id.control_icon).imageAlpha)
    }
}
