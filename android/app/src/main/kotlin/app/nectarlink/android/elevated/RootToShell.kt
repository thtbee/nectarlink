// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.system.Os
import java.io.File
import kotlin.system.exitProcess

/**
 * How a process that already runs as root starts the helper as the shell user: the one Shizuku
 * runs for NectarLink ([ShizukuShell]) when Shizuku itself was started with root. The helper
 * then has what it has through Wireless debugging, and nothing of root's: the shell's user, no
 * group of root's or the system's, no capabilities, and the shell's SELinux context where the
 * phone lets it have that.
 *
 * Android has no way to give up root's groups from Java, and a `su` does it: root managers' and
 * the one test builds come with. Where there's none, [ShellUser] switches the user itself, when
 * Shizuku has no group too many (started from `adb root`, or from a root manager that adds
 * none). Each way is first asked who it runs as, and only one that is the shell user starts
 * anything.
 */
internal object RootToShell {
    /** The SELinux context of `adb shell`. */
    const val CONTEXT = "u:r:shell:s0"

    /** What a `su` of Android's own (test builds, emulators) takes at most: the shell's groups the helper uses, those first. */
    private val FIRST_GROUPS = listOf(3003, 3011, 1004, 3009, 1007, 1011, 3002, 3001, 1015, 1028)

    private const val SHELL = 2000
    private const val CONTEXT_MARK = "nl-context:"

    /** Prints who a command runs as ([RootShell.WHO_AM_I]), and its SELinux context. */
    const val WHO_AM_I = RootShell.WHO_AM_I + "; echo \"$CONTEXT_MARK\$(id -Z)\""

    /** One way: [args] take `-c` and a command after them. */
    data class Way(val label: String, val args: List<String>)

    /** Every way to try, best first, with [binaries] as `su` and this app's [apk]. */
    fun ways(binaries: List<String>, apk: String): List<Way> =
        binaries.map { Way("$it -g 2000 -G …", RootShell.args(it, RootShell.Form.WithGroups)) } +
            binaries.map { Way("$it 2000,2000,…", listOf(it, (listOf(SHELL, SHELL) + FIRST_GROUPS).joinToString(","), "sh")) } +
            // Its class path goes with the command: `env` hands it on where there's nobody else to.
            Way("NectarLink itself", listOf("env", "CLASSPATH=$apk", "app_process", "/system/bin", ShellUser::class.java.name)) +
            binaries.map { Way("$it 2000", RootShell.args(it, RootShell.Form.Plain)) }

    /** Who a command ran as. */
    data class Who(val uid: Int, val groups: List<Int>, val context: String) {
        /** Has the group that opens sockets, on phones where the kernel asks for it. */
        val inet: Boolean get() = RootShell.INET_GROUP.toInt() in groups
    }

    /**
     * Reads [answer] to [WHO_AM_I]; null when it didn't run, or said something else. Every
     * process has a group, so an answer without one says nothing about its groups.
     */
    fun who(answer: RootShell.Answer?): Who? {
        if (answer == null || answer.exit != 0) return null
        fun said(mark: String) = answer.out.lineSequence().map { it.trim() }.firstOrNull { it.startsWith(mark) }?.removePrefix(mark)?.trim()
        val uid = said("nl-uid:")?.toIntOrNull() ?: return null
        val groups = said("nl-groups:").orEmpty().split(' ').filter { it.isNotEmpty() }.map { it.toIntOrNull() ?: return null }
        if (groups.isEmpty()) return null
        return Who(uid, groups, said(CONTEXT_MARK).orEmpty())
    }

    /** Whether `adb shell` has [group] too, so the helper may. Root's and the system's aren't. */
    fun isShells(group: Int): Boolean = group == SHELL || group in RootShell.SHELL_GROUPS

    /** What keeps [who] from starting the helper, or null when it's the shell user and no more. */
    fun tooMuch(who: Who?): String? = when {
        who == null -> "didn't run, or didn't say as whom"
        who.uid != SHELL -> "ran as uid ${who.uid}"
        who.groups.any { !isShells(it) } -> "kept the groups ${who.groups.filterNot(::isShells).joinToString(" ")}"
        else -> null
    }

    /** [command] in the shell's SELinux context. It has no `'` in it. */
    fun inContext(command: String): String = "exec runcon $CONTEXT /system/bin/sh -c '$command'"

    /** The way to start the helper: through [way], [inContext] of the shell when that worked too. */
    data class Start(val way: Way, val inContext: Boolean, val inet: Boolean)

    /**
     * The first of [ways] that runs a command as the shell user with its groups, else the first
     * without the one for sockets, else null. [run] gives the answer to a command run with a
     * way's arguments. Also returns what each way said, for the log.
     */
    fun find(ways: List<Way>, run: (List<String>, String) -> RootShell.Answer?): Pair<Start?, List<String>> {
        val said = mutableListOf<String>()
        var withoutInet: Start? = null
        for (way in ways) {
            val who = who(run(way.args, WHO_AM_I))
            val problem = tooMuch(who)
            if (who == null || problem != null) {
                said += "${way.label}: $problem"
                continue
            }
            val there = who(run(way.args, inContext(WHO_AM_I)))
            val start = Start(way, inContext = tooMuch(there) == null && there?.context == CONTEXT, inet = who.inet)
            said += "${way.label}: the shell user${if (who.inet) "" else " without its groups"}, as ${if (start.inContext) CONTEXT else who.context}"
            if (start.inet) return start to said
            if (withoutInet == null) withoutInet = start
        }
        return withoutInet to said
    }

    private val APK = Regex("[A-Za-z0-9._/=~+-]+")

    /**
     * The command that turns into the helper from [apk] with [token], for [start]. It looks once
     * more whether it's the shell user, and stays when whatever started it ends.
     */
    fun helperCommand(start: Start, apk: String, token: String): String {
        require(APK.matches(apk) && ShizukuShellRules.isToken(token)) { "not NectarLink's own" }
        val helper = "test \"\$(id -u)\" = $SHELL && CLASSPATH=$apk exec app_process /system/bin ${InputServer::class.java.name} $token ${InputServer.STAY}"
        return "trap \"\" HUP; " + if (start.inContext) inContext(helper) else helper
    }
}

/**
 * `app_process … ShellUser -c <command>`, run as root: becomes the shell user for good, then
 * turns into `sh -c <command>`. Refuses when it would keep a group that isn't the shell's
 * ([RootToShell]), which Java can't give up.
 */
object ShellUser {
    private const val SHELL = 2000

    @JvmStatic
    fun main(args: Array<String>) {
        if (args.size != 2 || args[0] != "-c") return fail("usage: ShellUser -c <command>")
        try {
            val extra = groups(File("/proc/self/status").readText()).filterNot(RootToShell::isShells)
            if (extra.isNotEmpty()) return fail("can't give up the groups ${extra.joinToString(" ")}")
            // On the thread that becomes the command: the kernel changes one thread's user at a time.
            Os.setgid(SHELL)
            Os.setuid(SHELL)
            val ids = listOf(Os.getuid(), Os.geteuid(), Os.getgid(), Os.getegid())
            if (ids.any { it != SHELL } || runCatching { Os.setuid(0) }.isSuccess) return fail("still not the shell user: $ids")
            Os.execv("/system/bin/sh", arrayOf("sh", "-c", args[1]))
        } catch (e: Exception) {
            fail("can't become the shell user: $e")
        }
    }

    /** The extra groups in `/proc/self/status`. */
    internal fun groups(status: String): List<Int> =
        status.lineSequence().firstOrNull { it.startsWith("Groups:") }?.removePrefix("Groups:")
            ?.trim()?.split(Regex("\\s+"))?.filter { it.isNotEmpty() }?.map { it.toInt() }
            ?: error("no groups in /proc/self/status")

    private fun fail(why: String) {
        System.err.println(why)
        exitProcess(1)
    }
}
