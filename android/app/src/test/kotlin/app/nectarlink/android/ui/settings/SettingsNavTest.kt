// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import androidx.compose.runtime.saveable.SaverScope
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Settings' pages, where Back goes from each, and its own back stack. */
class SettingsNavTest {

    @Test
    fun tabletReselectOpensSearchAndBackClosesIt() {
        val nav = SettingsNav(listOf(SettingsPage.Home, SettingsPage.Section(SettingsSection.POWER)))
        assertFalse(nav.handlesBack(twoPane = true))
        nav.reselect(twoPane = true)
        assertEquals(SettingsPage.Search, nav.top)
        assertTrue(nav.handlesBack(twoPane = true))
        assertTrue(nav.pop())
        assertTrue(nav.atHome)
    }

    private val everyPage: List<SettingsPage> = buildList {
        add(SettingsPage.Home)
        add(SettingsPage.Search)
        SettingsSection.entries.forEach { add(SettingsPage.Section(it)) }
        add(SettingsPage.Device("studio"))
        SettingsSub.entries.filterNot { it.ofDevice }.forEach { add(SettingsPage.Sub(it)) }
        add(SettingsPage.Sub(SettingsSub.AWAY, "studio"))
        add(SettingsPage.Sub(SettingsSub.WIFI, "studio"))
        add(SettingsPage.License("Figtree", ""))
        add(SettingsPage.License("net.java.dev.jna:jna", "5.19.1"))
    }

    @Test
    fun everyPageSurvivesBeingWrittenDown() {
        everyPage.forEach { assertEquals(it.token, it, SettingsPage.parse(it.token)) }
        assertEquals(everyPage.size, everyPage.map { it.token }.toSet().size)
        // A device id with a colon in it still comes back whole.
        assertEquals(SettingsPage.Sub(SettingsSub.AWAY, "a:b"), SettingsPage.parse("sub:away:a:b"))
    }

    @Test
    fun nonsenseIsntAPage() {
        listOf("", "sec:", "sec:nope", "dev:", "sub:away", "sub:relay:studio", "sub:nope", "lic:", "lic:1.0:", "elsewhere").forEach {
            assertNull(it, SettingsPage.parse(it))
        }
    }

    @Test
    fun backGoesToWhereAPageOpensFrom() {
        assertEquals(SettingsPage.Home, SettingsPage.Section(SettingsSection.CLIPBOARD).parent())
        assertEquals(SettingsPage.Home, SettingsPage.Device("studio").parent())
        assertEquals(SettingsPage.Section(SettingsSection.POWER), SettingsPage.Sub(SettingsSub.BANKING).parent())
        assertEquals(SettingsPage.Section(SettingsSection.CONNECTION), SettingsPage.Sub(SettingsSub.RELAY).parent())
        assertEquals(SettingsPage.Section(SettingsSection.BATTERY), SettingsPage.Sub(SettingsSub.BATTERY_LIMITS).parent())
        assertEquals(SettingsPage.Section(SettingsSection.FILES), SettingsPage.Sub(SettingsSub.RECEIVED_FOLDER).parent())
        assertEquals(SettingsPage.Device("studio"), SettingsPage.Sub(SettingsSub.AWAY, "studio").parent())
        assertEquals(SettingsPage.Sub(SettingsSub.LICENSES), SettingsPage.License("iroh", "1.3.0").parent())
        assertEquals(
            listOf(SettingsPage.Home, SettingsPage.Section(SettingsSection.POWER), SettingsPage.Sub(SettingsSub.BANKING)),
            stackFor(SettingsPage.Sub(SettingsSub.BANKING)),
        )
        assertEquals(listOf(SettingsPage.Home), stackFor(SettingsPage.Home))
    }

    @Test
    fun pushPopAndHome() {
        val nav = SettingsNav(listOf(SettingsPage.Home))
        assertTrue(nav.atHome)
        assertFalse(nav.pop())
        nav.push(SettingsPage.Section(SettingsSection.BATTERY))
        nav.push(SettingsPage.Sub(SettingsSub.BATTERY_LIMITS))
        // Pushing the page that shows changes nothing.
        nav.push(SettingsPage.Sub(SettingsSub.BATTERY_LIMITS))
        assertEquals(3, nav.stack.size)
        assertTrue(nav.forward)
        assertTrue(nav.pop())
        assertFalse(nav.forward)
        assertEquals(SettingsPage.Section(SettingsSection.BATTERY), nav.top)
        nav.push(SettingsPage.Sub(SettingsSub.BATTERY_LIMITS))
        nav.home()
        assertTrue(nav.atHome)
    }

    @Test
    fun aLinkOpensItsPageOverItsParentsAndLightsItsRow() {
        val nav = SettingsNav(listOf(SettingsPage.Home, SettingsPage.Search))
        nav.open(SettingsLink(SettingsPage.Sub(SettingsSub.AWAY, "studio"), "away.notify"))
        assertEquals(
            listOf(SettingsPage.Home, SettingsPage.Device("studio"), SettingsPage.Sub(SettingsSub.AWAY, "studio")),
            nav.stack.toList(),
        )
        val lit = requireNotNull(nav.highlight)
        assertEquals("away.notify", lit.row)
        // The same row again lights again: a new nonce.
        nav.open(SettingsLink(SettingsPage.Sub(SettingsSub.AWAY, "studio"), "away.notify"))
        val again = requireNotNull(nav.highlight)
        assertTrue(again.nonce != lit.nonce)
        // Once shown it's cleared; an older one doesn't clear a newer one.
        nav.highlightShown(lit)
        assertEquals(again, nav.highlight)
        nav.highlightShown(again)
        assertNull(nav.highlight)
        // A link without a row lights nothing.
        nav.open(SettingsLink(SettingsPage.Section(SettingsSection.SOUND)))
        assertNull(nav.highlight)
    }

    @Test
    fun besideTheListAPickReplacesThePage() {
        val nav = SettingsNav(listOf(SettingsPage.Home))
        nav.showBeside(SettingsPage.Section(SettingsSection.POWER))
        nav.push(SettingsPage.Sub(SettingsSub.BANKING))
        nav.showBeside(SettingsPage.Device("studio"))
        assertEquals(listOf(SettingsPage.Home, SettingsPage.Device("studio")), nav.stack.toList())
    }

    @Test
    fun theStackIsSavedAndRestored() {
        val nav = SettingsNav(stackFor(SettingsPage.Sub(SettingsSub.RELAY)))
        val scope = SaverScope { true }
        val saved = with(SettingsNav.saver) { scope.save(nav) }!!
        val restored = SettingsNav.saver.restore(saved)!!
        assertEquals(nav.stack.toList(), restored.stack.toList())
        // Nothing usable comes back as the home list.
        assertEquals(listOf(SettingsPage.Home), SettingsNav(emptyList()).stack.toList())
    }

    @Test
    fun everyRowSitsOnOnePageOnly() {
        val keys = SettingRow.entries.map { it.key }
        assertEquals("row keys are unique", keys.size, keys.toSet().size)
        keys.forEach { assertEquals(it, it, SettingRow.byKey(it)?.key) }
        for (row in SettingRow.entries.filter { GITHUB.allows(it.gate) }) {
            val pages = everyPage.filter { row in rowsOn(it, GITHUB) }
            assertEquals(row.key, 1, pages.size)
        }
    }
}
