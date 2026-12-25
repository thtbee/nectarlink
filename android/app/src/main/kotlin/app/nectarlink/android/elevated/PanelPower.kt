// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

/**
 * The phone's own panel, turned off while the PC shows it (InputServer's
 * setDisplayPower).
 *
 * From Android 14 the panels' tokens are in `DisplayControl`, a class of the
 * system server whose native half is `libandroid_servers`. Android opens a
 * native library in one class loader only, so the class is loaded once and
 * kept: loading it again in a new class loader failed every call after the
 * first, and the screen then went off some other way or only dimmed (#1264).
 *
 * On Android 16 the display controller puts a panel turned off this way back
 * on whenever it updates the brightness (#247): adaptive brightness reacting
 * to the dark panel, say. While the panel is meant to be off it's turned off
 * again ([check]), until the phone goes to sleep: its power button was
 * pressed, and its screen is then left to it.
 */
internal object PanelPower {
    /** Where `DisplayControl` is looked for when the system doesn't say. */
    const val SERVICES_JAR = "/system/framework/services.jar"

    /** How often a panel kept off is checked on. */
    const val CHECK_MS = 250L

    /** How often a panel kept off is turned off again; Android ignores it while it's off. */
    const val REASSERT_MS = 1_000L

    /**
     * The class path `DisplayControl` is loaded from: the whole system server
     * class path ([systemServerClasspath], `SYSTEMSERVERCLASSPATH`), as scrcpy
     * does, so classes `libandroid_servers` registers from other jars are found
     * too. Some ROMs keep their own there, and a class it can't find ends the
     * whole process. `services.jar` alone where it isn't set.
     */
    fun displayControlClasspath(systemServerClasspath: String?): String =
        systemServerClasspath?.takeIf { it.isNotBlank() } ?: SERVICES_JAR

    /** Whether a panel turned off is kept off: where Android turns it back on by itself. */
    fun keepsOff(sdk: Int): Boolean = sdk >= ANDROID_16

    enum class Step {
        /** Nothing to do yet. */
        WAIT,

        /** Turn the panel off again, in case Android turned it back on. */
        TURN_OFF,

        /** The phone went to sleep, or can't say: stop keeping the panel off. */
        LET_GO,
    }

    /**
     * What a check [now] does for a panel kept off, last turned off at
     * [lastOff]. [interactive] is whether the phone is awake (null: it can't
     * say, and then the panel isn't fought over), and [wasAwake] whether it
     * was at an earlier check: a phone woken dark for app windows may still be
     * waking, so only one seen awake that's now asleep was put to sleep.
     */
    fun check(interactive: Boolean?, wasAwake: Boolean, now: Long, lastOff: Long): Step = when {
        interactive == null -> Step.LET_GO
        !interactive -> if (wasAwake) Step.LET_GO else Step.WAIT
        now - lastOff >= REASSERT_MS -> Step.TURN_OFF
        else -> Step.WAIT
    }

    /**
     * How looking up the panels' tokens in `DisplayControl` went in a child
     * process ([PanelProbe]). On some ROMs (ColorOS 16, #1314) the lookup ends
     * the process that asks with SIGKILL, which nothing in it can catch, so the
     * helper asks a child first and does it itself only once a child survived.
     */
    enum class Probe {
        /** The child found the tokens: the helper may look them up too. */
        SAFE,

        /** The child was killed, or hung: never in the helper. */
        KILLED,

        /** The child couldn't find them: the helper wouldn't either. */
        FAILED,
    }

    /** What a [PanelProbe] child prints once it found the tokens, before their count. */
    const val PROBE_OK = "panel-tokens"

    /** How long a [PanelProbe] child gets before it counts as hung. */
    const val PROBE_TIMEOUT_MS = 10_000L

    /**
     * What a [PanelProbe] child's end says: its [exit] code (null when it hung
     * and was stopped) and what it printed ([output]). A process ended by a
     * signal exits with 128 and the signal's number (SIGKILL: 137).
     */
    fun probeResult(exit: Int?, output: String): Probe = when {
        exit == null || exit > SIGNALLED -> Probe.KILLED
        exit == 0 && output.lineSequence().any { it.trim().startsWith("$PROBE_OK ") } -> Probe.SAFE
        else -> Probe.FAILED
    }

    /** Whether the helper looks up the panels' tokens in `DisplayControl` itself, after [probe]. */
    fun mayUseDisplayControl(probe: Probe): Boolean = probe == Probe.SAFE

    /**
     * The record of a [probe], kept for the rest of the phone's boot ([bootId])
     * on Android [sdk], so a helper started later doesn't start a child again.
     */
    fun probeRecord(bootId: String, sdk: Int, probe: Probe): String = "$bootId $sdk ${probe.name}\n"

    /**
     * The probe a [record] keeps, when it was made in this boot ([bootId]) on
     * this Android ([sdk]); null when there's none, or it's from before.
     */
    fun parseProbeRecord(record: String?, bootId: String?, sdk: Int): Probe? {
        if (record == null || bootId.isNullOrBlank()) return null
        val parts = record.trim().split(' ')
        if (parts.size != 3 || parts[0] != bootId || parts[1] != sdk.toString()) return null
        return Probe.entries.firstOrNull { it.name == parts[2] }
    }

    private const val ANDROID_16 = 36

    /** Exit codes above this are a signal's (128 + its number). */
    private const val SIGNALLED = 128
}
