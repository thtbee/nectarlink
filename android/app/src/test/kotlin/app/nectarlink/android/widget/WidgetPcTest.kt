// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.widget

import android.app.Application
import android.appwidget.AppWidgetManager
import android.content.Context
import android.os.Bundle
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.TextView
import app.nectarlink.android.R
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.CoreStatus
import app.nectarlink.android.core.Device
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Link
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** Which PC a widget acts on: the one picked for it, and never another. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class WidgetPcTest {
    private val context: Context get() = RuntimeEnvironment.getApplication()

    private fun pc(id: String) = Device(
        id = id,
        name = "PC $id",
        kind = DeviceKind.DESKTOP,
        os = "windows",
        model = null,
        pairedAt = 1,
        link = Link.Online(relayed = false, usb = false, rttMs = 8u),
        features = emptyList(),
        unlockEnabled = false,
    )

    private fun state(vararg ids: String) =
        CoreState(status = CoreStatus.Ready("phone"), devices = ids.map(::pc))

    private fun draw(widget: BloomWidget, state: CoreState): View {
        val size = Bundle().apply {
            putInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, 320)
            putInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT, 180)
        }
        val kind = WidgetKind.entries.first { it.provider == widget.javaClass }
        return widget.render(context, WIDGET, size, state, WidgetConfig(WidgetLook.HONEY, kind.standard.takeIf { it.isNotEmpty() }))
            .apply(context, FrameLayout(context))
    }

    @Test
    fun aWidgetNeverTakesAnotherPcThanTheOnePicked() {
        assertEquals("the first one, until one is picked", "work", Widgets.pcFor(context, WIDGET, state("work", "home"))?.id)
        assertFalse(Widgets.pcIsGone(context, WIDGET, state("work", "home")))

        Widgets.choosePc(context, WIDGET, "home")
        assertEquals("home", Widgets.pcFor(context, WIDGET, state("work", "home"))?.id)
        assertNull(Widgets.pcFor(context, WIDGET, state("work")))
        assertTrue(Widgets.pcIsGone(context, WIDGET, state("work")))
        assertFalse("nothing to choose from: No PC paired", Widgets.pcIsGone(context, WIDGET, state()))
        assertEquals("paired again as itself", "home", Widgets.pcFor(context, WIDGET, state("work", "home"))?.id)
    }

    @Test
    fun aWidgetGoesAlongWithAPcThatWasPairedAgain() {
        Widgets.choosePc(context, WIDGET, "home")
        Widgets.choosePc(context, WIDGET + 1, "work")
        Widgets.movePcs(context, mapOf("home" to "home 2", "home 2" to "home 3"))
        assertEquals("home 3", Widgets.pickedPc(context, WIDGET))
        assertEquals("work", Widgets.pickedPc(context, WIDGET + 1))
    }

    @Test
    fun withoutItsPcAWidgetSaysSoAndATapChooses() {
        Widgets.choosePc(context, WIDGET, "home")
        val gone = context.getString(R.string.widget_pc_gone)
        val choose = context.getString(R.string.widget_choose_pc)

        val actions = draw(ActionsWidgetProvider(), state("work"))
        assertEquals(0, actions.findViewById<ViewGroup>(R.id.act_rows).childCount)
        assertEquals("$gone\n$choose", actions.findViewById<TextView>(R.id.act_gone).text.toString())
        assertTrue(actions.findViewById<View>(R.id.act_root).hasOnClickListeners())

        val glance = draw(PcWidgetProvider(), state("work"))
        assertEquals(gone, glance.findViewById<TextView>(R.id.widget_pc_name).text.toString())
        assertEquals(choose, glance.findViewById<TextView>(R.id.widget_pc_subtitle).text.toString())

        val playing = draw(NowPlayingWidgetProvider(), state("work"))
        assertEquals(gone, playing.findViewById<TextView>(R.id.np_title).text.toString())
        assertEquals(choose, playing.findViewById<TextView>(R.id.np_subtitle).text.toString())

        val unlock = draw(UnlockWidgetProvider(), state("work"))
        assertEquals(choose, unlock.findViewById<TextView>(R.id.unlock_label).text.toString())
        assertEquals("$gone. $choose", unlock.findViewById<View>(R.id.unlock_tile).contentDescription.toString())

        // The PC is there again: the tiles too.
        val back = draw(ActionsWidgetProvider(), state("work", "home"))
        assertTrue(back.findViewById<ViewGroup>(R.id.act_rows).childCount > 0)
        assertEquals(View.GONE, back.findViewById<View>(R.id.act_gone).visibility)
    }

    private companion object {
        const val WIDGET = 7
    }
}
