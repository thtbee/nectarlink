// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.widget

import android.app.Application
import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.content.Context
import android.content.res.Configuration
import android.os.Bundle
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.TextView
import app.nectarlink.android.R
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.CoreStatus
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Link
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** A widget's own colours and actions (#1442), and that nobody's widgets change by updating. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class WidgetConfigTest {
    private val context: Context get() = RuntimeEnvironment.getApplication()

    private fun pc(online: Boolean, id: String = "pc") = Device(
        id = id,
        name = "Desk",
        kind = DeviceKind.DESKTOP,
        os = "windows",
        model = null,
        pairedAt = 1,
        link = if (online) Link.Online(relayed = false, usb = false, rttMs = 8u) else Link.Offline(lastSeen = null),
        features = emptyList(),
        unlockEnabled = false,
    )

    private fun state(vararg pcs: Device) = CoreState(status = CoreStatus.Ready("phone"), devices = pcs.toList())

    private fun size(width: Int, height: Int) = Bundle().apply {
        putInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, width)
        putInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT, height)
    }

    private fun place(kind: WidgetKind): Int =
        shadowOf(AppWidgetManager.getInstance(context)).createWidget(kind.provider, R.layout.widget_unlock)

    private fun draw(kind: WidgetKind, state: CoreState, config: WidgetConfig, size: Bundle = size(320, 72)): View =
        kind.provider.getDeclaredConstructor().newInstance()
            .render(context, 7, size, state, config).apply(context, FrameLayout(context))

    private fun tiles(widget: View): List<View> {
        val rows = widget.findViewById<ViewGroup>(R.id.act_rows)
        return (0 until rows.childCount).flatMap { row ->
            val tiles = rows.getChildAt(row) as ViewGroup
            (0 until tiles.childCount).map { tiles.getChildAt(it).findViewById(R.id.tile) }
        }
    }

    @Test
    fun widgetsFromBeforeAnUpdateKeepTheirLook() {
        val before = place(WidgetKind.ACTIONS)
        WidgetConfigs.rememberPlaced(context) { true }
        assertEquals(WidgetConfig(WidgetLook.AS_PLACED, null), WidgetConfigs.of(context, before))
        // One added later follows the app, whichever way the app was installed.
        val later = place(WidgetKind.PC)
        WidgetConfigs.rememberPlaced(context) { true }
        assertEquals(WidgetConfig(WidgetLook.APP, null), WidgetConfigs.of(context, later))
    }

    @Test
    fun aNewInstallHasNoneFromBefore() {
        val first = place(WidgetKind.ACTIONS)
        WidgetConfigs.rememberPlaced(context) { false }
        assertEquals(WidgetLook.APP, WidgetConfigs.of(context, first).look)
    }

    @Test
    fun whatIsPickedIsKeptUntilTheWidgetGoes() {
        val picked = WidgetConfig(WidgetLook.GRAPHITE, listOf(WidgetAction.LOCK, WidgetAction.RING))
        WidgetConfigs.save(context, 3, picked)
        assertEquals(picked, WidgetConfigs.of(context, 3))
        assertEquals("another widget's own", WidgetConfig(), WidgetConfigs.of(context, 33))
        ActionsWidgetProvider().onDeleted(context, intArrayOf(3))
        assertEquals(WidgetConfig(), WidgetConfigs.of(context, 3))
    }

    @Test
    fun oneActionAlwaysStaysAndTheOrderIsTheUsers() {
        val kind = WidgetKind.PC
        val one = WidgetConfig().toggled(kind, WidgetAction.POWER)
        assertEquals(listOf(WidgetAction.RING), one.actionsOf(kind))
        assertEquals("the last one stays on", one, one.toggled(kind, WidgetAction.RING))
        val two = one.toggled(kind, WidgetAction.LOCK)
        assertEquals(listOf(WidgetAction.RING, WidgetAction.LOCK), two.actionsOf(kind))
        assertEquals(listOf(WidgetAction.LOCK, WidgetAction.RING), two.moved(kind, WidgetAction.LOCK, up = true).actionsOf(kind))
        assertEquals("already last", two, two.moved(kind, WidgetAction.LOCK, up = false))
        // A name this version doesn't know, and one another widget has.
        assertEquals(kind.standard, WidgetConfig(actions = listOf(WidgetAction.LAST_CLIP)).actionsOf(kind))
        assertEquals("the first change keeps the honey it showed", WidgetLook.HONEY, WidgetConfig(WidgetLook.AS_PLACED).toggled(kind, WidgetAction.LOCK).look)
    }

    @Test
    fun wallpaperColorsAreOfferedFromAndroid12() {
        assertTrue(WidgetLook.WALLPAPER !in WidgetLook.offered(sdk = 30))
        assertTrue(WidgetLook.WALLPAPER in WidgetLook.offered(sdk = 31))
        assertTrue(WidgetLook.AS_PLACED !in WidgetLook.offered(sdk = 35))
        assertEquals(WidgetLook.entries.size, WidgetLook.entries.map { it.key }.toSet().size)
        assertEquals(WidgetAction.entries.size, WidgetAction.entries.map { it.key }.toSet().size)
    }

    @Test
    fun aWidgetShowsWhatWasPickedInItsOrder() {
        val actions = listOf(WidgetAction.LOCK, WidgetAction.CLIPBOARD, WidgetAction.CONTROL)
        val drawn = draw(WidgetKind.ACTIONS, state(pc(online = true)), WidgetConfig(WidgetLook.HONEY, actions))
        assertEquals(actions.map { context.getString(it.label) }, tiles(drawn).map { it.contentDescription })
    }

    @Test
    fun aPcThatsAwayDimsWhatNeedsIt() {
        val actions = listOf(WidgetAction.CLIPBOARD, WidgetAction.LOCK, WidgetAction.POWER, WidgetAction.CONTROL)
        val away = draw(WidgetKind.ACTIONS, state(pc(online = false)), WidgetConfig(WidgetLook.HONEY, actions))
        assertEquals(listOf(1f, 0.38f, 1f, 0.38f), tiles(away).map { it.alpha })
        val here = draw(WidgetKind.ACTIONS, state(pc(online = true)), WidgetConfig(WidgetLook.HONEY, listOf(WidgetAction.CONTROL)))
        assertEquals(listOf(1f), tiles(here).map { it.alpha })
    }

    /** Drawn again over itself, as a launcher does, a widget has no tile twice. */
    @Test
    fun drawnAgainItHasTheSameTiles() {
        val config = WidgetConfig(WidgetLook.HONEY, listOf(WidgetAction.LOCK, WidgetAction.RING))
        val drawn = draw(WidgetKind.ACTIONS, state(pc(online = true)), config)
        ActionsWidgetProvider().render(context, 7, size(320, 72), state(pc(online = false)), config).reapply(context, drawn)
        assertEquals(2, tiles(drawn).size)
    }

    @Test
    fun twoPcsOpenTheirOwnScreens() {
        val desk = pc(online = true, id = "desk")
        val laptop = pc(online = true, id = "laptop")
        val screens = mapOf(WidgetAction.CONTROL to "remote_pc", WidgetAction.DECK to "deck_pc", WidgetAction.WEBCAM to "webcam_pc", WidgetAction.CHAT to "open_chat")
        for ((action, extra) in screens) {
            val first: PendingIntent = WidgetTiles.tap(context, 1, action, desk)
            val second: PendingIntent = WidgetTiles.tap(context, 2, action, laptop)
            assertNotEquals(first, second)
            // The one drawn last doesn't take over the other's.
            assertEquals("desk", shadowOf(first).savedIntent.getStringExtra(extra))
            assertEquals("laptop", shadowOf(second).savedIntent.getStringExtra(extra))
        }
    }

    @Test
    fun colorsFollowTheLookAndTheMode() {
        val graphite = checkNotNull(WidgetColors.of(context, WidgetLook.GRAPHITE, null))
        assertEquals(0xFFF5F2EB.toInt(), graphite.light.surface)
        assertEquals(0xFF0D0D0E.toInt(), graphite.dark.surface)
        assertNull("as its layout has them", WidgetColors.of(context, WidgetLook.AS_PLACED, null))
        val alwaysDark = WidgetColors.of(context, Appearance(theme = "graphite", mode = "dark"), null)
        assertEquals(alwaysDark.dark, alwaysDark.light)
        val ocean = WidgetColors.of(context, Appearance(seed = "ocean", dynamicColor = false), null)
        assertEquals(0xFF2F628C.toInt(), ocean.light.primary)
        val black = WidgetColors.of(context, Appearance(theme = "graphite", amoled = true), null)
        assertEquals(0xFF000000.toInt(), black.dark.surface)
        assertEquals("only at night", graphite.light, black.light)
    }

    /** Honey from the picker is the honey widgets always had, by day and by night. */
    @Test
    fun honeyIsTheOneFromTheLayouts() {
        val honey = checkNotNull(WidgetColors.of(context, WidgetLook.HONEY, null))
        assertEquals(0xFFFFF8F3.toInt(), honey.light.surface)
        assertEquals(0xFF17130E.toInt(), honey.dark.surface)
        assertEquals(context.getColor(R.color.widget_primary), honey.light.primary)
    }

    /** What's written stays readable on what it's written on, in every look and mode. */
    @Test
    fun everyLookIsReadable() {
        val looks = listOf("bloom", "glass", "graphite", "hive").flatMap { theme ->
            listOf("honey", "lavender", "ocean", "sage", "black").flatMap { seed ->
                listOf(false, true).map { black -> Appearance(theme = theme, seed = seed, dynamicColor = false, amoled = black) }
            }
        }
        for (look in looks) {
            val colors = WidgetColors.of(context, look, null)
            for (p in listOf(colors.light, colors.dark)) {
                val pairs = listOf(
                    p.onSurface to p.surface, p.onSurface to p.container, p.onSurfaceVariant to p.surface, p.onSurfaceVariant to p.container,
                    p.primary to p.surface, p.primary to p.container, p.onPrimary to p.primary, p.onPrimaryContainer to p.primaryContainer,
                    p.onSurface to p.containerHigh,
                )
                for ((ink, on) in pairs) {
                    val contrast = androidx.core.graphics.ColorUtils.calculateContrast(ink, on)
                    assertTrue("$look $p: $contrast", contrast >= 4.5)
                }
            }
        }
    }

    @Test
    @Config(sdk = [28], qualifiers = "night")
    fun beforeAndroid12ItIsDrawnInTheModeThePhoneIsIn() {
        val night = context.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK
        assertEquals(Configuration.UI_MODE_NIGHT_YES, night)
        val drawn = draw(WidgetKind.PC, state(pc(online = true)), WidgetConfig(WidgetLook.GRAPHITE), size(160, 200))
        assertEquals(0xFFE8EAED.toInt(), drawn.findViewById<TextView>(R.id.widget_pc_name).currentTextColor)
        assertTrue(drawn.findViewById<ImageView>(android.R.id.background).colorFilter != null)
    }

    @Test
    fun anotherAppsWidgetIsNone() {
        assertNull(WidgetKind.of(context, 4711))
        assertEquals(WidgetKind.entries.size, WidgetKind.entries.map { ComponentName(context, it.provider) }.toSet().size)
    }
}
