// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.desk

import app.nectarlink.android.core.Device
import app.nectarlink.core.DeckState
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Feature
import app.nectarlink.core.FeatureStatus
import app.nectarlink.core.Link
import kotlin.math.abs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Desk clock's rules (#1219): the burn-in drift, the tray's timing, Night's light sensor and the clock's size. */
class DeskLayoutTest {
    @Test
    fun theDriftStaysWithinItsBoundsAndCoversThemBothWays() {
        val path = (0L until DeskDrift.STEPS).map { DeskDrift.offset(it) }
        for ((x, y) in path) {
            assertTrue("x $x", abs(x) <= DeskDrift.X_DP)
            assertTrue("y $y", abs(y) <= DeskDrift.Y_DP)
        }
        // It uses all its room, so the digits really leave their pixels.
        assertEquals(DeskDrift.X_DP, path.maxOf { it.first })
        assertEquals(-DeskDrift.X_DP, path.minOf { it.first })
        assertEquals(DeskDrift.Y_DP, path.maxOf { it.second })
        assertEquals(-DeskDrift.Y_DP, path.minOf { it.second })
        // And doesn't sit still: no two minutes in a row in the same place.
        for (i in 0 until DeskDrift.STEPS) {
            assertTrue("step $i", path[i] != path[(i + 1) % DeskDrift.STEPS])
        }
    }

    @Test
    fun theDriftRepeatsEverySixteenMinutesFromAnyMinute() {
        val minute = 29_000_000L
        assertEquals(DeskDrift.offset(minute), DeskDrift.offset(minute + DeskDrift.STEPS))
        assertEquals(DeskDrift.offset(0), 0 to 0)
        // A clock before 1970 is odd, but still within bounds.
        val (x, y) = DeskDrift.offset(-5)
        assertTrue(abs(x) <= DeskDrift.X_DP && abs(y) <= DeskDrift.Y_DP)
    }

    @Test
    fun theTrayHidesSixSecondsAfterTheLastTouch() {
        assertEquals(6_000L, DeskTray.remaining(nowMs = 1_000L, lastTouchMs = 1_000L, holding = false))
        assertEquals(2_000L, DeskTray.remaining(nowMs = 5_000L, lastTouchMs = 1_000L, holding = false))
        assertEquals(0L, DeskTray.remaining(nowMs = 7_000L, lastTouchMs = 1_000L, holding = false))
        assertEquals(0L, DeskTray.remaining(nowMs = 60_000L, lastTouchMs = 1_000L, holding = false))
    }

    @Test
    fun theTrayStaysWhileTalkBackReadsIt() {
        assertNull(DeskTray.remaining(nowMs = 60_000L, lastTouchMs = 1_000L, holding = false, hideAfterMs = null))
    }

    @Test
    fun theTrayStaysWhileSomethingIsHeld() {
        assertNull(DeskTray.remaining(nowMs = 60_000L, lastTouchMs = 1_000L, holding = true))
    }

    @Test
    fun nightFollowsTheRoomWithoutFlickeringAtTheEdge() {
        assertFalse(DeskNight.dark(wasDark = false, lux = 40f))
        assertTrue(DeskNight.dark(wasDark = false, lux = 2f))
        // Between the two levels it stays as it was.
        assertFalse(DeskNight.dark(wasDark = false, lux = 10f))
        assertTrue(DeskNight.dark(wasDark = true, lux = 10f))
        assertTrue(DeskNight.dark(wasDark = true, lux = DeskNight.LEAVE_LUX))
        assertFalse(DeskNight.dark(wasDark = true, lux = 30f))
        assertTrue(DeskNight.BRIGHTNESS < DeskNight.BRIGHTNESS_AWAKE)
    }

    private fun size(
        w: Float,
        h: Float,
        face: DeskStyle.Face = DeskStyle.Face.Sans,
        h12: Boolean = false,
        seconds: Boolean = false,
        landscape: Boolean = w > h,
        media: Boolean = false,
        stacked: Boolean = false,
    ) = DeskClockSize.dp(w, h, insetX = 48f, insetY = 64f, face, h12, seconds, landscape, media, stacked)

    @Test
    fun theTimeFitsTheWidthOfSmallAndBigPhones() {
        // A short phone is held to 17% of its height; a tall one fills its width.
        assertEquals(640f * 0.17f, size(360f, 640f), 0.01f)
        assertEquals((412f - 48f - 2 * DeskDrift.X_DP) / 2.45f, size(412f, 915f), 0.01f)
        // Both far bigger than the 84 sp clock before.
        assertTrue(size(360f, 640f) > 100f && size(412f, 915f) > 120f)
        for ((w, h) in listOf(360f to 640f, 412f to 915f)) {
            for (face in DeskStyle.Face.entries) {
                for (extra in listOf(false, true)) {
                    val dp = size(w, h, face, h12 = extra, seconds = extra)
                    val wide = mapOf(DeskStyle.Face.Sans to 2.45f, DeskStyle.Face.Serif to 2.1f, DeskStyle.Face.Mono to 2.85f)
                        .getValue(face) + if (extra) 1.1f else 0f
                    assertTrue("$face $w: ${dp * wide} wider than the room", dp * wide <= w - 48f - 2 * DeskDrift.X_DP + 0.01f)
                }
            }
        }
    }

    @Test
    fun amPmOrSecondsShrinkTheTimeSoItNeverWraps() {
        assertTrue(size(360f, 640f, h12 = true) < size(360f, 640f))
        assertTrue(size(360f, 640f, seconds = true, h12 = true) < size(360f, 640f, h12 = true))
        // Space Mono is the widest, so it's the smallest.
        assertTrue(size(360f, 640f, DeskStyle.Face.Mono) < size(360f, 640f, DeskStyle.Face.Sans))
    }

    @Test
    fun landscapeShrinksTheTimeBesideTheSongAndToTheHeight() {
        val alone = size(640f, 360f, DeskStyle.Face.Mono, h12 = true, seconds = true)
        val beside = size(640f, 360f, DeskStyle.Face.Mono, h12 = true, seconds = true, media = true)
        assertTrue(beside < alone)
        val roomy = size(640f, 360f)
        // Never taller than about 42% of the room.
        assertEquals((360f - 64f) * 0.42f, roomy, 0.01f)
    }

    @Test
    fun stackedDigitsAreBiggerInPortraitOnly() {
        assertTrue(size(360f, 640f, stacked = true) > size(360f, 640f))
        assertEquals(size(640f, 360f), size(640f, 360f, stacked = true), 0.01f)
    }

    @Test
    fun theListLeavesTheTimeBiggest() {
        val list = DeskClockSize.dp(640f, 360f, 48f, 64f, DeskStyle.Face.Mono, true, true, true, false, false, tasks = true)
        val song = size(640f, 360f, DeskStyle.Face.Mono, h12 = true, seconds = true, media = true)
        assertTrue(list < song)
        val stacked = DeskClockSize.dp(412f, 700f, 48f, 64f, DeskStyle.Face.Serif, false, false, false, false, true, tasks = true)
        assertTrue(stacked < size(412f, 700f, DeskStyle.Face.Serif, stacked = true))
        // Upright and wide, the time doesn't change at all.
        assertEquals(
            size(360f, 640f),
            DeskClockSize.dp(360f, 640f, 48f, 64f, DeskStyle.Face.Sans, false, false, false, false, false, tasks = true),
            0.01f,
        )
    }

    @Test
    fun onlyWholeRowsShowAndTheRestAreCounted() {
        fun fit(room: Int, open: Int, done: Int = 0, media: Boolean = false) =
            DeskTaskLayout.fit(room.toFloat(), 48f, open, done, media).let { it.rows to it.more }
        assertEquals(0 to 0, fit(400, open = 0))
        assertEquals(3 to 0, fit(400, open = 3))
        assertEquals(4 to 2, fit(400, open = 6))
        assertEquals(3 to 3, fit(400, open = 6, media = true))
        // Done ones only fill what's left, and aren't missed.
        assertEquals(4 to 0, fit(400, open = 2, done = 9))
        // Too little room: the last row makes way for the count.
        assertEquals(3 to 0, fit(150, open = 3))
        assertEquals(2 to 2, fit(150, open = 4))
        assertEquals(0 to 4, fit(50, open = 4))
        assertEquals(0 to 0, fit(40, open = 4))
        // Large text makes taller rows, never less than a finger.
        assertEquals(48f, DeskTaskLayout.rowHeight(22f), 0.01f)
        assertEquals(76f, DeskTaskLayout.rowHeight(64f), 0.01f)
    }

    @Test
    fun backClosesTheTasksBeforeAnythingElse() {
        assertEquals(DeskPages.BackAction.CloseTasks, DeskPages.backAction(DeskPage.Clock, customizing = false, awake = true, tasks = true))
        assertEquals(DeskPages.BackAction.HideTray, DeskPages.backAction(DeskPage.Clock, customizing = false, awake = true))
    }

    @Test
    fun aDraggedTaskPassesItsNeighborsHalfway() {
        val order = listOf("a", "b", "c")
        val tall = { id: String -> if (id == "b") 100 else 50 }
        assertEquals(order to 40f, TaskDrag.step(order, "a", 40f, tall))
        assertEquals(listOf("b", "a", "c") to -40f, TaskDrag.step(order, "a", 60f, tall))
        assertEquals(listOf("b", "c", "a") to 0f, TaskDrag.step(order, "a", 150f, tall))
        assertEquals(listOf("c", "a", "b") to 0f, TaskDrag.step(order, "c", -150f, tall))
        // Past the end it only stretches, and a row not measured yet doesn't move.
        assertEquals(order to 500f, TaskDrag.step(order, "c", 500f, tall))
        assertEquals(order to 60f, TaskDrag.step(order, "a", 60f) { 0 })
        assertEquals(order to 0f, TaskDrag.step(order, "gone", 60f, tall))
    }

    @Test
    fun theStyleDefaultsAreTheDesignsAndTheThemePicksTheFace() {
        val style = DeskStyle()
        assertEquals(DeskStyle.Layout.Wide, style.layout)
        assertFalse(style.seconds)
        assertTrue(style.battery)
        assertTrue(style.autoNight)
        assertEquals(DeskStyle.Font.Theme, style.font)
        assertEquals(DeskStyle.Face.Sans, style.face(graphite = false))
        assertEquals(DeskStyle.Face.Serif, style.face(graphite = true))
        assertEquals(DeskStyle.Face.Mono, style.copy(font = DeskStyle.Font.Mono).face(graphite = true))
        assertEquals(DeskStyle.AutoReturn.Off, style.autoReturn)
        assertTrue(style.tasks)
        assertEquals(DeskStyle.TasksAtNight.Dim, style.tasksAtNight)
        assertFalse(style.clearTasksDaily)
        assertNull(DeskStyle.AutoReturn.Off.seconds)
        assertEquals(45, DeskStyle.AutoReturn.Seconds45.seconds)
        assertEquals(90, DeskStyle.AutoReturn.Seconds90.seconds)
        assertEquals(180, DeskStyle.AutoReturn.Minutes3.seconds)
    }

    @Test
    fun autoReturnWaitsForConfiguredTimeoutOnNonClockPages() {
        assertEquals(
            45_000L,
            DeskAutoReturn.remaining(nowMs = 10_000L, lastTouchMs = 10_000L, timeoutSeconds = 45, onClock = false, busy = false),
        )
        assertEquals(
            15_000L,
            DeskAutoReturn.remaining(nowMs = 40_000L, lastTouchMs = 10_000L, timeoutSeconds = 45, onClock = false, busy = false),
        )
        assertEquals(
            0L,
            DeskAutoReturn.remaining(nowMs = 60_000L, lastTouchMs = 10_000L, timeoutSeconds = 45, onClock = false, busy = false),
        )
        assertEquals(
            90_000L,
            DeskAutoReturn.remaining(nowMs = 5_000L, lastTouchMs = 5_000L, timeoutSeconds = 90, onClock = false, busy = false),
        )
    }

    @Test
    fun autoReturnPausesWhenOffOnClockOrBusy() {
        assertNull(DeskAutoReturn.remaining(nowMs = 100_000L, lastTouchMs = 1_000L, timeoutSeconds = null, onClock = false, busy = false))
        assertNull(DeskAutoReturn.remaining(nowMs = 100_000L, lastTouchMs = 1_000L, timeoutSeconds = 0, onClock = false, busy = false))
        assertNull(DeskAutoReturn.remaining(nowMs = 100_000L, lastTouchMs = 1_000L, timeoutSeconds = 45, onClock = true, busy = false))
        assertNull(DeskAutoReturn.remaining(nowMs = 100_000L, lastTouchMs = 1_000L, timeoutSeconds = 45, onClock = false, busy = true))
    }

    @Test
    fun autoReturnBusyStaysTrueWhileReturningThroughDeck() {
        assertFalse(
            DeskAutoReturn.isBusy(
                pointerDown = false,
                scrollInProgress = false,
                returningToClock = false,
                pageBusy = false,
                imeVisible = false,
            ),
        )
        assertTrue(
            DeskAutoReturn.isBusy(
                pointerDown = false,
                scrollInProgress = false,
                returningToClock = true,
                pageBusy = false,
                imeVisible = false,
            ),
        )
        assertTrue(
            DeskAutoReturn.isBusy(
                pointerDown = false,
                scrollInProgress = true,
                returningToClock = false,
                pageBusy = false,
                imeVisible = false,
            ),
        )
        assertTrue(
            DeskAutoReturn.isBusy(
                pointerDown = true,
                scrollInProgress = false,
                returningToClock = false,
                pageBusy = false,
                imeVisible = false,
            ),
        )
        assertTrue(
            DeskAutoReturn.isBusy(
                pointerDown = false,
                scrollInProgress = false,
                returningToClock = false,
                pageBusy = true,
                imeVisible = false,
            ),
        )
        assertTrue(
            DeskAutoReturn.isBusy(
                pointerDown = false,
                scrollInProgress = false,
                returningToClock = false,
                pageBusy = false,
                imeVisible = true,
            ),
        )
    }

    @Test
    fun interruptedScrollSettlesToNearestPage() {
        assertFalse(DeskPages.needsSettle(0f))
        assertFalse(DeskPages.needsSettle(0.0005f))
        assertFalse(DeskPages.needsSettle(-0.0005f))
        assertTrue(DeskPages.needsSettle(0.2f))
        assertTrue(DeskPages.needsSettle(-0.35f))

        assertEquals(0, DeskPages.nearestIndex(currentPage = 0, offsetFraction = 0.25f, pageCount = 3))
        assertEquals(1, DeskPages.nearestIndex(currentPage = 1, offsetFraction = -0.3f, pageCount = 3))
        assertEquals(2, DeskPages.nearestIndex(currentPage = 1, offsetFraction = 0.6f, pageCount = 3))
        assertEquals(0, DeskPages.nearestIndex(currentPage = 0, offsetFraction = -0.8f, pageCount = 3))
        assertEquals(2, DeskPages.nearestIndex(currentPage = 2, offsetFraction = 0.8f, pageCount = 3))
        assertEquals(0, DeskPages.nearestIndex(currentPage = 1, offsetFraction = 0.4f, pageCount = 1))
    }

    @Test
    fun swipeLockUsesSettledPageAndNeverTriggersMidDrag() {
        // Settled on Deck while Remote is locked (landscape touchpad-only): dragging toward Remote stays enabled.
        assertFalse(
            DeskPages.swipeLocked(
                settledPage = DeskPage.Deck,
                scrollInProgress = false,
                deckSwipeLock = false,
                remoteSwipeLock = true,
            ),
        )
        // Mid-drag from Remote or Deck stays unlocked until the drag settles.
        assertFalse(
            DeskPages.swipeLocked(
                settledPage = DeskPage.Remote,
                scrollInProgress = true,
                deckSwipeLock = true,
                remoteSwipeLock = true,
            ),
        )
        // Once settled on Remote with touchpad-only, swiping is locked.
        assertTrue(
            DeskPages.swipeLocked(
                settledPage = DeskPage.Remote,
                scrollInProgress = false,
                deckSwipeLock = false,
                remoteSwipeLock = true,
            ),
        )
        // Once settled on Deck while dragging volume, swiping is locked.
        assertTrue(
            DeskPages.swipeLocked(
                settledPage = DeskPage.Deck,
                scrollInProgress = false,
                deckSwipeLock = true,
                remoteSwipeLock = false,
            ),
        )
        // Clock never locks swiping.
        assertFalse(
            DeskPages.swipeLocked(
                settledPage = DeskPage.Clock,
                scrollInProgress = false,
                deckSwipeLock = true,
                remoteSwipeLock = true,
            ),
        )
    }

    @Test
    fun offlineGraceKeepsPagesThroughBriefDisconnectThenShrinks() {
        assertEquals(5_000L, DeskPages.OFFLINE_GRACE_MS)
        assertNull(DeskPages.offlineGraceRemaining(online = true, offlineSinceMs = 1_000L, nowMs = 2_000L))
        assertNull(DeskPages.offlineGraceRemaining(online = false, offlineSinceMs = null, nowMs = 2_000L))
        assertEquals(5_000L, DeskPages.offlineGraceRemaining(online = false, offlineSinceMs = 1_000L, nowMs = 1_000L))
        assertEquals(2_000L, DeskPages.offlineGraceRemaining(online = false, offlineSinceMs = 1_000L, nowMs = 4_000L))
        assertEquals(0L, DeskPages.offlineGraceRemaining(online = false, offlineSinceMs = 1_000L, nowMs = 6_000L))
        assertEquals(0L, DeskPages.offlineGraceRemaining(online = false, offlineSinceMs = 1_000L, nowMs = 20_000L))
    }

    @Test
    fun deskPagesMapOnlineAndOfflineDevicesAndBackActions() {
        val online = DeskPages.forDevice(online = true)
        assertEquals(listOf(DeskPage.Clock, DeskPage.Deck, DeskPage.Remote), online)
        assertEquals(0, DeskPages.indexOf(online, DeskPage.Clock))
        assertEquals(1, DeskPages.indexOf(online, DeskPage.Deck))
        assertEquals(2, DeskPages.indexOf(online, DeskPage.Remote))
        assertEquals(DeskPage.Remote, DeskPages.at(online, 2))
        assertEquals(DeskPage.Clock, DeskPages.at(online, 99))

        val offline = DeskPages.forDevice(online = false)
        assertEquals(listOf(DeskPage.Clock), offline)
        assertEquals(0, DeskPages.indexOf(offline, DeskPage.Remote))
        assertEquals(DeskPage.Clock, DeskPages.at(offline, 1))

        assertEquals(DeskPages.BackAction.ReturnToClock, DeskPages.backAction(DeskPage.Deck, customizing = false, awake = false))
        assertEquals(DeskPages.BackAction.ReturnToClock, DeskPages.backAction(DeskPage.Remote, customizing = true, awake = true))
        assertEquals(DeskPages.BackAction.CloseCustomize, DeskPages.backAction(DeskPage.Clock, customizing = true, awake = true))
        assertEquals(DeskPages.BackAction.HideTray, DeskPages.backAction(DeskPage.Clock, customizing = false, awake = true))
        assertEquals(DeskPages.BackAction.ExitDesk, DeskPages.backAction(DeskPage.Clock, customizing = false, awake = false))
    }

    private fun testPc(
        online: Boolean = true,
        locked: Boolean? = false,
        features: List<String> = listOf(DeskLock.PC_ACTIONS, DeskLock.UNLOCK_FROM_PHONE),
        unlockEnabled: Boolean = true,
    ) = Device(
        id = "pc",
        name = "Desk",
        kind = DeviceKind.DESKTOP,
        os = "windows",
        model = null,
        pairedAt = 0L,
        link = if (online) Link.Online(relayed = false, usb = false, rttMs = 4u) else Link.Offline(null),
        features = features.map { Feature(it, FeatureStatus.Available) },
        deckState = locked?.let {
            DeckState(
                playing = false,
                volume = 50u,
                muted = false,
                micMuted = null,
                outputDevices = emptyList(),
                togglesOn = emptyList(),
                wifi = null,
                bluetooth = null,
                locked = it,
            )
        },
        unlockEnabled = unlockEnabled,
    )

    @Test
    fun lockActionFollowsConnectionLockStateAndCapabilities() {
        // Offline PC: always hidden.
        assertEquals(DeskLockAction.Hidden, DeskLock.action(testPc(online = false, locked = false)))
        assertEquals(DeskLockAction.Hidden, DeskLock.action(testPc(online = false, locked = true)))

        // Unlocked PC: Lock PC when pc_actions is available, hidden otherwise.
        assertEquals(DeskLockAction.Lock, DeskLock.action(testPc(locked = false)))
        assertEquals(
            DeskLockAction.Hidden,
            DeskLock.action(testPc(locked = false, features = listOf(DeskLock.UNLOCK_FROM_PHONE))),
        )

        // Locked PC: Unlock PC only when unlock_from_phone is available AND turned on for this PC.
        assertEquals(DeskLockAction.Unlock, DeskLock.action(testPc(locked = true, unlockEnabled = true)))
        assertEquals(DeskLockAction.Hidden, DeskLock.action(testPc(locked = true, unlockEnabled = false)))
        assertEquals(
            DeskLockAction.Hidden,
            DeskLock.action(testPc(locked = true, features = listOf(DeskLock.PC_ACTIONS), unlockEnabled = true)),
        )

        // Older PC without lock state: falls back to Lock PC when supported, Unlock when only unlock is ready, else hidden.
        assertEquals(DeskLockAction.Lock, DeskLock.action(testPc(locked = null)))
        assertEquals(
            DeskLockAction.Unlock,
            DeskLock.action(testPc(locked = null, features = listOf(DeskLock.UNLOCK_FROM_PHONE), unlockEnabled = true)),
        )
        assertEquals(
            DeskLockAction.Hidden,
            DeskLock.action(testPc(locked = null, features = emptyList(), unlockEnabled = false)),
        )
    }

    @Test
    fun directionHelpersMirrorForRtlWithoutChangingLtr() {
        assertEquals(360, DeskDirection.customizeSlideOffset(widthPx = 360, rtl = false))
        assertEquals(-360, DeskDirection.customizeSlideOffset(widthPx = 360, rtl = true))

        assertEquals(0f, DeskDirection.holdFillStartX(totalWidthPx = 120f, fillWidthPx = 0f, rtl = false), 0.001f)
        assertEquals(0f, DeskDirection.holdFillStartX(totalWidthPx = 120f, fillWidthPx = 30f, rtl = false), 0.001f)
        assertEquals(120f, DeskDirection.holdFillStartX(totalWidthPx = 120f, fillWidthPx = 0f, rtl = true), 0.001f)
        assertEquals(90f, DeskDirection.holdFillStartX(totalWidthPx = 120f, fillWidthPx = 30f, rtl = true), 0.001f)
        assertEquals(0f, DeskDirection.holdFillStartX(totalWidthPx = 120f, fillWidthPx = 120f, rtl = true), 0.001f)
    }
}
