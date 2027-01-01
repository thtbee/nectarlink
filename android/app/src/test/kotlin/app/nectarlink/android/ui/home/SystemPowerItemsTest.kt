// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import app.nectarlink.android.core.Device
import app.nectarlink.core.DeckState
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Feature
import app.nectarlink.core.FeatureStatus
import app.nectarlink.core.Link
import app.nectarlink.core.PcBacklight
import app.nectarlink.core.Upgrade
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SystemPowerItemsTest {
    private val spec = HomeLayoutRules.specFor(HomeDeviceKind.PC, HomeCardIds.SYSTEM_POWER)!!
    private val updatePc = FeatureStatus.Locked(Upgrade("updateApp", "desktop", 2u))

    private fun radios(wifi: Boolean?, bluetooth: Boolean?) = DeckState(
        playing = false,
        volume = 30u,
        muted = false,
        micMuted = null,
        outputDevices = emptyList(),
        togglesOn = emptyList(),
        wifi = wifi,
        bluetooth = bluetooth,
        locked = null,
    )

    private fun pc(
        os: String,
        available: List<String>,
        locked: Map<String, FeatureStatus> = emptyMap(),
        deckState: DeckState? = radios(wifi = true, bluetooth = true),
        unlockEnabled: Boolean = true,
    ) = Device(
        id = "pc",
        name = "Desk",
        kind = DeviceKind.DESKTOP,
        os = os,
        model = null,
        pairedAt = 1,
        link = Link.Online(relayed = false, usb = false, rttMs = 8u),
        features = available.map { Feature(it, FeatureStatus.Available) } + locked.map { (id, s) -> Feature(id, s) },
        deckState = deckState,
        unlockEnabled = unlockEnabled,
    )

    /** A Linux PC from before this fix: shutdown and sleep, no restart, no hibernation set up, no screen off. */
    private val oldLinux = pc(
        os = "linux",
        available = listOf("device.pc_actions", "device.pc_shutdown"),
        locked = mapOf(
            "device.pc_restart" to updatePc,
            "device.pc_hibernate" to updatePc,
            "device.pc_screen_off" to updatePc,
            "device.pc_brightness" to updatePc,
            "device.unlock_from_phone" to updatePc,
        ),
        deckState = radios(wifi = true, bluetooth = null),
    )

    private val everything = listOf(
        "device.pc_actions",
        "device.pc_shutdown",
        "device.pc_restart",
        "device.pc_hibernate",
        "device.pc_screen_off",
        "device.pc_brightness",
        "device.unlock_from_phone",
    )

    @Test
    fun theLinuxPcInTheReportSaysWhyEachHiddenItemIsMissing() {
        val block = { id: String -> systemPowerItemBlock(oldLinux, id) }
        assertNull(block(HomeCardItemIds.RADIOS))
        assertNull(block(HomeCardItemIds.RING))
        assertNull(block(HomeCardItemIds.RECORD))
        assertNull(block(HomeCardItemIds.LOCK))
        assertNull(block(HomeCardItemIds.SLEEP))
        assertNull(block(HomeCardItemIds.SHUTDOWN))
        assertEquals(ItemBlock.NOT_ON_THIS_PC, block(HomeCardItemIds.RESTART))
        assertEquals(ItemBlock.NEEDS_SETUP_ON_PC, block(HomeCardItemIds.HIBERNATE))
        // Linux unlocks only when its lock screen asks the phone.
        assertEquals(ItemBlock.NOT_ON_THIS_PC, block(HomeCardItemIds.UNLOCK))
        assertEquals(ItemBlock.NOT_ON_THIS_PC, block(HomeCardItemIds.SCREEN_OFF))
        assertEquals(ItemBlock.NOT_ON_THIS_PC, block(HomeCardItemIds.BRIGHTNESS))
    }

    @Test
    fun theCardShowsTheTickedItemsThePcCanDoInTheChosenOrder() {
        val ticked = listOf(
            HomeCardItemIds.RESTART,
            HomeCardItemIds.RADIOS,
            HomeCardItemIds.RING,
            HomeCardItemIds.UNLOCK,
            HomeCardItemIds.LOCK,
            HomeCardItemIds.HIBERNATE,
            HomeCardItemIds.SHUTDOWN,
        )
        assertEquals(
            listOf(HomeCardItemIds.RADIOS, HomeCardItemIds.RING, HomeCardItemIds.LOCK, HomeCardItemIds.SHUTDOWN),
            systemPowerShown(oldLinux, ticked),
        )
        val updated = pc(os = "linux", available = everything)
        assertEquals(ticked, systemPowerShown(updated, ticked))
        assertEquals(
            listOf(HomeCardItemIds.SCREEN_OFF, HomeCardItemIds.RESTART),
            systemPowerShown(updated, listOf(HomeCardItemIds.SCREEN_OFF, HomeCardItemIds.RESTART)),
        )
    }

    @Test
    fun everyItemTheCardCanShowIsOneTheChooserOffers() {
        val pcs = listOf(
            oldLinux,
            pc(os = "linux", available = everything),
            pc(os = "windows", available = listOf("device.pc_actions"), deckState = null),
            pc(os = "macos", available = listOf("device.pc_actions", "device.pc_screen_off"), deckState = radios(null, null)),
        )
        for (device in pcs) {
            for (id in spec.choosableItems) {
                if (systemPowerItemReady(device, id)) {
                    assertNull("${device.os} $id", systemPowerItemBlock(device, id))
                }
            }
        }
    }

    @Test
    fun windowsNeedsItsAddOnToUnlockAndHibernationTurnedOn() {
        val windows = pc(
            os = "windows",
            available = listOf("device.pc_actions", "device.pc_shutdown", "device.pc_restart"),
            locked = mapOf("device.unlock_from_phone" to updatePc, "device.pc_hibernate" to updatePc),
        )
        assertEquals(ItemBlock.NEEDS_SETUP_ON_PC, systemPowerItemBlock(windows, HomeCardItemIds.UNLOCK))
        assertEquals(ItemBlock.NEEDS_SETUP_ON_PC, systemPowerItemBlock(windows, HomeCardItemIds.HIBERNATE))
        assertNull(systemPowerItemBlock(windows, HomeCardItemIds.RESTART))
    }

    @Test
    fun aMacDoesntHibernateOnRequest() {
        val mac = pc(os = "macos", available = listOf("device.pc_actions"), locked = mapOf("device.pc_hibernate" to updatePc))
        assertEquals(ItemBlock.NOT_ON_THIS_PC, systemPowerItemBlock(mac, HomeCardItemIds.HIBERNATE))
    }

    @Test
    fun switchesOffOnThisPhoneSayTurnedOff() {
        val toggleOff = FeatureStatus.Locked(Upgrade("enableToggle", "unlock", 0u))
        val pcActionsOff = FeatureStatus.Locked(Upgrade("enableToggle", "pc_actions", 0u))
        val off = pc(
            os = "windows",
            available = emptyList(),
            locked = mapOf("device.unlock_from_phone" to toggleOff, "device.pc_actions" to pcActionsOff),
        )
        assertEquals(ItemBlock.TURNED_OFF, systemPowerItemBlock(off, HomeCardItemIds.UNLOCK))
        assertEquals(ItemBlock.TURNED_OFF, systemPowerItemBlock(off, HomeCardItemIds.LOCK))
        // Restart needs PC actions first, and they're off.
        assertEquals(ItemBlock.TURNED_OFF, systemPowerItemBlock(off, HomeCardItemIds.RESTART))
        // The phone's own Unlock switch for this PC.
        val unlockOff = pc(os = "windows", available = everything, unlockEnabled = false)
        assertEquals(ItemBlock.TURNED_OFF, systemPowerItemBlock(unlockOff, HomeCardItemIds.UNLOCK))
        assertFalse(systemPowerItemReady(unlockOff, HomeCardItemIds.UNLOCK))
    }

    @Test
    fun radiosAreOfferedUnlessThePcReportsNeither() {
        assertNull(systemPowerItemBlock(pc(os = "linux", available = everything, deckState = null), HomeCardItemIds.RADIOS))
        assertNull(systemPowerItemBlock(pc(os = "linux", available = everything, deckState = radios(false, null)), HomeCardItemIds.RADIOS))
        assertEquals(
            ItemBlock.NOT_ON_THIS_PC,
            systemPowerItemBlock(pc(os = "linux", available = everything, deckState = radios(null, null)), HomeCardItemIds.RADIOS),
        )
    }

    @Test
    fun brightnessShowsOnceThePcSaysWhichScreensItCanSet() {
        val brightness = HomeCardItemIds.BRIGHTNESS
        val panel = listOf(PcBacklight(id = "panel", name = "", builtIn = true, brightness = 60u))
        val laptop = pc(os = "windows", available = everything)
        assertTrue(systemPowerItemReady(laptop, brightness, panel))
        assertNull(systemPowerItemBlock(laptop, brightness, panel))
        assertFalse(systemPowerItemReady(laptop, brightness))
        assertNull(systemPowerItemBlock(laptop, brightness))
        assertFalse(systemPowerItemReady(laptop, brightness, emptyList()))
        assertEquals(ItemBlock.NOT_ON_THIS_PC, systemPowerItemBlock(laptop, brightness, emptyList()))
        assertFalse(brightnessOffered(oldLinux))
        assertFalse(systemPowerItemReady(oldLinux, brightness, panel))
        val turnedOff = FeatureStatus.Locked(Upgrade("enableToggle", "pc_actions", 0u))
        val off = pc(
            os = "windows",
            available = emptyList(),
            locked = mapOf("device.pc_actions" to turnedOff, "device.pc_brightness" to turnedOff),
        )
        assertFalse(brightnessOffered(off))
        assertEquals(ItemBlock.TURNED_OFF, systemPowerItemBlock(off, brightness))
    }

    @Test
    fun switchesAndSlidersHaveARowOfTheirOwnBetweenTheTiles() {
        val (radios, brightness) = HomeCardItemIds.RADIOS to HomeCardItemIds.BRIGHTNESS
        val (lock, sleep) = HomeCardItemIds.LOCK to HomeCardItemIds.SLEEP
        assertEquals(emptyList<List<String>>(), systemPowerRows(emptyList()))
        assertEquals(
            listOf(listOf(radios), listOf(brightness), listOf(lock, sleep)),
            systemPowerRows(listOf(radios, brightness, lock, sleep)),
        )
        assertEquals(
            listOf(listOf(lock), listOf(brightness), listOf(sleep), listOf(radios)),
            systemPowerRows(listOf(lock, brightness, sleep, radios)),
        )
    }

    @Test
    fun aPcThatHasntSaidYetBlocksNothingButShowsNothingItNeedsToSay() {
        val unknown = pc(os = "linux", available = emptyList(), deckState = null)
        for (id in spec.choosableItems) assertNull(id, systemPowerItemBlock(unknown, id))
        assertFalse(systemPowerItemReady(unknown, HomeCardItemIds.RESTART))
        assertTrue(systemPowerItemReady(unknown, HomeCardItemIds.RING))
    }

    @Test
    fun theChooserListsBlockedItemsLastUntickedAndScreenOffStartsUnticked() {
        val rows = chooseRows(spec, spec.defaultItems) { systemPowerItemBlock(oldLinux, it) }
        assertEquals(spec.choosableItems.toSet(), rows.map { it.itemId }.toSet())
        val ids = rows.map { it.itemId }
        assertEquals(
            listOf(
                HomeCardItemIds.RADIOS,
                HomeCardItemIds.RECORD,
                HomeCardItemIds.RING,
                HomeCardItemIds.LOCK,
                HomeCardItemIds.SLEEP,
                HomeCardItemIds.SHUTDOWN,
            ),
            ids.take(6),
        )
        assertTrue(rows.take(6).all { it.checked && it.block == null })
        assertEquals(
            listOf(
                HomeCardItemIds.BRIGHTNESS,
                HomeCardItemIds.UNLOCK,
                HomeCardItemIds.HIBERNATE,
                HomeCardItemIds.RESTART,
                HomeCardItemIds.SCREEN_OFF,
            ),
            ids.drop(6),
        )
        assertTrue(rows.drop(6).all { !it.checked && it.block != null && !it.canUp && !it.canDown })
        assertFalse(rows.first().canUp)
        assertFalse(rows[5].canDown)

        // On a PC that can do it all, Screen off is there, unticked, until picked.
        val all = chooseRows(spec, spec.defaultItems) { null }
        val screenOff = all.single { it.itemId == HomeCardItemIds.SCREEN_OFF }
        assertFalse(screenOff.checked)
        assertNull(screenOff.block)
        assertEquals(HomeCardItemIds.SCREEN_OFF, all.last().itemId)
    }

    @Test
    fun theLastItemTheCardShowsCantBeUnticked() {
        val rows = chooseRows(spec, listOf(HomeCardItemIds.RESTART, HomeCardItemIds.LOCK)) { systemPowerItemBlock(oldLinux, it) }
        val lock = rows.single { it.itemId == HomeCardItemIds.LOCK }
        assertTrue(lock.checked)
        assertTrue(lock.lastOne)
        assertFalse(rows.single { it.itemId == HomeCardItemIds.RESTART }.checked)
    }

    @Test
    fun movingSkipsItemsThePcCantDoAndLeavesThemInPlace() {
        val order = listOf(HomeCardItemIds.RING, HomeCardItemIds.RESTART, HomeCardItemIds.LOCK, HomeCardItemIds.SHUTDOWN)
        val shown = setOf(HomeCardItemIds.RING, HomeCardItemIds.LOCK, HomeCardItemIds.SHUTDOWN)
        assertEquals(
            listOf(HomeCardItemIds.LOCK, HomeCardItemIds.RESTART, HomeCardItemIds.RING, HomeCardItemIds.SHUTDOWN),
            moveAmongShown(order, HomeCardItemIds.LOCK, up = true, shown),
        )
        assertEquals(
            listOf(HomeCardItemIds.RING, HomeCardItemIds.RESTART, HomeCardItemIds.SHUTDOWN, HomeCardItemIds.LOCK),
            moveAmongShown(order, HomeCardItemIds.LOCK, up = false, shown),
        )
        // Already first or last, or not shown: nothing moves.
        assertEquals(order, moveAmongShown(order, HomeCardItemIds.RING, up = true, shown))
        assertEquals(order, moveAmongShown(order, HomeCardItemIds.SHUTDOWN, up = false, shown))
        assertEquals(order, moveAmongShown(order, HomeCardItemIds.RESTART, up = true, shown))
    }

    @Test
    fun screenOffIsKeptWhenSavedAndDroppedNowhere() {
        val layout = HomeLayoutRules.defaultLayout(HomeDeviceKind.PC)
        val withScreenOff = HomeLayoutRules.setItems(
            layout,
            HomeCardIds.SYSTEM_POWER,
            listOf(HomeCardItemIds.SCREEN_OFF, HomeCardItemIds.LOCK),
        )
        val entry = withScreenOff.cards.single { it.id == HomeCardIds.SYSTEM_POWER }
        assertEquals(listOf(HomeCardItemIds.SCREEN_OFF, HomeCardItemIds.LOCK), entry.items)
        val (reloaded, _) = HomeLayoutRules.normalizeLoaded(withScreenOff, HomeDeviceKind.PC)
        assertEquals(entry.items, reloaded.cards.single { it.id == HomeCardIds.SYSTEM_POWER }.items)
        // Off by default.
        val defaults = layout.cards.single { it.id == HomeCardIds.SYSTEM_POWER }.items.orEmpty()
        assertFalse(HomeCardItemIds.SCREEN_OFF in defaults)
    }
}
