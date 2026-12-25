// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import androidx.compose.ui.unit.dp
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.settings.heroHeightFor
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Link
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Which screen shows, and which one the back gesture shows under it. */
class NavPlaceTest {
    @Test
    fun backLeadsToTheScreenItWasOpenedFrom() {
        val chatOverTimeline = NavPlace(chat = "pc", timeline = true)
        assertEquals(ScreenRoute.Chat("pc"), chatOverTimeline.route)
        assertEquals(ScreenRoute.Timeline, chatOverTimeline.without(chatOverTimeline.route).route)

        val remoteOverDesk = NavPlace(remote = "pc", desk = "pc")
        assertEquals(ScreenRoute.Remote("pc"), remoteOverDesk.route)
        assertEquals(ScreenRoute.Desk("pc"), remoteOverDesk.without(remoteOverDesk.route).route)

        val answers = NavPlace(yourReports = "", report = true)
        assertEquals(ScreenRoute.YourReports(""), answers.route)
        assertEquals(ScreenRoute.Report, answers.without(answers.route).route)
    }

    @Test
    fun everyScreenAloneLeadsBackToTheTabs() {
        val alone = listOf(
            NavPlace(walkthrough = true), NavPlace(featuresGuide = true), NavPlace(yourReports = ""), NavPlace(report = true),
            NavPlace(pairing = true), NavPlace(chat = "a"), NavPlace(timeline = true), NavPlace(clipboard = true),
            NavPlace(webcam = "a"), NavPlace(record = "a"), NavPlace(deck = "a"), NavPlace(remote = "a"), NavPlace(desk = "a"),
        )
        for (place in alone) {
            assertFalse(place.toString(), place.route == ScreenRoute.Main)
            assertEquals(place.toString(), ScreenRoute.Main, place.without(place.route).route)
        }
    }

    @Test
    fun theTabsGoToTheSideWhereUnderThePageTheyDTakeItsRoom() {
        assertFalse(tabsAtSide(411.dp, 891.dp))
        assertTrue("a phone held sideways", tabsAtSide(891.dp, 411.dp))
        assertTrue("an open foldable", tabsAtSide(673.dp, 841.dp))
    }

    @Test
    fun settingsBigTitleIsOnlyThereWithRoomForIt() {
        assertEquals(0.dp, heroHeightFor(411, 1f))
        assertEquals(68.dp, heroHeightFor(891, 1f))
        assertTrue(heroHeightFor(640, 2f) > heroHeightFor(640, 1f))
    }

    private fun device(id: String, name: String, os: String = "windows", pairedAt: Long = 1) =
        Device(id = id, name = name, kind = DeviceKind.DESKTOP, os = os, model = null, pairedAt = pairedAt, link = Link.Offline(null))

    @Test
    fun devicesWithOneNameSayWhatTellsThemApart() {
        val names = { devices: List<Device> -> distinctNames(devices, system = { it.os }, paired = { "paired ${it.pairedAt}" }) }
        assertEquals(mapOf("a" to "Desk", "b" to "Laptop"), names(listOf(device("a", "Desk"), device("b", "Laptop"))))
        assertEquals(
            mapOf("a" to "LOQie · windows", "b" to "loqie · linux"),
            names(listOf(device("a", "LOQie"), device("b", "loqie", os = "linux"))),
        )
        assertEquals(
            mapOf("a" to "LOQie · paired 1", "b" to "LOQie · paired 2"),
            names(listOf(device("a", "LOQie"), device("b", "LOQie", pairedAt = 2))),
        )
        assertEquals(mapOf("a" to "LOQie · 1", "b" to "LOQie · 2"), names(listOf(device("a", "LOQie"), device("b", "LOQie"))))
    }
}
