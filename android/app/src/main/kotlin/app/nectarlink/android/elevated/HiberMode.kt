// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import app.nectarlink.android.BuildConfig
import java.io.File

/** Asks Hiber, the freezer of Transsion's phones, to leave NectarLink alone ([HiberMode]). */
internal interface Hiber {
    enum class Answer {
        /** It froze NectarLink until now, and no longer does. */
        SET,

        /** It left NectarLink alone already: the user asked it to, or an earlier helper did. */
        ALREADY,

        /** This phone has no Hiber, or one that doesn't take this. */
        NONE,
    }

    fun exempt(): Answer

    /** Whether NectarLink is exempt because a helper asked, not the user. */
    val ours: Boolean

    /** Leaves NectarLink to Hiber again, if [ours]. Whether that's done. */
    fun giveBack(): Boolean
}

/**
 * NectarLink's mode in Hiber (`com.android.server.am.hiber`), the freezer Transsion builds into
 * HiOS, XOS and itel OS beside Android's own. It freezes an app by its uid and looks at none of
 * Android's exemptions, so neither unrestricted battery use nor `am unfreeze --sticky` stops it.
 *
 * Its shell command is `dumpsys activity hiber set_app_mode <uid> <mode>`: [NO_FREEZE] puts the
 * app on its list of apps the user wants left alone, [AUTO_FREEZE] takes it off again. That was
 * read from a TECNO's own code (urbandroid-team/dont-kill-my-app#3800), which also keeps the list
 * in a file, over a restart. A TECNO KL6 with Android 14 stayed connected with it (#1784).
 *
 * `dumpsys` succeeds whether or not the phone has a Hiber, so only the mode read back counts.
 */
internal class HiberMode(
    /** NectarLink's uid for the phone's main user, as the phone has it; null when it can't say. */
    private val uid: () -> Int?,
    /** Runs a command and gives what it printed, or null when it didn't end in time. */
    private val run: (List<String>) -> String?,
    /** Holds the uid a helper exempted, for a later helper to give back. */
    private val note: File,
) : Hiber {
    private var known: Int? = null

    /** It stays the same while a helper runs: one whose app is installed anew ends. */
    private fun ownUid(): Int? = known ?: uid().also { known = it }

    override fun exempt(): Hiber.Answer {
        val uid = ownUid() ?: return Hiber.Answer.NONE
        if (mode(uid) == NO_FREEZE) return Hiber.Answer.ALREADY
        run(setCommand(uid, NO_FREEZE))
        if (mode(uid) != NO_FREEZE) return Hiber.Answer.NONE
        runCatching { note.writeText("$uid\n") }
        return Hiber.Answer.SET
    }

    override val ours: Boolean get() = runCatching { note.exists() }.getOrDefault(false)

    override fun giveBack(): Boolean {
        if (!ours) return true
        val uid = ownUid() ?: return false
        // Installed anew since, NectarLink has another uid, which nobody exempted.
        if (runCatching { note.readText().trim().toIntOrNull() }.getOrNull() == uid) {
            run(setCommand(uid, AUTO_FREEZE))
            val now = mode(uid)
            if (now == null || now == NO_FREEZE) return false
        }
        return runCatching { note.delete() }.getOrDefault(false)
    }

    private fun mode(uid: Int): Int? = run(getCommand(uid))?.let(::parseMode)

    companion object {
        const val NO_FREEZE = 1
        const val AUTO_FREEZE = 2

        /** How long one command may take. */
        const val COMMAND_MS = 2_000L

        /** Per app, as a debug build is an app of its own. */
        val NOTE = File("/data/local/tmp/.nectarlink-hiber-${BuildConfig.APPLICATION_ID}")

        val UID_COMMAND: List<String> =
            listOf("pm", "list", "packages", "-U", "--user", "0", BuildConfig.APPLICATION_ID)

        fun getCommand(uid: Int): List<String> = listOf("dumpsys", "activity", "hiber", "get_app_mode", "$uid")

        fun setCommand(uid: Int, mode: Int): List<String> =
            listOf("dumpsys", "activity", "hiber", "set_app_mode", "$uid", "$mode")

        private val MODE = Regex("""\bmode\s*[=:]\s*(\d{1,3})\b""")

        /** The mode `get_app_mode` printed (`mode=1`); null when it says none, or more than one. */
        fun parseMode(output: String): Int? =
            MODE.findAll(output).map { it.groupValues[1].toInt() }.distinct().singleOrNull()

        /** The app uid of [pkg] in what [UID_COMMAND] printed, which also lists longer names. */
        fun parseUid(output: String, pkg: String): Int? =
            output.lineSequence()
                .firstOrNull { it.startsWith("package:$pkg uid:") }
                ?.substringAfter(" uid:")?.trim()?.toIntOrNull()
                ?.takeIf { it in FIRST_APP_UID..LAST_APP_UID }

        /** `Process.FIRST_APPLICATION_UID` and `LAST_APPLICATION_UID`. */
        private const val FIRST_APP_UID = 10_000
        private const val LAST_APP_UID = 19_999
    }
}
