// SPDX-License-Identifier: GPL-3.0-or-later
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

    private const val ANDROID_16 = 36
}
