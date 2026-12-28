// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.content.Context
import android.provider.Settings
import android.system.Os
import android.system.OsConstants
import android.util.Log
import java.io.File

/**
 * Whether what runs commands on an adb connection is this phone's shell, asked
 * before Elevated gives it anything to run. It's told a random word to leave
 * where any app can read but only the shell can write, and NectarLink looks
 * whether it's there: a file in the shell's own folder or a `debug.` property,
 * and only when neither shows it, a global setting. One place is enough, as
 * makers close some of them (Xiaomi refuses the shell `settings put` without
 * "USB debugging (Security settings)").
 */
internal class ShellCheck(
    /** Runs a command on the connection to its end. */
    private val run: (String) -> Unit,
    /** Reads what's in each place now, or null. */
    private val read: (Place) -> String?,
    private val sleep: (Long) -> Unit = Thread::sleep,
) {
    enum class Place { FILE, PROPERTY, SETTING }

    /** The place that showed the word, or null when it isn't the shell. */
    fun passes(word: String = HelperProof.nonce()): Place? {
        runCatching { run(leave(word)) }
        look(word, listOf(Place.FILE, Place.PROPERTY))?.let { place ->
            runCatching { run("rm -f $FILE") }
            return place
        }
        runCatching { run("settings put global $SETTING $word") }
        return look(word, Place.entries)?.also { runCatching { run("settings delete global $SETTING; rm -f $FILE") } }
    }

    private fun look(word: String, places: List<Place>): Place? {
        repeat(LOOKS) { i ->
            if (i > 0) sleep(LOOK_MS)
            places.firstOrNull { place -> runCatching { read(place) }.getOrNull()?.trim() == word }?.let { return it }
        }
        return null
    }

    companion object {
        const val FILE = "/data/local/tmp/nectarlink-trial-shell-check"
        const val PROPERTY = "debug.nectarlink.shell"
        const val SETTING = "nectarlink_shell_check"
        private const val LOOKS = 5
        private const val LOOK_MS = 100L
        private const val SHELL_UID = 2000

        /** What leaves [word] in the first two places; the file is new, so it's the shell's. */
        internal fun leave(word: String): String =
            "rm -f $FILE; echo $word > $FILE; chmod 644 $FILE; setprop $PROPERTY $word"

        /** [ShellCheck] on this phone, for the connection [run] runs commands on. */
        fun onThisPhone(context: Context, run: (String) -> Unit) = ShellCheck(run, { place ->
            when (place) {
                Place.FILE -> readFile()
                Place.PROPERTY -> ProcessBuilder("getprop", PROPERTY).start().inputStream.bufferedReader().use { it.readText() }
                Place.SETTING -> Settings.Global.getString(context.contentResolver, SETTING)
            }
        })

        /** The file's text, if it's a plain file of the shell's (or of root's, where adb runs as root). */
        private fun readFile(): String? {
            val stat = Os.lstat(FILE)
            if (!OsConstants.S_ISREG(stat.st_mode) || (stat.st_uid != SHELL_UID && stat.st_uid != 0)) return null
            return File(FILE).readText()
        }

        fun log(tag: String, place: Place?) {
            Log.i(tag, if (place != null) "this phone's shell answers (${place.name.lowercase()})" else "what answers isn't this phone's shell")
        }
    }
}
