// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.system.ErrnoException
import android.system.Os
import android.system.OsConstants
import java.io.File

/**
 * Ends helpers an earlier NectarLink left running (#1675). Up to 0.1.7 one that lost its app
 * before the app connected had nothing to end it, and stayed, tens of MB each, until the phone
 * restarted. A new helper looks for them as it starts.
 *
 * It ends only what nothing can use any more: a process of its own user that is this class,
 * started without [InputServer.STAY] (one with it ends by itself), from a NectarLink APK that is
 * gone. An update or uninstall takes the APK from every user and clone of that app at once, and a
 * helper answers only an app from its own APK ([HelperProof]). So one that another user's
 * NectarLink or a build with another name still uses has its APK, and is left alone. One started
 * another way (root, Wireless debugging) runs apart from this one, and Android refuses to end it.
 */
internal object LeftoverHelpers {
    /** A process as `/proc` shows it: its words, and the APK it was started from. */
    internal data class Process(val pid: Int, val args: List<String>, val apk: String?)

    /** Whether [process] is a leftover for the helper [ownPid]. [gone]: whether a file is known not to be there. */
    internal fun isLeftover(process: Process, ownPid: Int, gone: (String) -> Boolean): Boolean {
        val (pid, args, apk) = process
        return pid != ownPid &&
            args.size == HELPER_ARGS &&
            args[0].substringAfterLast('/').startsWith("app_process") &&
            args[2] == InputServer::class.java.name &&
            TOKEN.matches(args[3]) &&
            // Only the phone's own storage: an APK on an SD card may just be out of reach.
            apk != null && apk.startsWith("/data/app/") && apk.endsWith(".apk") && ':' !in apk &&
            gone(apk)
    }

    /** The process whose folder in `/proc` is [dir], or null when it can't be read (another user's, or it ended). */
    internal fun read(dir: File): Process? {
        val pid = dir.name.toIntOrNull() ?: return null
        val args = runCatching { words(File(dir, "cmdline")) }.getOrNull() ?: return null
        // Most processes aren't a helper: their environment isn't read.
        if (args.getOrNull(2) != InputServer::class.java.name) return null
        val apk = runCatching { words(File(dir, "environ")) }.getOrNull()
            ?.firstOrNull { it.startsWith(CLASSPATH) }?.removePrefix(CLASSPATH)
        return Process(pid, args, apk)
    }

    private fun words(file: File): List<String> =
        file.readBytes().toString(Charsets.UTF_8).split('\u0000').dropLastWhile { it.isEmpty() }

    /** Ends the leftovers this helper may end. [ownApk] is what it runs from itself. */
    fun end(ownApk: File?, proc: File = File("/proc")) {
        // Without its own in sight it can't tell what's gone.
        if (ownApk == null || !ownApk.exists()) return
        val ownPid = android.os.Process.myPid()
        val ownUid = android.os.Process.myUid()
        var ended = 0
        var refused = 0
        for (dir in proc.listFiles { f -> f.name.toIntOrNull() != null }.orEmpty()) {
            if (runCatching { Os.stat(dir.path).st_uid }.getOrNull() != ownUid) continue
            val process = read(dir) ?: continue
            if (!isLeftover(process, ownPid, ::gone)) continue
            try {
                Os.kill(process.pid, OsConstants.SIGKILL)
                ended++
            } catch (_: ErrnoException) {
                refused++
            }
        }
        if (ended + refused > 0) System.err.println("helpers an earlier NectarLink left: $ended ended, $refused not allowed to")
    }

    /** Whether nothing is at [path]: not when it only can't be looked at. */
    private fun gone(path: String): Boolean = try {
        Os.stat(path)
        false
    } catch (e: ErrnoException) {
        e.errno == OsConstants.ENOENT
    }

    /** `app_process /system/bin <class> <token>`, with nothing after it. */
    private const val HELPER_ARGS = 4
    private const val CLASSPATH = "CLASSPATH="
    private val TOKEN = Regex("[0-9a-f]{32,64}")
}
