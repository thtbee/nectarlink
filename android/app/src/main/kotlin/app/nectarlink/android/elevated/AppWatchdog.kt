// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

/**
 * How long the helper has been without the app. One that stays when the app's
 * connection ends doesn't stay for good: after [limitMs] with no app, and
 * nobody still trying to bring it back ([AppWatchdog]), it ends. That covers an
 * app that was force-stopped, whose data was cleared (it no longer knows this
 * helper's token) or that never came back; it starts a new helper when it's
 * opened. Times count sleep too (`elapsedRealtime`).
 *
 * One the app never connected to ends after [firstMs]: the app notes a helper only once it's
 * connected, so it can't come back to this one. It gave up on a slow start and may already
 * start another.
 */
internal class AppAbsence(
    startedAt: Long,
    private val limitMs: Long = LIMIT_MS,
    private val firstMs: Long = FIRST_MS,
) {
    private var since = startedAt

    /**
     * Whether to end now, asked now and then: the app is [connected], or [awaited] by a watchdog
     * still trying; [came]: it has connected before.
     */
    fun over(now: Long, connected: Boolean, awaited: Boolean, came: Boolean): Boolean {
        if (connected || awaited) since = now
        return now - since >= if (came) limitMs else firstMs
    }

    companion object {
        const val LIMIT_MS = 60 * 60_000L

        /** Longer than the app waits for a helper to be ready and then to answer, also through a PC. */
        const val FIRST_MS = 3 * 60_000L
    }
}

/**
 * Brings NectarLink's connection service back when Android or a phone's battery manager closes the
 * app in the background while the Elevated helper is running (#1165).
 *
 * The helper runs as the shell user (UID 2000), so it can survive the app's death when started in
 * [InputServer.STAY] mode, and the shell is allowed to start a foreground service from the
 * background on Android 12+ (`PowerExemptionManager.REASON_SHELL`).
 *
 * It never fights the user:
 * - Turning off the setting, turning off "Run in the background", turning on "USB only", or
 *   quitting NectarLink disarms it (and Quit/Stop ends the helper with [InputServer.QUIT]).
 * - With no device paired there's no connection to bring back, so it's disarmed until one is.
 * - Force-stopping NectarLink in Android Settings sets `stopped=true` on User 0's package state;
 *   the watchdog checks that before restarting and stops trying if the app was force-stopped.
 *   The shell helper itself goes on for an hour ([AppAbsence]): some phones force-stop apps by
 *   themselves, and an app opened again soon finds its helper.
 * - The Stop button in Android's list of active apps leaves `stopped=false`, so the watchdog also
 *   asks how the app last ended ([stopButtonExit]). If that can't be read, it brings the app back,
 *   and the app looks for itself (`AndroidStop`).
 * - Swiping the app away from Recents on phones where that kills the process is not Quit and
 *   does not set `stopped=true`, so the watchdog brings it back.
 * - Restarts back off (5 s, 30 s, 2 min, then every 10 min) up to [MAX_ATTEMPTS], resetting only
 *   after the app stays connected steadily for [STEADY_MS] so a crash loop cannot spin forever.
 */
internal object AppWatchdog {
    /** Action sent to `ConnectionService` (and fallback `UsbWakeReceiver`) on a watchdog restart. */
    const val ACTION_WAKE = "app.nectarlink.action.WATCHDOG_WAKE"

    /** Extra marking a foreground-service start, matching `ForegroundServiceStart.EXTRA_FOREGROUND_START`. */
    const val EXTRA_FOREGROUND_START = "app.nectarlink.extra.FOREGROUND_START"

    /** Service component class started to bring the app back. */
    const val SERVICE_CLASS = "app.nectarlink.android.service.ConnectionService"

    /** Fallback broadcast receiver class if `am start-foreground-service` fails on a phone. */
    const val RECEIVER_CLASS = "app.nectarlink.android.service.UsbWakeReceiver"

    /** Backoff delays before attempts 1, 2, 3, and 4+: 5 s, 30 s, 2 min, then 10 min. */
    val BACKOFF_MS: LongArray = longArrayOf(
        5_000L,
        30_000L,
        120_000L,
        600_000L,
    )

    /** Maximum consecutive attempts before the watchdog stops trying until the app reconnects. */
    const val MAX_ATTEMPTS = 10

    /** How long the app must stay connected before consecutive attempts reset to 0. */
    const val STEADY_MS = 60_000L

    /** Whether the helper should arm the watchdog given the app's current state. */
    fun shouldArm(
        settingEnabled: Boolean,
        backgroundServiceEnabled: Boolean,
        usbOnly: Boolean,
        appQuit: Boolean,
        held: Boolean,
        bankingPaused: Boolean,
        anyPaired: Boolean,
    ): Boolean = settingEnabled && backgroundServiceEnabled && !usbOnly && !appQuit && !held && !bankingPaused &&
        anyPaired

    /**
     * `am start-foreground-service` command to bring NectarLink back.
     * Uses [pkg] (`BuildConfig.APPLICATION_ID`) so dev builds target themselves.
     */
    fun startServiceCommand(pkg: String): List<String> = listOf(
        "am", "start-foreground-service",
        "-n", "$pkg/$SERVICE_CLASS",
        "-a", ACTION_WAKE,
        "--ez", EXTRA_FOREGROUND_START, "true",
    )

    /**
     * Fallback `am broadcast` command if `am start-foreground-service` is rejected.
     * Deliberately omits `-f 32` (`FLAG_INCLUDE_STOPPED_PACKAGES`) so Android itself
     * never delivers it to a force-stopped package.
     */
    fun fallbackBroadcastCommand(pkg: String): List<String> = listOf(
        "am", "broadcast",
        "-n", "$pkg/$RECEIVER_CLASS",
        "-a", ACTION_WAKE,
    )

    /** Checks whether [pkg]'s process is currently running. */
    fun pidofCommand(pkg: String): List<String> = listOf("pidof", pkg)

    /** Checks User 0's package flags (specifically `stopped=true` after Force stop). */
    fun dumpsysPackageCommand(pkg: String): List<String> = listOf("dumpsys", "package", pkg)

    /** How [pkg]'s processes ended, the newest first. */
    fun dumpsysExitInfoCommand(pkg: String): List<String> = listOf("dumpsys", "activity", "exit-info", pkg)

    /**
     * The Stop button's exit (Android 13 and later) in `dumpsys activity exit-info <pkg>`, if
     * that's how User 0's [pkg] process last ended: its line with the time and process ID, which
     * no other exit has. Null when it ended another way, or the text isn't as expected.
     */
    fun stopButtonExit(exitInfo: String, pkg: String): String? {
        var user0 = false
        var exit: String? = null
        for (raw in exitInfo.lineSequence()) {
            val line = raw.trim()
            when {
                line.startsWith(EXITS_OF_UID) ->
                    user0 = line.removePrefix(EXITS_OF_UID).toIntOrNull()?.let { it < UIDS_PER_USER } == true
                !user0 -> {}
                line.startsWith("timestamp=") -> exit = line
                line.startsWith("process=$pkg ") ->
                    return exit.takeIf { USER_REQUESTED in line && STOP_APP in line }
            }
        }
        return null
    }

    private const val EXITS_OF_UID = "Historical Process Exit for uid="
    private const val UIDS_PER_USER = 100_000
    /** `ApplicationExitInfo.REASON_USER_REQUESTED`. */
    private const val USER_REQUESTED = " reason=10 "
    /** `ApplicationExitInfo.SUBREASON_STOP_APP`, which only Android itself can read by name. */
    private const val STOP_APP = " subreason=23 "

    /** Checks whether `ConnectionService` is currently active inside [pkg]. */
    fun dumpsysServiceCommand(pkg: String): List<String> = listOf("dumpsys", "activity", "services", "$pkg/$SERVICE_CLASS")

    /** Whether `pidof <pkg>` output indicates at least one running process. */
    fun isProcessRunning(exitCode: Int, output: String): Boolean {
        if (exitCode != 0) return false
        return output.trim().split(Regex("\\s+")).any { token ->
            token.isNotEmpty() && token.all { it in '0'..'9' }
        }
    }

    private val WHITESPACE = Regex("\\s+")

    /**
     * Whether `dumpsys package <pkg>` shows User 0's package as force-stopped (`stopped=true`)
     * or not installed (`installed=false`). Skips earlier sections such as
     * `Preferred Activities:` and `Domain verification status:` that also print `User 0:` headers.
     * Returns false if no User 0 package-state line is found.
     */
    fun isPackageForceStopped(dumpsysPackageOutput: String): Boolean {
        val afterPackages = dumpsysPackageOutput.lineSequence()
            .dropWhile { it.trimEnd() != "Packages:" }
            .drop(1)
        val candidateLines = if (afterPackages.any()) {
            dumpsysPackageOutput.lineSequence()
                .dropWhile { it.trimEnd() != "Packages:" }
                .drop(1)
        } else {
            dumpsysPackageOutput.lineSequence()
        }
        val tokens = candidateLines
            .map(String::trim)
            .filter { it.startsWith("User 0:") }
            .map { it.split(WHITESPACE) }
            .firstOrNull { lineTokens ->
                lineTokens.any { it.startsWith("stopped=") || it.startsWith("installed=") }
            }
            ?: return false
        return "stopped=true" in tokens || "installed=false" in tokens
    }

    /**
     * Whether `dumpsys activity services <pkg>/...ConnectionService` shows an active
     * `ConnectionService` hosted in a live process (`app=ProcessRecord{...}`).
     */
    fun isConnectionServiceRunning(dumpsysServicesOutput: String, pkg: String): Boolean {
        if (dumpsysServicesOutput.contains("(nothing)")) return false
        val hasRecord = dumpsysServicesOutput.lineSequence().any { line ->
            line.contains("ServiceRecord{") && line.contains(pkg) && line.contains("ConnectionService")
        }
        return hasRecord && dumpsysServicesOutput.contains("app=ProcessRecord{")
    }

    /** Whether `am start-foreground-service` accepted the start request. */
    fun serviceStartSucceeded(exitCode: Int, output: String): Boolean =
        exitCode == 0 &&
            output.contains("Starting service:") &&
            !output.contains("Error:") &&
            !output.contains("Exception")

    /** Whether `am broadcast` completed without error. */
    fun broadcastSucceeded(exitCode: Int, output: String): Boolean =
        exitCode == 0 &&
            output.contains("Broadcast completed:") &&
            !output.contains("Error:") &&
            !output.contains("Exception")

    /** What the watchdog should do right now, after waiting out the current backoff. */
    enum class Decision {
        /** App is gone (or ConnectionService is down) and not force-stopped: restart it. */
        RESTART,
        /** App process and ConnectionService are both alive: skip this restart, wait next interval. */
        WAIT_ALIVE,
        /** Stop watching (disarmed, APK gone, force-stopped, app reconnected, or cap reached). */
        STOP,
    }

    /**
     * Pure, deterministic backoff and decision tracker. All timestamps are monotonic uptime ms.
     */
    internal class Tracker(
        private val backoffMs: LongArray = BACKOFF_MS,
        private val maxAttempts: Int = MAX_ATTEMPTS,
        private val steadyMs: Long = STEADY_MS,
    ) {
        private var connectedAtMs: Long? = null
        private var attempts = 0
        private var gaveUp = false

        val attemptCount: Int get() = attempts
        val hasGivenUp: Boolean get() = gaveUp

        /** The app's control socket connected at [nowMs]. Cancels any outage and starts the steady clock. */
        fun onAppConnected(nowMs: Long) {
            connectedAtMs = nowMs
            gaveUp = false
        }

        /**
         * The app's control socket disconnected at [nowMs].
         * If the app stayed connected for at least [steadyMs], resets [attempts] to 0;
         * otherwise keeps [attempts] so a crash loop backs off and stops at [maxAttempts].
         * Returns the delay in ms before the first check, or null if the watchdog should not run.
         */
        fun onAppDisconnected(nowMs: Long, armed: Boolean, quit: Boolean): Long? {
            val since = connectedAtMs
            connectedAtMs = null
            if (since != null && nowMs - since >= steadyMs) {
                attempts = 0
                gaveUp = false
            }
            if (!armed || quit) {
                if (quit) reset()
                return null
            }
            return nextDelayMs()
        }

        /** Delay before the next check, or null once [maxAttempts] have been used. */
        fun nextDelayMs(): Long? {
            if (gaveUp || attempts >= maxAttempts) {
                gaveUp = true
                return null
            }
            return backoffMs[attempts.coerceAtMost(backoffMs.lastIndex)]
        }

        /**
         * Decides what to do after the backoff sleep finishes, given fresh observations.
         * Consumes one attempt when returning [Decision.RESTART] or [Decision.WAIT_ALIVE].
         */
        fun decide(
            armed: Boolean,
            appConnected: Boolean,
            apkExists: Boolean,
            forceStopped: Boolean,
            processRunning: Boolean,
            serviceRunning: Boolean,
        ): Decision {
            if (!armed || appConnected || !apkExists || forceStopped || gaveUp || attempts >= maxAttempts) {
                if (forceStopped) gaveUp = true
                return Decision.STOP
            }
            attempts++
            if (attempts >= maxAttempts) gaveUp = true
            return if (processRunning && serviceRunning) {
                Decision.WAIT_ALIVE
            } else {
                Decision.RESTART
            }
        }

        /** Explicit user action (Quit, disarm, or setting turned off): clears history. */
        fun reset() {
            connectedAtMs = null
            attempts = 0
            gaveUp = false
        }
    }
}
