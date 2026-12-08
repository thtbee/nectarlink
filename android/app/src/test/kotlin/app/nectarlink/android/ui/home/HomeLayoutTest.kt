// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Unit tests for Android's customizable Home layout model, pure rules, serialization,
 * legacy migration, per-device repository, and 50-step undo/redo history (spec section 7).
 */
class HomeLayoutTest {

    private class InMemoryStore : HomeKeyValueStore {
        val strings = linkedMapOf<String, String>()
        val sets = linkedMapOf<String, Set<String>>()

        override fun getString(key: String): String? = strings[key]
        override fun getStringSet(key: String): Set<String> = sets[key].orEmpty()
        override fun allKeys(): Set<String> = strings.keys + sets.keys
        override fun edit(block: HomeKeyValueEditor.() -> Unit) {
            object : HomeKeyValueEditor {
                override fun putString(key: String, value: String) {
                    strings[key] = value
                }
                override fun putStringSet(key: String, values: Set<String>) {
                    sets[key] = values.toSet()
                }
                override fun remove(key: String) {
                    strings.remove(key)
                    sets.remove(key)
                }
            }.block()
        }
    }

    @Test
    fun androidDefaultMatchesExpectedSectionOrderAndDefaults() {
        val pc = HomeLayoutRules.defaultLayout(HomeDeviceKind.PC)
        assertEquals(
            listOf(
                HomeCardIds.PC,
                HomeCardIds.CONTROL,
                HomeCardIds.NOW_PLAYING,
                HomeCardIds.SEND_QUEUE,
                HomeCardIds.TRANSFERS,
                HomeCardIds.SEND,
                HomeCardIds.SOUND,
                HomeCardIds.SYSTEM_POWER,
                HomeCardIds.LOCAL_SEND,
                HomeCardIds.CLIPBOARD,
                HomeCardIds.TIMELINE,
            ),
            pc.cards.map { it.id },
        )
        val np = pc.cards.first { it.id == HomeCardIds.NOW_PLAYING }
        assertTrue(np.autoHide)
        assertFalse(np.hidden)
        assertFalse(HomeLayoutRules.specFor(HomeDeviceKind.PC, HomeCardIds.PC)!!.hideable)

        val peer = HomeLayoutRules.defaultLayout(HomeDeviceKind.PEER)
        assertEquals(
            listOf(
                HomeCardIds.PEER,
                HomeCardIds.NOW_PLAYING,
                HomeCardIds.SEND_QUEUE,
                HomeCardIds.TRANSFERS,
                HomeCardIds.LOCAL_SEND,
                HomeCardIds.CLIPBOARD,
                HomeCardIds.TIMELINE,
            ),
            peer.cards.map { it.id },
        )
        assertFalse(HomeLayoutRules.specFor(HomeDeviceKind.PEER, HomeCardIds.PEER)!!.hideable)
        for (kind in HomeDeviceKind.entries) {
            for (id in HomeCardIds.LIVE) {
                val spec = HomeLayoutRules.specFor(kind, id)!!
                assertFalse("$id can't be hidden", spec.hideable)
                assertEquals(listOf(CardSize.S, CardSize.M), spec.sizes)
                assertEquals(CardSize.M, spec.defaultSize)
            }
        }
    }

    @Test
    fun normalizeKeepsLeadingWideOnTopAndMovesMidListWideToBottom() {
        val cards = listOf(
            HomeCardEntry(HomeCardIds.PC, lane = 0, wide = true),
            HomeCardEntry(HomeCardIds.CONTROL, lane = 0, wide = false),
            HomeCardEntry(HomeCardIds.NOW_PLAYING, lane = 1, wide = true),
            HomeCardEntry(HomeCardIds.SEND, lane = 0, wide = false),
            HomeCardEntry(HomeCardIds.TIMELINE, lane = 1, wide = true),
        )
        val normalized = HomeLayoutRules.normalize(cards)
        assertEquals(
            listOf(HomeCardIds.PC, HomeCardIds.CONTROL, HomeCardIds.SEND, HomeCardIds.NOW_PLAYING, HomeCardIds.TIMELINE),
            normalized.map { it.id },
        )

        // A hidden lane card before a wide card must not push the wide card down.
        val withLeadingHidden = listOf(
            HomeCardEntry(HomeCardIds.SOUND, lane = 0, hidden = true),
            HomeCardEntry(HomeCardIds.PC, lane = 0, wide = true),
            HomeCardEntry(HomeCardIds.CONTROL, lane = 0, wide = false),
        )
        val normalizedHidden = HomeLayoutRules.normalize(withLeadingHidden)
        val bands = HomeLayoutRules.layoutBands(HomeLayout(cards = normalizedHidden), visibleLanes = 2)
        assertEquals(listOf(HomeCardIds.PC), bands.topWide.map { it.id })
        assertEquals(listOf(HomeCardIds.CONTROL), bands.lanes[0].map { it.id })
        assertTrue(bands.bottomWide.isEmpty())
    }

    @Test
    fun laneCountAndLaneMergeFoldLane2IntoLane1AndWideningRestoresIt() {
        assertEquals(1, HomeLayoutRules.lanesForWidthDp(360, 3))
        assertEquals(1, HomeLayoutRules.lanesForWidthDp(599, 3))
        assertEquals(2, HomeLayoutRules.lanesForWidthDp(600, 3))
        assertEquals(2, HomeLayoutRules.lanesForWidthDp(839, 3))
        assertEquals(3, HomeLayoutRules.lanesForWidthDp(840, 3))
        assertEquals(2, HomeLayoutRules.lanesForWidthDp(1000, 2))
        assertEquals(1, HomeLayoutRules.lanesForWidthDp(1000, 1))

        val layout = HomeLayout(
            columns = 3,
            cards = listOf(
                HomeCardEntry(HomeCardIds.PC, lane = 0),
                HomeCardEntry(HomeCardIds.CONTROL, lane = 1),
                HomeCardEntry(HomeCardIds.SOUND, lane = 2),
                HomeCardEntry(HomeCardIds.SEND, lane = 1),
                HomeCardEntry(HomeCardIds.TIMELINE, lane = 2),
            ),
        )
        // Shown in 2 lanes: lane 2 folds into lane 1 while keeping list order.
        val twoLanes = HomeLayoutRules.layoutBands(layout, visibleLanes = 2)
        assertEquals(listOf(HomeCardIds.PC), twoLanes.lanes[0].map { it.id })
        assertEquals(
            listOf(HomeCardIds.CONTROL, HomeCardIds.SOUND, HomeCardIds.SEND, HomeCardIds.TIMELINE),
            twoLanes.lanes[1].map { it.id },
        )
        // Saved lanes were never mutated, so widening to 3 restores lane 2.
        val threeLanes = HomeLayoutRules.layoutBands(layout, visibleLanes = 3)
        assertEquals(listOf(HomeCardIds.PC), threeLanes.lanes[0].map { it.id })
        assertEquals(listOf(HomeCardIds.CONTROL, HomeCardIds.SEND), threeLanes.lanes[1].map { it.id })
        assertEquals(listOf(HomeCardIds.SOUND, HomeCardIds.TIMELINE), threeLanes.lanes[2].map { it.id })
    }

    @Test
    fun applyMoveHandlesWithinLaneAcrossLanesEmptyLaneAndWideBandProtection() {
        val base = HomeLayout(
            columns = 3,
            cards = listOf(
                HomeCardEntry(HomeCardIds.PC, lane = 0, wide = true),
                HomeCardEntry(HomeCardIds.CONTROL, lane = 0),
                HomeCardEntry(HomeCardIds.SEND, lane = 0),
                HomeCardEntry(HomeCardIds.SOUND, lane = 1),
                HomeCardEntry(HomeCardIds.TIMELINE, lane = 0, wide = true),
            ),
        )

        // Move SEND up before CONTROL (still after top wide PC): allowed.
        val movedUp = HomeLayoutRules.applyMove(base, HomeCardIds.SEND, targetIndex = 1)
        assertEquals(
            listOf(HomeCardIds.PC, HomeCardIds.SEND, HomeCardIds.CONTROL, HomeCardIds.SOUND, HomeCardIds.TIMELINE),
            movedUp.cards.map { it.id },
        )

        // Move SEND into empty lane 2: allowed.
        val intoEmptyLane = HomeLayoutRules.applyMove(base, HomeCardIds.SEND, targetIndex = 2, targetLane = 2)
        assertEquals(2, intoEmptyLane.cards.first { it.id == HomeCardIds.SEND }.lane)

        // Move SEND to index 0 (before top wide PC): would push PC into bottom band -> REJECTED.
        val rejected = HomeLayoutRules.applyMove(base, HomeCardIds.SEND, targetIndex = 0)
        assertEquals(base, rejected)

        // Move top wide PC itself to the bottom band (index 4): allowed because only the moved card changes band.
        val pcToBottom = HomeLayoutRules.applyMove(base, HomeCardIds.PC, targetIndex = 4)
        val pcBands = HomeLayoutRules.layoutBands(pcToBottom, visibleLanes = 2)
        assertTrue(pcBands.topWide.isEmpty())
        assertEquals(listOf(HomeCardIds.TIMELINE, HomeCardIds.PC), pcBands.bottomWide.map { it.id })

        // Move bottom wide TIMELINE to top band (index 0): allowed.
        val tlToTop = HomeLayoutRules.applyMove(base, HomeCardIds.TIMELINE, targetIndex = 0)
        val tlBands = HomeLayoutRules.layoutBands(tlToTop, visibleLanes = 2)
        assertEquals(listOf(HomeCardIds.TIMELINE, HomeCardIds.PC), tlBands.topWide.map { it.id })
        assertTrue(tlBands.bottomWide.isEmpty())
    }

    @Test
    fun moveStepSkipsHiddenAndAutoHiddenCards() {
        val layout = HomeLayout(
            columns = 1,
            cards = listOf(
                HomeCardEntry(HomeCardIds.PC, lane = 0),
                HomeCardEntry(HomeCardIds.NOW_PLAYING, lane = 0, autoHide = true),
                HomeCardEntry(HomeCardIds.CONTROL, lane = 0, hidden = true),
                HomeCardEntry(HomeCardIds.SEND, lane = 0),
            ),
        )
        val autoHidden = setOf(HomeCardIds.NOW_PLAYING)
        // Moving SEND up by 1 visibly places it above PC, skipping hidden CONTROL and auto-hidden NOW_PLAYING.
        val moved = HomeLayoutRules.moveStep(layout, HomeCardIds.SEND, delta = -1, visibleLanes = 1, autoHiddenIds = autoHidden)
        assertEquals(
            listOf(HomeCardIds.SEND, HomeCardIds.PC),
            HomeLayoutRules.visibleReadingOrder(moved, autoHiddenIds = autoHidden).map { it.id },
        )
        assertFalse(HomeLayoutRules.canMoveStep(moved, HomeCardIds.SEND, delta = -1, visibleLanes = 1, autoHiddenIds = autoHidden))
        assertTrue(HomeLayoutRules.canMoveStep(moved, HomeCardIds.SEND, delta = +1, visibleLanes = 1, autoHiddenIds = autoHidden))
    }

    @Test
    fun nearestSlotIsDeterministicAndBreaksTiesBySmallestListChange() {
        val layout = HomeLayout(
            columns = 2,
            cards = listOf(
                HomeCardEntry(HomeCardIds.PC, lane = 0),
                HomeCardEntry(HomeCardIds.CONTROL, lane = 0),
                HomeCardEntry(HomeCardIds.SEND, lane = 1),
                HomeCardEntry(HomeCardIds.SOUND, lane = 1),
            ),
        )
        val heights = mapOf(
            HomeCardIds.PC to 100f,
            HomeCardIds.CONTROL to 100f,
            HomeCardIds.SEND to 100f,
            HomeCardIds.SOUND to 100f,
        )
        val laneWidth = 300f
        val gap = 16f

        // Dragging CONTROL over its own slot keeps index 1, lane 0 (zero penalty beats any move).
        val stay = HomeLayoutRules.nearestSlot(
            layout = layout,
            draggedCardId = HomeCardIds.CONTROL,
            pointerCenterX = 150f,
            pointerCenterY = 166f,
            visibleLanes = 2,
            laneWidth = laneWidth,
            gap = gap,
            cardHeights = heights,
        )
        assertNotNull(stay)
        assertEquals(1, stay!!.listIndex)
        assertEquals(0, stay.lane)

        // Dragging CONTROL to top of lane 1 (center x=466, y=50) lands in lane 1 at top.
        val toLane1Top = HomeLayoutRules.nearestSlot(
            layout = layout,
            draggedCardId = HomeCardIds.CONTROL,
            pointerCenterX = 466f,
            pointerCenterY = 50f,
            visibleLanes = 2,
            laneWidth = laneWidth,
            gap = gap,
            cardHeights = heights,
        )
        assertNotNull(toLane1Top)
        assertEquals(1, toLane1Top!!.lane)
        assertTrue(toLane1Top.listIndex <= 2)

        // Wide card only offers top and bottom bands.
        val wideLayout = HomeLayout(
            columns = 2,
            cards = listOf(
                HomeCardEntry(HomeCardIds.PC, lane = 0, wide = true),
                HomeCardEntry(HomeCardIds.CONTROL, lane = 0),
                HomeCardEntry(HomeCardIds.SEND, lane = 1),
            ),
        )
        val wideToBottom = HomeLayoutRules.nearestSlot(
            layout = wideLayout,
            draggedCardId = HomeCardIds.PC,
            pointerCenterX = 308f,
            pointerCenterY = 250f,
            visibleLanes = 2,
            laneWidth = laneWidth,
            gap = gap,
            cardHeights = heights,
        )
        assertNotNull(wideToBottom)
        assertEquals(CardBand.BOTTOM_WIDE, wideToBottom!!.band)
    }

    @Test
    fun hiddenCardsTakeNoSpaceKeepSettingsAndShowCardAppendsToShortestLane() {
        var layout = HomeLayoutRules.defaultLayout(HomeDeviceKind.PC)
        layout = HomeLayoutRules.applySize(layout, HomeCardIds.CONTROL, CardSize.S, HomeDeviceKind.PC)
        layout = HomeLayoutRules.setItems(layout, HomeCardIds.CONTROL, listOf(HomeCardItemIds.REMOTE, HomeCardItemIds.DECK), HomeDeviceKind.PC)

        val hidden = HomeLayoutRules.hideCard(layout, HomeCardIds.CONTROL, HomeDeviceKind.PC)
        val storedHidden = hidden.cards.first { it.id == HomeCardIds.CONTROL }
        assertTrue(storedHidden.hidden)
        assertEquals(CardSize.S, storedHidden.size)
        assertEquals(listOf(HomeCardItemIds.REMOTE, HomeCardItemIds.DECK), storedHidden.items)
        assertFalse(HomeLayoutRules.visibleReadingOrder(hidden).any { it.id == HomeCardIds.CONTROL })

        // PC card cannot be hidden.
        val tryHidePc = HomeLayoutRules.hideCard(hidden, HomeCardIds.PC, HomeDeviceKind.PC)
        assertFalse(tryHidePc.cards.first { it.id == HomeCardIds.PC }.hidden)

        // Make lane 0 longer than lane 1, then showCard CONTROL -> lands at end of lane 1 with kept settings.
        val uneven = HomeLayout(
            columns = 2,
            cards = listOf(
                HomeCardEntry(HomeCardIds.PC, lane = 0),
                HomeCardEntry(HomeCardIds.CONTROL, lane = 0, size = CardSize.S, hidden = true, items = listOf(HomeCardItemIds.REMOTE)),
                HomeCardEntry(HomeCardIds.SEND, lane = 0),
                HomeCardEntry(HomeCardIds.CLIPBOARD, lane = 0),
                HomeCardEntry(HomeCardIds.SOUND, lane = 1),
            ),
        )
        val reAdded = HomeLayoutRules.showCard(uneven, HomeCardIds.CONTROL, HomeDeviceKind.PC, visibleLanes = 2)
        val restored = reAdded.cards.first { it.id == HomeCardIds.CONTROL }
        assertFalse(restored.hidden)
        assertEquals(1, restored.lane)
        assertEquals(CardSize.S, restored.size)
        assertEquals(listOf(HomeCardItemIds.REMOTE), restored.items)
        assertEquals(HomeCardIds.CONTROL, reAdded.cards.last().id)

        // Empty Home when every hideable card is hidden.
        var empty = HomeLayoutRules.defaultLayout(HomeDeviceKind.PC)
        for (spec in HomeLayoutRules.catalogueFor(HomeDeviceKind.PC)) {
            empty = HomeLayoutRules.hideCard(empty, spec.id, HomeDeviceKind.PC)
        }
        assertTrue(HomeLayoutRules.isEmptyHome(empty, HomeDeviceKind.PC))
        // The live cards stay, taking no space while there's nothing in them.
        assertEquals(
            listOf(HomeCardIds.PC, HomeCardIds.SEND_QUEUE, HomeCardIds.TRANSFERS),
            HomeLayoutRules.visibleReadingOrder(empty).map { it.id },
        )
        assertEquals(
            listOf(HomeCardIds.PC),
            HomeLayoutRules.visibleReadingOrder(empty, autoHiddenIds = HomeCardIds.LIVE.toSet()).map { it.id },
        )
    }

    @Test
    fun normalizeLoadedDropsUnknownAndDuplicatesInsertsNewIdsClampsSizesAndSanitizesFields() {
        val raw = HomeLayout(
            v = 1,
            columns = 99,
            cards = listOf(
                HomeCardEntry("ghostCard", lane = 0, size = CardSize.L),
                HomeCardEntry(HomeCardIds.PC, lane = -2, size = CardSize.M, hidden = true),
                HomeCardEntry(HomeCardIds.PC, lane = 1, size = CardSize.S), // duplicate -> ignored
                HomeCardEntry(HomeCardIds.CONTROL, lane = 5, size = CardSize.L, items = listOf("nope")), // L clamps to M; bad items -> default
                HomeCardEntry(HomeCardIds.SOUND, lane = 1, size = CardSize.L, wide = true), // wide not allowed; L clamps to M
                // Intentionally omit NOW_PLAYING, SEND, SYSTEM_POWER, LOCAL_SEND, CLIPBOARD, TIMELINE
            ),
        )
        val (loaded, newIds) = HomeLayoutRules.normalizeLoaded(raw, HomeDeviceKind.PC)
        assertEquals(3, loaded.columns)
        assertFalse(loaded.cards.any { it.id == "ghostCard" })
        assertEquals(1, loaded.cards.count { it.id == HomeCardIds.PC })

        val pc = loaded.cards.first { it.id == HomeCardIds.PC }
        assertEquals(0, pc.lane)
        assertFalse(pc.hidden) // PC can never be hidden

        val control = loaded.cards.first { it.id == HomeCardIds.CONTROL }
        assertEquals(2, control.lane)
        assertEquals(CardSize.M, control.size)
        assertEquals(
            HomeLayoutRules.specFor(HomeDeviceKind.PC, HomeCardIds.CONTROL)!!.defaultItems,
            control.items,
        )

        val sound = loaded.cards.first { it.id == HomeCardIds.SOUND }
        assertFalse(sound.wide)
        assertEquals(CardSize.M, sound.size)

        // New ids inserted right after their default predecessor: NOW_PLAYING right after CONTROL,
        // the live cards right after them (under the PC card and its controls), SEND after those.
        assertTrue(HomeCardIds.NOW_PLAYING in newIds)
        assertTrue(HomeCardIds.SEND in newIds)
        assertTrue(newIds.containsAll(HomeCardIds.LIVE))
        val ids = loaded.cards.map { it.id }
        assertEquals(ids.indexOf(HomeCardIds.CONTROL) + 1, ids.indexOf(HomeCardIds.NOW_PLAYING))
        assertEquals(ids.indexOf(HomeCardIds.NOW_PLAYING) + 1, ids.indexOf(HomeCardIds.SEND_QUEUE))
        assertEquals(ids.indexOf(HomeCardIds.SEND_QUEUE) + 1, ids.indexOf(HomeCardIds.TRANSFERS))
        assertEquals(ids.indexOf(HomeCardIds.TRANSFERS) + 1, ids.indexOf(HomeCardIds.SEND))
    }

    @Test
    fun jsonRoundTripOmitsFalseBooleansAndHandlesCorruptInput() {
        val original = HomeLayoutRules.defaultLayout(HomeDeviceKind.PC).let { base ->
            var cur = HomeLayoutRules.applySize(base, HomeCardIds.PC, CardSize.S, HomeDeviceKind.PC)
            cur = HomeLayoutRules.setFolded(cur, HomeCardIds.SOUND, true)
            cur = HomeLayoutRules.hideCard(cur, HomeCardIds.TIMELINE, HomeDeviceKind.PC)
            cur = HomeLayoutRules.setItems(cur, HomeCardIds.CONTROL, listOf(HomeCardItemIds.DECK, HomeCardItemIds.REMOTE), HomeDeviceKind.PC)
            cur
        }
        val json = HomeLayoutRules.toJson(original)
        val parsedObj = JSONObject(json)
        val firstCardObj = parsedObj.getJSONArray("cards").getJSONObject(0)
        assertFalse(firstCardObj.has("wide"))
        assertFalse(firstCardObj.has("hidden"))
        assertFalse(firstCardObj.has("folded"))
        assertFalse(firstCardObj.has("autoHide"))
        assertFalse(firstCardObj.has("items"))

        val reloaded = HomeLayoutRules.fromJson(json, HomeDeviceKind.PC)
        assertFalse(reloaded.corrupt)
        assertTrue(reloaded.newCardIds.isEmpty())
        assertEquals(original, reloaded.layout)

        val corrupt = HomeLayoutRules.fromJson("{not valid json", HomeDeviceKind.PC)
        assertTrue(corrupt.corrupt)
        assertEquals(HomeLayoutRules.defaultLayout(HomeDeviceKind.PC), corrupt.layout)
    }

    @Test
    fun androidLegacyMigrationMapsShowNowPlayingAndHomeFoldsWithoutDeletingOldKeys() {
        val store = InMemoryStore()
        store.sets["folded_sections"] = setOf(HomeFolds.SCREEN, HomeFolds.SYSTEM)
        var legacyNowPlaying = false

        val repo = HomeLayoutRepository(
            store = store,
            readLegacyShowNowPlaying = { legacyNowPlaying },
            readLegacyFoldedSections = { store.getStringSet("folded_sections") },
        )

        val migrated = repo.current("pc-1", HomeDeviceKind.PC)
        assertTrue(migrated.cards.first { it.id == HomeCardIds.NOW_PLAYING }.hidden)
        assertTrue(migrated.cards.first { it.id == HomeCardIds.CONTROL }.folded)
        assertFalse(migrated.cards.first { it.id == HomeCardIds.SEND }.folded)
        assertFalse(migrated.cards.first { it.id == HomeCardIds.SOUND }.folded)
        assertTrue(migrated.cards.first { it.id == HomeCardIds.SYSTEM_POWER }.folded)
        // Old keys remain untouched for downgrade safety.
        assertEquals(setOf(HomeFolds.SCREEN, HomeFolds.SYSTEM), store.getStringSet("folded_sections"))

        // Peer migration maps show_now_playing too without crashing on PC-only folds.
        val peerMigrated = repo.current("tab-1", HomeDeviceKind.PEER)
        assertTrue(peerMigrated.cards.first { it.id == HomeCardIds.NOW_PLAYING }.hidden)
        legacyNowPlaying = true
        assertNotNull(peerMigrated)
    }

    @Test
    fun repositoryHandlesPerDeviceOverridesUseForAllCorruptBackupResetAllAndSettingsSync() {
        val store = InMemoryStore()
        val repo = HomeLayoutRepository(
            store = store,
            readLegacyShowNowPlaying = { true },
            readLegacyFoldedSections = { emptySet() },
        )

        // Corrupt entry falls back and saves bad text once.
        store.strings[HomeLayoutRepository.deviceKey("pc-bad")] = "{{corrupt-1"
        val recovered = repo.current("pc-bad", HomeDeviceKind.PC)
        assertEquals(HomeLayoutRules.defaultLayout(HomeDeviceKind.PC), recovered)
        assertEquals("{{corrupt-1", store.getString(HomeLayoutRepository.corruptKey("pc-bad")))
        // A second corrupt load does not overwrite the first backup.
        store.strings[HomeLayoutRepository.deviceKey("pc-bad")] = "{{corrupt-2"
        repo.removeDevice("pc-bad")
        assertNull(store.getString(HomeLayoutRepository.deviceKey("pc-bad")))

        // Per-device edit writes only that device's key.
        val f1 = repo.flow("pc-1", HomeDeviceKind.PC)
        val f2 = repo.flow("pc-2", HomeDeviceKind.PC)
        val customPc1 = HomeLayoutRules.hideCard(f1.value, HomeCardIds.TIMELINE, HomeDeviceKind.PC)
        repo.save("pc-1", HomeDeviceKind.PC, customPc1)
        assertTrue(f1.value.cards.first { it.id == HomeCardIds.TIMELINE }.hidden)
        assertFalse(f2.value.cards.first { it.id == HomeCardIds.TIMELINE }.hidden)

        // Use for all PCs propagates to pc-2 and clears per-device keys; Undo restores both.
        val useAllSnap = repo.useForAll(customPc1, HomeDeviceKind.PC, listOf("pc-1", "pc-2"))
        assertTrue(f2.value.cards.first { it.id == HomeCardIds.TIMELINE }.hidden)
        assertNull(store.getString(HomeLayoutRepository.deviceKey("pc-1")))
        assertNull(store.getString(HomeLayoutRepository.deviceKey("pc-2")))
        assertNotNull(store.getString(HomeLayoutRepository.defaultKey(HomeDeviceKind.PC)))
        repo.restore(useAllSnap, listOf("pc-1" to HomeDeviceKind.PC, "pc-2" to HomeDeviceKind.PC))
        assertTrue(f1.value.cards.first { it.id == HomeCardIds.TIMELINE }.hidden)
        assertFalse(f2.value.cards.first { it.id == HomeCardIds.TIMELINE }.hidden)

        // Reset keeps columns choice.
        val threeCol = f1.value.copy(columns = 3)
        repo.save("pc-1", HomeDeviceKind.PC, threeCol)
        repo.reset("pc-1", HomeDeviceKind.PC)
        assertEquals(3, f1.value.columns)
        assertFalse(f1.value.cards.first { it.id == HomeCardIds.TIMELINE }.hidden)

        // Settings "Show Now playing on Home" toggles hidden across defaults and overrides.
        repo.setNowPlayingHidden(true, listOf("pc-1" to HomeDeviceKind.PC, "pc-2" to HomeDeviceKind.PC))
        assertTrue(f1.value.cards.first { it.id == HomeCardIds.NOW_PLAYING }.hidden)
        assertTrue(f2.value.cards.first { it.id == HomeCardIds.NOW_PLAYING }.hidden)
        assertFalse(repo.isNowPlayingShown())

        // Reset all restores clean defaults and snapshot Undo brings previous state back.
        val resetSnap = repo.resetAll(listOf("pc-1" to HomeDeviceKind.PC, "pc-2" to HomeDeviceKind.PC))
        assertFalse(f1.value.cards.first { it.id == HomeCardIds.NOW_PLAYING }.hidden)
        assertTrue(repo.isNowPlayingShown())
        repo.restore(resetSnap, listOf("pc-1" to HomeDeviceKind.PC, "pc-2" to HomeDeviceKind.PC))
        assertTrue(f1.value.cards.first { it.id == HomeCardIds.NOW_PLAYING }.hidden)
    }

    @Test
    fun editHistorySupportsFiftyStepUndoRedoAndSessionDiff() {
        val start = HomeLayoutRules.defaultLayout(HomeDeviceKind.PC)
        var history = HomeEditHistory(sessionStart = start)
        assertFalse(history.canUndo)
        assertFalse(history.canRedo)
        assertFalse(history.hasChanges)

        // Push 55 distinct changes; stack caps at 50.
        for (i in 1..55) {
            val toggled = HomeLayoutRules.setFolded(history.current, HomeCardIds.SOUND, i % 2 == 1)
                .copy(columns = (i % 3) + 1)
            history = history.record(toggled)
        }
        assertEquals(HomeEditHistory.MAX_STEPS, history.undoStack.size)
        assertTrue(history.canUndo)
        assertFalse(history.canRedo)
        assertTrue(history.hasChanges)

        val beforeUndo = history.current
        history = history.undo()
        assertTrue(history.canRedo)
        history = history.redo()
        assertEquals(beforeUndo, history.current)

        // Recording a new edit clears the redo stack.
        history = history.undo()
        assertTrue(history.canRedo)
        history = history.record(HomeLayoutRules.hideCard(history.current, HomeCardIds.TIMELINE, HomeDeviceKind.PC))
        assertFalse(history.canRedo)
    }

    @Test
    fun versionOneLayoutInTheOldDefaultOrderGetsControlBeforeNowPlaying() {
        val oldDefault = listOf(
            HomeCardIds.PC,
            HomeCardIds.NOW_PLAYING,
            HomeCardIds.CONTROL,
            HomeCardIds.SEND,
            HomeCardIds.SOUND,
            HomeCardIds.SYSTEM_POWER,
            HomeCardIds.LOCAL_SEND,
            HomeCardIds.CLIPBOARD,
            HomeCardIds.TIMELINE,
        )
        // Saved by 0.1.6 (v 1) without any reordering, but with a size and a fold of its own.
        val json = HomeLayoutRules.toJson(
            HomeLayout(
                v = 1,
                cards = oldDefault.map { id ->
                    when (id) {
                        HomeCardIds.SOUND -> HomeCardEntry(id, lane = 1, folded = true)
                        HomeCardIds.PC -> HomeCardEntry(id, size = CardSize.L)
                        else -> HomeCardEntry(id)
                    }
                },
            ),
        )
        val loaded = HomeLayoutRules.fromJson(json, HomeDeviceKind.PC).layout
        assertEquals(HomeLayoutRules.defaultLayout(HomeDeviceKind.PC).cards.map { it.id }, loaded.cards.map { it.id })
        assertEquals(HomeLayout.CURRENT_VERSION, loaded.v)
        assertEquals(CardSize.L, loaded.cards.first { it.id == HomeCardIds.PC }.size)
        assertTrue(loaded.cards.first { it.id == HomeCardIds.SOUND }.folded)

        // An older save missing a card that came later still counts as untouched.
        val withoutTimeline = HomeLayout(v = 1, cards = oldDefault.dropLast(1).map { HomeCardEntry(it) })
        val (migrated, added) = HomeLayoutRules.normalizeLoaded(withoutTimeline, HomeDeviceKind.PC)
        assertEquals(setOf(HomeCardIds.SEND_QUEUE, HomeCardIds.TRANSFERS, HomeCardIds.TIMELINE), added)
        assertEquals(HomeLayoutRules.defaultLayout(HomeDeviceKind.PC).cards.map { it.id }, migrated.cards.map { it.id })
    }

    @Test
    fun arrangedLayoutsKeepTheirOrder() {
        // Version 1, reordered by its owner: kept as it is.
        val arranged = listOf(
            HomeCardIds.PC,
            HomeCardIds.NOW_PLAYING,
            HomeCardIds.SEND,
            HomeCardIds.CONTROL,
            HomeCardIds.SOUND,
            HomeCardIds.SYSTEM_POWER,
            HomeCardIds.LOCAL_SEND,
            HomeCardIds.CLIPBOARD,
            HomeCardIds.TIMELINE,
        )
        val (v1, _) = HomeLayoutRules.normalizeLoaded(
            HomeLayout(v = 1, cards = arranged.map { HomeCardEntry(it) }),
            HomeDeviceKind.PC,
        )
        assertEquals(arranged, v1.cards.map { it.id }.filterNot { it in HomeCardIds.LIVE })
        // The live cards it didn't have go under the PC card and Now playing right after it.
        assertEquals(
            listOf(HomeCardIds.PC, HomeCardIds.NOW_PLAYING, HomeCardIds.SEND_QUEUE, HomeCardIds.TRANSFERS),
            v1.cards.map { it.id }.take(4),
        )

        // Version 2 with Now playing moved above Control on purpose: kept, and it survives a reload.
        val chosen = HomeLayoutRules.moveStep(
            HomeLayoutRules.defaultLayout(HomeDeviceKind.PC).let {
                HomeLayoutRules.setAutoHide(it, HomeCardIds.NOW_PLAYING, false, HomeDeviceKind.PC)
            },
            HomeCardIds.NOW_PLAYING,
            -1,
            visibleLanes = 1,
        )
        val chosenIds = chosen.cards.map { it.id }
        assertEquals(listOf(HomeCardIds.PC, HomeCardIds.NOW_PLAYING, HomeCardIds.CONTROL), chosenIds.take(3))
        val reloaded = HomeLayoutRules.fromJson(HomeLayoutRules.toJson(chosen), HomeDeviceKind.PC).layout
        assertEquals(chosenIds, reloaded.cards.map { it.id })

        // Tablets and phones (peer layouts) aren't touched.
        val peerOld = HomeLayoutRules.defaultLayout(HomeDeviceKind.PEER).copy(v = 1)
        val (peer, _) = HomeLayoutRules.normalizeLoaded(peerOld, HomeDeviceKind.PEER)
        assertEquals(peerOld.cards.map { it.id }, peer.cards.map { it.id })
    }

    @Test
    fun setupPromptsGoAfterTheDeviceCardAndTheControlsRightAfterIt() {
        val defaultIds = HomeLayoutRules.defaultLayout(HomeDeviceKind.PC).cards.map { it.id }
        // Default with something playing: PC, Control, Now playing, then the prompts.
        assertEquals(3, HomeLayoutRules.leadCardCount(defaultIds))
        // Nothing playing (Now playing hides itself): PC, Control.
        assertEquals(2, HomeLayoutRules.leadCardCount(defaultIds - HomeCardIds.NOW_PLAYING))
        // Arranged with the PC card further down: the prompts still sit under it.
        assertEquals(
            3,
            HomeLayoutRules.leadCardCount(
                listOf(HomeCardIds.SEND, HomeCardIds.SOUND, HomeCardIds.PC, HomeCardIds.TIMELINE, HomeCardIds.CONTROL),
            ),
        )
        // Only the PC card left.
        assertEquals(1, HomeLayoutRules.leadCardCount(listOf(HomeCardIds.PC)))
        // A phone or tablet's card works the same way.
        assertEquals(
            2,
            HomeLayoutRules.leadCardCount(listOf(HomeCardIds.PEER, HomeCardIds.NOW_PLAYING, HomeCardIds.LOCAL_SEND)),
        )
        // No device card: prompts first.
        assertEquals(0, HomeLayoutRules.leadCardCount(listOf(HomeCardIds.CONTROL, HomeCardIds.SEND)))
        assertEquals(0, HomeLayoutRules.leadCardCount(emptyList()))
    }

    @Test
    fun aHomeSavedBeforeTheLiveCardsGetsThemWhereTheQueueAndTransfersShowedAndKeepsTheRest() {
        // Saved by an earlier build, arranged: Send moved up, Timeline hidden, Sound small.
        val saved = listOf(
            HomeCardEntry(HomeCardIds.PC, size = CardSize.L),
            HomeCardEntry(HomeCardIds.CONTROL, items = HomeLayoutRules.specFor(HomeDeviceKind.PC, HomeCardIds.CONTROL)!!.defaultItems),
            HomeCardEntry(HomeCardIds.SEND, items = listOf(HomeCardItemIds.SEND_FILES, HomeCardItemIds.CHAT)),
            HomeCardEntry(HomeCardIds.NOW_PLAYING, lane = 1, autoHide = true),
            HomeCardEntry(HomeCardIds.SOUND, lane = 1, size = CardSize.S, folded = true),
            HomeCardEntry(HomeCardIds.SYSTEM_POWER, lane = 1, items = HomeLayoutRules.specFor(HomeDeviceKind.PC, HomeCardIds.SYSTEM_POWER)!!.defaultItems),
            HomeCardEntry(HomeCardIds.LOCAL_SEND, lane = 1),
            HomeCardEntry(HomeCardIds.CLIPBOARD),
            HomeCardEntry(HomeCardIds.TIMELINE, lane = 1, hidden = true),
        )
        val json = HomeLayoutRules.toJson(HomeLayout(v = HomeLayout.CURRENT_VERSION, cards = saved))
        val loaded = HomeLayoutRules.fromJson(json, HomeDeviceKind.PC)
        assertFalse(loaded.corrupt)
        assertEquals(HomeCardIds.LIVE.toSet(), loaded.newCardIds)
        // Under the PC card and Control, where the queue and transfers showed.
        assertEquals(
            listOf(HomeCardIds.PC, HomeCardIds.CONTROL, HomeCardIds.SEND_QUEUE, HomeCardIds.TRANSFERS, HomeCardIds.SEND),
            loaded.layout.cards.map { it.id }.take(5),
        )
        // Everything saved is as it was.
        assertEquals(saved, loaded.layout.cards.filterNot { it.id in HomeCardIds.LIVE })
        // And it stays that way once saved again.
        val again = HomeLayoutRules.fromJson(HomeLayoutRules.toJson(loaded.layout), HomeDeviceKind.PC)
        assertTrue(again.newCardIds.isEmpty())
        assertEquals(loaded.layout, again.layout)

        // The PC card moved down: they follow it and the controls right after it.
        val pcLower = HomeLayout(
            cards = listOf(HomeCardIds.SEND, HomeCardIds.SOUND, HomeCardIds.PC, HomeCardIds.TIMELINE).map { HomeCardEntry(it) },
        )
        val (lower, _) = HomeLayoutRules.normalizeLoaded(pcLower, HomeDeviceKind.PC)
        val lowerIds = lower.cards.map { it.id }
        val pcAt = lowerIds.indexOf(HomeCardIds.PC)
        assertEquals(
            listOf(HomeCardIds.PC, HomeCardIds.CONTROL, HomeCardIds.NOW_PLAYING, HomeCardIds.SEND_QUEUE, HomeCardIds.TRANSFERS),
            lowerIds.subList(pcAt, pcAt + 5),
        )

        // A phone or tablet's Home too.
        val peerSaved = HomeLayout(
            cards = listOf(HomeCardIds.PEER, HomeCardIds.TIMELINE, HomeCardIds.NOW_PLAYING).map { HomeCardEntry(it) },
        )
        val (peer, _) = HomeLayoutRules.normalizeLoaded(peerSaved, HomeDeviceKind.PEER)
        assertEquals(
            listOf(HomeCardIds.PEER, HomeCardIds.SEND_QUEUE, HomeCardIds.TRANSFERS),
            peer.cards.map { it.id }.take(3),
        )
    }

    @Test
    fun theLiveCardsMoveAndResizeButAreNeverHidden() {
        val start = HomeLayoutRules.defaultLayout(HomeDeviceKind.PC)
        // Edit Home shows them (no auto-hidden cards), so they move like the rest.
        val down = HomeLayoutRules.moveStep(start, HomeCardIds.TRANSFERS, +1, visibleLanes = 1)
        val downIds = down.cards.map { it.id }
        assertEquals(downIds.indexOf(HomeCardIds.SEND) + 1, downIds.indexOf(HomeCardIds.TRANSFERS))
        val up = HomeLayoutRules.moveStep(start, HomeCardIds.SEND_QUEUE, -1, visibleLanes = 1)
        assertEquals(
            listOf(HomeCardIds.PC, HomeCardIds.CONTROL, HomeCardIds.SEND_QUEUE, HomeCardIds.NOW_PLAYING),
            up.cards.map { it.id }.take(4),
        )
        val small = HomeLayoutRules.applySize(start, HomeCardIds.TRANSFERS, CardSize.S, HomeDeviceKind.PC)
        assertEquals(CardSize.S, small.cards.first { it.id == HomeCardIds.TRANSFERS }.size)
        // No Large: the nearest size it has.
        val large = HomeLayoutRules.applySize(start, HomeCardIds.SEND_QUEUE, CardSize.L, HomeDeviceKind.PC)
        assertEquals(CardSize.M, large.cards.first { it.id == HomeCardIds.SEND_QUEUE }.size)
        for (id in HomeCardIds.LIVE) {
            assertFalse(HomeLayoutRules.hideCard(start, id, HomeDeviceKind.PC).cards.first { it.id == id }.hidden)
        }
        // Saved as hidden (by hand, say), they still come back.
        val forced = start.copy(cards = start.cards.map { if (it.id == HomeCardIds.TRANSFERS) it.copy(hidden = true) else it })
        val (loaded, _) = HomeLayoutRules.normalizeLoaded(forced, HomeDeviceKind.PC)
        assertFalse(loaded.cards.first { it.id == HomeCardIds.TRANSFERS }.hidden)
        // Small shows the latest few; Medium all of them.
        assertEquals(HomeLayoutRules.LIVE_SMALL_ROWS, HomeLayoutRules.liveRowLimit(CardSize.S))
        assertNull(HomeLayoutRules.liveRowLimit(CardSize.M))
    }

    @Test
    fun theLiveCardsTakeNoSpaceWhileThereIsNothingInThem() {
        assertEquals(HomeCardIds.LIVE.toSet(), idleLiveCardIds(queuedForCard = 0, transfers = 0))
        assertEquals(setOf(HomeCardIds.TRANSFERS), idleLiveCardIds(queuedForCard = 2, transfers = 0))
        assertEquals(setOf(HomeCardIds.SEND_QUEUE), idleLiveCardIds(queuedForCard = 0, transfers = 1))
        assertTrue(idleLiveCardIds(queuedForCard = 1, transfers = 3).isEmpty())
        // Idle, they're out of the reading order; the rest keep theirs.
        val layout = HomeLayoutRules.defaultLayout(HomeDeviceKind.PC)
        val shown = HomeLayoutRules.visibleReadingOrder(layout, autoHiddenIds = idleLiveCardIds(0, 0)).map { it.id }
        assertEquals(layout.cards.map { it.id }.filterNot { it in HomeCardIds.LIVE }, shown)
        assertEquals(3, HomeLayoutRules.leadCardCount(shown))
    }
}
