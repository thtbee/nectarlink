// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Unit tests for [AppWatchdog] backoff, decision logic, command building, and output parsing (#1165). */
class AppWatchdogTest {
    @Test
    fun shouldArmRequiresSettingBackgroundAndNotQuitOrHeldOrUsbOnlyOrPaused() {
        assertTrue(
            AppWatchdog.shouldArm(
                settingEnabled = true,
                backgroundServiceEnabled = true,
                usbOnly = false,
                appQuit = false,
                held = false,
                bankingPaused = false,
                anyPaired = true,
            ),
        )
        assertFalse(
            AppWatchdog.shouldArm(
                settingEnabled = false,
                backgroundServiceEnabled = true,
                usbOnly = false,
                appQuit = false,
                held = false,
                bankingPaused = false,
                anyPaired = true,
            ),
        )
        assertFalse(
            AppWatchdog.shouldArm(
                settingEnabled = true,
                backgroundServiceEnabled = false,
                usbOnly = false,
                appQuit = false,
                held = false,
                bankingPaused = false,
                anyPaired = true,
            ),
        )
        assertFalse(
            AppWatchdog.shouldArm(
                settingEnabled = true,
                backgroundServiceEnabled = true,
                usbOnly = true,
                appQuit = false,
                held = false,
                bankingPaused = false,
                anyPaired = true,
            ),
        )
        assertFalse(
            AppWatchdog.shouldArm(
                settingEnabled = true,
                backgroundServiceEnabled = true,
                usbOnly = false,
                appQuit = true,
                held = false,
                bankingPaused = false,
                anyPaired = true,
            ),
        )
        assertFalse(
            AppWatchdog.shouldArm(
                settingEnabled = true,
                backgroundServiceEnabled = true,
                usbOnly = false,
                appQuit = false,
                held = true,
                bankingPaused = false,
                anyPaired = true,
            ),
        )
        assertFalse(
            AppWatchdog.shouldArm(
                settingEnabled = true,
                backgroundServiceEnabled = true,
                usbOnly = false,
                appQuit = false,
                held = false,
                bankingPaused = true,
                anyPaired = true,
            ),
        )
    }

    @Test
    fun shouldNotArmWithNothingPaired() {
        assertFalse(
            AppWatchdog.shouldArm(
                settingEnabled = true,
                backgroundServiceEnabled = true,
                usbOnly = false,
                appQuit = false,
                held = false,
                bankingPaused = false,
                anyPaired = false,
            ),
        )
    }

    @Test
    fun backoffFollowsScheduleAndStopsAtCap() {
        val tracker = AppWatchdog.Tracker()
        tracker.onAppConnected(nowMs = 0L)
        val first = tracker.onAppDisconnected(nowMs = 120_000L, armed = true, quit = false)
        assertEquals(5_000L, first)

        val observedDelays = mutableListOf(first!!)
        var restarts = 0
        while (true) {
            val decision = tracker.decide(
                armed = true,
                appConnected = false,
                apkExists = true,
                forceStopped = false,
                processRunning = false,
                serviceRunning = false,
            )
            assertEquals(AppWatchdog.Decision.RESTART, decision)
            restarts++
            val next = tracker.nextDelayMs() ?: break
            observedDelays += next
        }

        assertEquals(AppWatchdog.MAX_ATTEMPTS, restarts)
        assertTrue(tracker.hasGivenUp)
        assertEquals(
            listOf(
                5_000L,
                30_000L,
                120_000L,
                600_000L,
                600_000L,
                600_000L,
                600_000L,
                600_000L,
                600_000L,
                600_000L,
            ),
            observedDelays,
        )
        assertEquals(
            AppWatchdog.Decision.STOP,
            tracker.decide(
                armed = true,
                appConnected = false,
                apkExists = true,
                forceStopped = false,
                processRunning = false,
                serviceRunning = false,
            ),
        )
    }

    @Test
    fun steadyConnectionResetsBackoffWhileCrashLoopAdvancesToCap() {
        val tracker = AppWatchdog.Tracker()

        // Steady run: connected for 5 minutes, then killed -> starts at 5s.
        tracker.onAppConnected(nowMs = 10_000L)
        assertEquals(5_000L, tracker.onAppDisconnected(nowMs = 310_000L, armed = true, quit = false))
        assertEquals(
            AppWatchdog.Decision.RESTART,
            tracker.decide(
                armed = true,
                appConnected = false,
                apkExists = true,
                forceStopped = false,
                processRunning = false,
                serviceRunning = false,
            ),
        )
        assertEquals(1, tracker.attemptCount)

        // Crash loop: reconnects, dies 5 seconds later (< 60s steady) -> backs off to 30s, then 2m.
        tracker.onAppConnected(nowMs = 316_000L)
        assertEquals(30_000L, tracker.onAppDisconnected(nowMs = 321_000L, armed = true, quit = false))
        assertEquals(
            AppWatchdog.Decision.RESTART,
            tracker.decide(
                armed = true,
                appConnected = false,
                apkExists = true,
                forceStopped = false,
                processRunning = false,
                serviceRunning = false,
            ),
        )
        assertEquals(2, tracker.attemptCount)

        tracker.onAppConnected(nowMs = 352_000L)
        assertEquals(120_000L, tracker.onAppDisconnected(nowMs = 355_000L, armed = true, quit = false))
        assertEquals(
            AppWatchdog.Decision.RESTART,
            tracker.decide(
                armed = true,
                appConnected = false,
                apkExists = true,
                forceStopped = false,
                processRunning = false,
                serviceRunning = false,
            ),
        )
        assertEquals(3, tracker.attemptCount)

        // Recovers and stays up for >= 60s -> backoff resets to 5s on the next kill.
        tracker.onAppConnected(nowMs = 476_000L)
        assertEquals(5_000L, tracker.onAppDisconnected(nowMs = 540_000L, armed = true, quit = false))
        assertEquals(0, tracker.attemptCount)
    }

    @Test
    fun crashLoopStopsAfterMaxAttemptsEvenWhenAppBrieflyReconnects() {
        val tracker = AppWatchdog.Tracker(maxAttempts = 3, steadyMs = 60_000L)
        var t = 0L
        repeat(3) { i ->
            tracker.onAppConnected(nowMs = t)
            t += 2_000L
            val delay = tracker.onAppDisconnected(nowMs = t, armed = true, quit = false)
            assertEquals(AppWatchdog.BACKOFF_MS[i], delay)
            assertEquals(
                AppWatchdog.Decision.RESTART,
                tracker.decide(
                    armed = true,
                    appConnected = false,
                    apkExists = true,
                    forceStopped = false,
                    processRunning = false,
                    serviceRunning = false,
                ),
            )
            t += delay!! + 1_000L
        }
        // App reconnects briefly after the 3rd restart, then crashes again -> stops trying.
        tracker.onAppConnected(nowMs = t)
        assertNull(tracker.onAppDisconnected(nowMs = t + 2_000L, armed = true, quit = false))
        assertTrue(tracker.hasGivenUp)
    }

    @Test
    fun quitAndDisarmNeverRestart() {
        val tracker = AppWatchdog.Tracker()
        tracker.onAppConnected(nowMs = 0L)
        assertNull(tracker.onAppDisconnected(nowMs = 10_000L, armed = true, quit = true))
        assertNull(tracker.onAppDisconnected(nowMs = 20_000L, armed = false, quit = false))
        assertEquals(
            AppWatchdog.Decision.STOP,
            tracker.decide(
                armed = false,
                appConnected = false,
                apkExists = true,
                forceStopped = false,
                processRunning = false,
                serviceRunning = false,
            ),
        )
    }

    @Test
    fun forceStopStopsWatchdogImmediatelyWithoutRestart() {
        val tracker = AppWatchdog.Tracker()
        tracker.onAppConnected(nowMs = 0L)
        assertEquals(5_000L, tracker.onAppDisconnected(nowMs = 90_000L, armed = true, quit = false))
        assertEquals(
            AppWatchdog.Decision.STOP,
            tracker.decide(
                armed = true,
                appConnected = false,
                apkExists = true,
                forceStopped = true,
                processRunning = false,
                serviceRunning = false,
            ),
        )
        assertTrue(tracker.hasGivenUp)
        assertNull(tracker.nextDelayMs())
        // Reopening the app manually clears gaveUp.
        tracker.onAppConnected(nowMs = 150_000L)
        assertFalse(tracker.hasGivenUp)
    }

    @Test
    fun processAliveWithServiceRunningWaitsWithoutRestartingWhileMissingServiceRestarts() {
        val tracker = AppWatchdog.Tracker()
        tracker.onAppConnected(nowMs = 0L)
        assertEquals(5_000L, tracker.onAppDisconnected(nowMs = 90_000L, armed = true, quit = false))
        assertEquals(
            AppWatchdog.Decision.WAIT_ALIVE,
            tracker.decide(
                armed = true,
                appConnected = false,
                apkExists = true,
                forceStopped = false,
                processRunning = true,
                serviceRunning = true,
            ),
        )
        assertEquals(
            AppWatchdog.Decision.RESTART,
            tracker.decide(
                armed = true,
                appConnected = false,
                apkExists = true,
                forceStopped = false,
                processRunning = true,
                serviceRunning = false,
            ),
        )
    }

    @Test
    fun apkGoneOrAppReconnectedStopsWatchdog() {
        val tracker = AppWatchdog.Tracker()
        assertEquals(
            AppWatchdog.Decision.STOP,
            tracker.decide(
                armed = true,
                appConnected = true,
                apkExists = true,
                forceStopped = false,
                processRunning = true,
                serviceRunning = true,
            ),
        )
        assertEquals(
            AppWatchdog.Decision.STOP,
            tracker.decide(
                armed = true,
                appConnected = false,
                apkExists = false,
                forceStopped = false,
                processRunning = false,
                serviceRunning = false,
            ),
        )
    }

    @Test
    fun commandsTargetPackageAndFallbackBroadcastOmitsStoppedPackagesFlag() {
        val start = AppWatchdog.startServiceCommand("app.nectarlink")
        assertEquals(
            listOf(
                "am", "start-foreground-service",
                "-n", "app.nectarlink/app.nectarlink.android.service.ConnectionService",
                "-a", AppWatchdog.ACTION_WAKE,
                "--ez", AppWatchdog.EXTRA_FOREGROUND_START, "true",
            ),
            start,
        )
        val fallback = AppWatchdog.fallbackBroadcastCommand("app.nectarlink")
        assertEquals(
            listOf(
                "am", "broadcast",
                "-n", "app.nectarlink/app.nectarlink.android.service.UsbWakeReceiver",
                "-a", AppWatchdog.ACTION_WAKE,
            ),
            fallback,
        )
        // Must never pass -f 32 (FLAG_INCLUDE_STOPPED_PACKAGES), so force-stopped apps stay off.
        assertFalse("-f" in fallback)
        assertFalse("32" in fallback)
    }

    @Test
    fun parsesPidofOutput() {
        assertTrue(AppWatchdog.isProcessRunning(0, "14203\n"))
        assertTrue(AppWatchdog.isProcessRunning(0, "14203 14299\n"))
        assertFalse(AppWatchdog.isProcessRunning(1, ""))
        assertFalse(AppWatchdog.isProcessRunning(0, ""))
        assertFalse(AppWatchdog.isProcessRunning(0, "   \n"))
    }

    @Test
    fun parsesDumpsysPackageForForceStoppedAcrossAndroidVersions() {
        val android14Stopped = """
            Packages:
              Package [app.nectarlink] (abc123):
                appId=10312
                User 0: ceDataInode=42 deDataInode=43 installed=true hidden=false suspended=false distractionFlags=0 stopped=true notLaunched=false enabled=0 instant=false virtual=false quarantined=false
        """.trimIndent()
        assertTrue(AppWatchdog.isPackageForceStopped(android14Stopped))

        val android14KilledNormally = """
            Packages:
              Package [app.nectarlink] (abc123):
                User 0: ceDataInode=42 deDataInode=43 installed=true hidden=false suspended=false distractionFlags=0 stopped=false notLaunched=false enabled=0 instant=false virtual=false
        """.trimIndent()
        assertFalse(AppWatchdog.isPackageForceStopped(android14KilledNormally))

        val android8Stopped = """
            Packages:
              Package [app.nectarlink] (def456):
                User 0: ceDataInode=12 installed=true hidden=false stopped=true notLaunched=false enabled=0 instant=false virtual=false
        """.trimIndent()
        assertTrue(AppWatchdog.isPackageForceStopped(android8Stopped))

        val uninstalled = """
            Packages:
              Package [app.nectarlink] (def456):
                User 0: ceDataInode=0 installed=false hidden=false stopped=false notLaunched=true enabled=0
        """.trimIndent()
        assertTrue(AppWatchdog.isPackageForceStopped(uninstalled))

        assertFalse(AppWatchdog.isPackageForceStopped("Unable to find package: app.nectarlink"))

        val withEarlierUserZeroSections = """
            Preferred Activities:
              User 0:
                app.nectarlink/.ui.MainActivity
            Domain verification status:
              User 0:
                Verification link handling allowed: false
                Selection state:
                  Disabled:
                    nectarlink.org
            Packages:
              Package [app.nectarlink] (abc123):
                appId=10312
                User 0: ceDataInode=42 deDataInode=43 installed=true hidden=false stopped=true notLaunched=false enabled=0
        """.trimIndent()
        assertTrue(AppWatchdog.isPackageForceStopped(withEarlierUserZeroSections))

        val withEarlierUserZeroNotStopped = withEarlierUserZeroSections.replace("stopped=true", "stopped=false")
        assertFalse(AppWatchdog.isPackageForceStopped(withEarlierUserZeroNotStopped))

        // Synthetic snippet without a Packages: header still falls back cleanly and skips header-only User 0: lines.
        val withoutPackagesHeader = """
            Domain verification status:
              User 0:
                Verification link handling allowed: false
              User 0: ceDataInode=42 installed=true stopped=true
        """.trimIndent()
        assertTrue(AppWatchdog.isPackageForceStopped(withoutPackagesHeader))

        // An indented "  Packages:" sub-header in an earlier section is ignored in favour of top-level "Packages:".
        val withIndentedPackagesSubheader = """
            Domain verification status:
              Packages:
                User 0: stopped=false
            Packages:
              Package [app.nectarlink] (abc123):
                User 0: ceDataInode=42 installed=true stopped=true
        """.trimIndent()
        assertTrue(AppWatchdog.isPackageForceStopped(withIndentedPackagesSubheader))
    }

    @Test
    fun parsesDumpsysActivityServices() {
        val running = """
            ACTIVITY MANAGER SERVICES (dumpsys activity services)
              User 0 active services:
              * ServiceRecord{a1b2c3d u0 app.nectarlink/app.nectarlink.android.service.ConnectionService}
                intent={cmp=app.nectarlink/app.nectarlink.android.service.ConnectionService}
                packageName=app.nectarlink
                app=ProcessRecord{e4f5a6b 12345:app.nectarlink/u0a312}
                isForeground=true
        """.trimIndent()
        assertTrue(AppWatchdog.isConnectionServiceRunning(running, "app.nectarlink"))

        val stopped = """
            ACTIVITY MANAGER SERVICES (dumpsys activity services)
              (nothing)
        """.trimIndent()
        assertFalse(AppWatchdog.isConnectionServiceRunning(stopped, "app.nectarlink"))

        val deadProcess = """
            ACTIVITY MANAGER SERVICES (dumpsys activity services)
              User 0 active services:
              * ServiceRecord{a1b2c3d u0 app.nectarlink/app.nectarlink.android.service.ConnectionService}
                app=null
        """.trimIndent()
        assertFalse(AppWatchdog.isConnectionServiceRunning(deadProcess, "app.nectarlink"))
    }

    @Test
    fun parsesServiceStartAndBroadcastOutcomes() {
        assertTrue(
            AppWatchdog.serviceStartSucceeded(
                0,
                "Starting service: Intent { act=app.nectarlink.action.WATCHDOG_WAKE cmp=app.nectarlink/app.nectarlink.android.service.ConnectionService }",
            ),
        )
        assertFalse(
            AppWatchdog.serviceStartSucceeded(
                0,
                "Error: app is in background uid UidRecord{123 u0a312 CEM}",
            ),
        )
        assertFalse(
            AppWatchdog.serviceStartSucceeded(
                1,
                "Exception occurred while executing 'start-foreground-service': ForegroundServiceStartNotAllowedException",
            ),
        )
        assertTrue(
            AppWatchdog.broadcastSucceeded(
                0,
                "Broadcasting: Intent { act=app.nectarlink.action.WATCHDOG_WAKE }\nBroadcast completed: result=0",
            ),
        )
        assertFalse(AppWatchdog.broadcastSucceeded(1, "Error: failed"))
    }

    /** What `dumpsys activity exit-info` prints on Android 13 to 17, for [exits] newest first: process to reason. */
    private fun exitInfo(vararg exits: Pair<String, String>, uid: Int = 10312) = buildString {
        appendLine("ACTIVITY MANAGER PROCESS EXIT INFO (dumpsys activity exit-info)")
        appendLine("Last Timestamp of Persistence Into Persistent Storage: 2026-12-28 09:00:00.000")
        appendLine("  package: app.nectarlink")
        appendLine("    Historical Process Exit for uid=$uid")
        exits.forEachIndexed { i, (process, reason) ->
            appendLine("        ApplicationExitInfo #$i:")
            appendLine("          timestamp=2026-12-28 10:00:0${9 - i}.123 pid=${900 - i} realUid=$uid packageUid=$uid definingUid=$uid user=0")
            appendLine("          process=$process $reason status=0")
            appendLine("          importance=125 pss=0.00 rss=180MB description=null state=empty trace=null")
        }
    }

    private val stopButton = "reason=10 (USER REQUESTED) subreason=23 (STOP APP)"
    private val swipedAway = "reason=10 (USER REQUESTED) subreason=22 (REMOVE TASK)"
    private val killed = "reason=2 (SIGNALED) subreason=0 (UNKNOWN)"

    @Test
    fun theStopButtonIsFoundOnlyAsTheAppsLastExit() {
        val app = "app.nectarlink"
        val exit = AppWatchdog.stopButtonExit(exitInfo(app to stopButton, app to killed), app)
        assertEquals(
            "timestamp=2026-12-28 10:00:09.123 pid=900 realUid=10312 packageUid=10312 definingUid=10312 user=0",
            exit,
        )
        // Another process of the app ended after it.
        assertTrue(AppWatchdog.stopButtonExit(exitInfo("$app:other" to killed, app to stopButton), app) != null)

        assertNull(AppWatchdog.stopButtonExit(exitInfo(app to killed, app to stopButton), app))
        assertNull(AppWatchdog.stopButtonExit(exitInfo(app to swipedAway), app))
        assertNull(AppWatchdog.stopButtonExit(exitInfo("$app.dev" to stopButton), app))
        // Another user's or a work profile's copy.
        assertNull(AppWatchdog.stopButtonExit(exitInfo(app to stopButton, uid = 1010312), app))
    }

    @Test
    fun anUnclearExitIsNotTheStopButton() {
        val app = "app.nectarlink"
        assertNull(AppWatchdog.stopButtonExit("", app))
        assertNull(AppWatchdog.stopButtonExit(exitInfo(), app))
        assertNull(AppWatchdog.stopButtonExit("Can't find service: activity", app))
        assertNull(AppWatchdog.stopButtonExit("process=$app $stopButton status=0", app))
        assertEquals(listOf("dumpsys", "activity", "exit-info", app), AppWatchdog.dumpsysExitInfoCommand(app))
    }

    @Test
    fun aHelperWithoutItsAppEndsAfterAnHour() {
        val hour = AppAbsence.LIMIT_MS
        val absence = AppAbsence(startedAt = 1_000)
        // Its data was cleared, say: an hour from the start.
        assertFalse(absence.over(999 + hour, connected = false, awaited = false, came = true))
        assertTrue(absence.over(1_000 + hour, connected = false, awaited = false, came = true))
        // Connected, then force-stopped: an hour from when it was last there.
        assertFalse(absence.over(10 * hour, connected = true, awaited = false, came = true))
        assertFalse(absence.over(11 * hour - 1, connected = false, awaited = false, came = true))
        assertTrue(absence.over(11 * hour, connected = false, awaited = false, came = true))
    }

    @Test
    fun aHelperTheAppNeverReachedEndsSoon() {
        val absence = AppAbsence(startedAt = 1_000)
        assertFalse(absence.over(999 + AppAbsence.FIRST_MS, connected = false, awaited = false, came = false))
        assertTrue(absence.over(1_000 + AppAbsence.FIRST_MS, connected = false, awaited = false, came = false))
    }

    @Test
    fun theHourStartsOnceTheWatchdogStopsTrying() {
        val hour = AppAbsence.LIMIT_MS
        val absence = AppAbsence(startedAt = 0)
        assertFalse(absence.over(2 * hour, connected = false, awaited = true, came = true))
        assertFalse(absence.over(3 * hour - 1, connected = false, awaited = false, came = true))
        assertTrue(absence.over(3 * hour, connected = false, awaited = false, came = true))
    }
}
