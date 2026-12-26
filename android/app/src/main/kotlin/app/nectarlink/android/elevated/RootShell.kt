// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

/**
 * How Elevated asks a root manager (Magisk, KernelSU, APatch) for the shell user, and what its
 * answers mean (#1250). Root only starts the helper: it runs as the shell user, as through
 * Wireless debugging, with the shell user's groups where the root manager can give them. A root
 * manager that can't switch to that user isn't used, rather than run the helper as root.
 *
 * The `su` forms are tried best first, and each try is logged with what it gave back, so a
 * report says which form a root manager took and why the others failed.
 */
internal object RootShell {
    /** The shell user, which the helper runs as however it's started. */
    const val SHELL_UID = "2000"

    /**
     * The shell user's groups as adbd gives them: input, log, adb, storage, Bluetooth, inet
     * (sockets), network stats, readproc, uhid (gamepads) and readtracefs.
     */
    val SHELL_GROUPS = listOf(1004, 1007, 1011, 1015, 1028, 1078, 1079, 3001, 3002, 3003, 3006, 3009, 3011, 3012)

    /** On many phones Android lets only this group open sockets, the helper's included. */
    const val INET_GROUP = "3003"

    /** Where root managers put `su` when it isn't on the app's PATH. */
    val SU_PATHS = listOf(
        "/system/bin/su",
        "/system/xbin/su",
        "/sbin/su",
        "/debug_ramdisk/su",
        "/data/adb/ksu/bin/su",
        "/data/adb/ap/bin/su",
    )

    /**
     * Prints who a command runs as. Marked, so a warning the root manager or the shell prints
     * can't be taken for the answer.
     */
    const val WHO_AM_I = "echo \"nl-uid:\$(id -u)\"; echo \"nl-groups:\$(id -G)\""

    /** A way to ask `su` for the shell user, best first. */
    enum class Form(val label: String) {
        /** With the shell user's groups: Magisk 26 and newer, and KernelSU. */
        WithGroups("su -g 2000 -G … 2000"),

        /** The user alone: older Magisk and others, which give it no groups at all. */
        Plain("su 2000"),
    }

    /** `su`'s arguments for [form], with [binary] as `su`. The command follows as `-c <command>`. */
    fun args(binary: String, form: Form): List<String> = when (form) {
        Form.WithGroups -> listOf(binary, "-g", SHELL_UID) + SHELL_GROUPS.flatMap { listOf("-G", it.toString()) } + SHELL_UID
        Form.Plain -> listOf(binary, SHELL_UID)
    }

    /** The `su` binaries to try: the one on the PATH first, then those of [SU_PATHS] that [exists]. */
    fun binaries(exists: (String) -> Boolean): List<String> = listOf("su") + SU_PATHS.filter(exists)

    /** What one `su` run gave back: its exit code (null when it didn't end in time) and its output. */
    data class Answer(val exit: Int?, val out: String, val err: String)

    /** What asking for the shell user through [su] ([form]) gave: who the command ran as, or why it didn't. */
    data class Probe(val form: Form, val su: List<String>, val uid: String?, val groups: List<String>, val why: String) {
        /** Ran as the shell user, with the group that opens sockets. */
        val settled: Boolean get() = uid == SHELL_UID && INET_GROUP in groups

        override fun toString() = "${su.first()} (${form.label}): $why"
    }

    /** Reads [answer] to [WHO_AM_I] through [su]; null [answer] when `su` couldn't be run at all. */
    fun probe(form: Form, su: List<String>, answer: Answer?): Probe {
        if (answer == null) return Probe(form, su, null, emptyList(), "couldn't be run")
        val exit = answer.exit
            ?: return Probe(form, su, null, emptyList(), firstLine(answer.err).ifEmpty { "no answer in time (root not allowed yet?)" })
        val lines = answer.out.lineSequence().map { it.trim() }
        val uid = lines.firstOrNull { it.startsWith(UID_MARK) }?.removePrefix(UID_MARK)?.trim()?.takeIf { it.isNotEmpty() }
        val groups = lines.firstOrNull { it.startsWith(GROUPS_MARK) }?.removePrefix(GROUPS_MARK)
            ?.trim()?.split(Regex("\\s+"))?.filter { it.isNotEmpty() }.orEmpty()
        val why = when {
            exit != 0 -> "exit $exit: ${firstLine(answer.err).ifEmpty { firstLine(answer.out) }.ifEmpty { "nothing said" }}"
            uid == null -> "ran, but said ${firstLine(answer.out).ifEmpty { "nothing" }}"
            uid != SHELL_UID -> "ran as uid $uid, not the shell user"
            INET_GROUP !in groups -> "the shell user, but without its groups (${groups.joinToString(" ").ifEmpty { "none" }})"
            else -> "the shell user with its groups"
        }
        return if (exit != 0) Probe(form, su, null, emptyList(), why) else Probe(form, su, uid, groups, why)
    }

    /** What to start the helper with, or why root can't. */
    sealed interface Choice {
        /** Start through [su]; [inet] is false when it gives the shell user no groups. */
        data class Use(val form: Form, val su: List<String>, val inet: Boolean) : Choice

        /** Root ran the command, but as [uid] rather than the shell user. */
        data class NotShell(val uid: String) : Choice

        /** Root didn't run it: not allowed, nobody answered the root manager's prompt in time, or no `su` to run. */
        data object NotAllowed : Choice
    }

    /** The best of [probes]: the shell user with its groups, then without, else why not. */
    fun choose(probes: List<Probe>): Choice {
        val shell = probes.firstOrNull { it.settled } ?: probes.firstOrNull { it.uid == SHELL_UID }
        if (shell != null) return Choice.Use(shell.form, shell.su, inet = INET_GROUP in shell.groups)
        probes.firstNotNullOfOrNull { it.uid }?.let { return Choice.NotShell(it) }
        return Choice.NotAllowed
    }

    /**
     * Asks for the shell user through each form on the first of [binaries] that runs, through
     * [run] (`su`'s arguments to its answer to [WHO_AM_I], null when it couldn't be run). Stops
     * at a form that gives the shell user with its groups, and after a try that got no answer
     * in time: asking again would put the root manager's prompt up again. Another copy of `su`
     * is tried only when one couldn't be run at all; they're the same root manager otherwise.
     * Returns the choice and every try, for the log.
     */
    fun find(binaries: List<String>, run: (List<String>) -> Answer?): Pair<Choice, List<Probe>> {
        val probes = mutableListOf<Probe>()
        for (binary in binaries) {
            var ran = false
            for (form in Form.entries) {
                val su = args(binary, form)
                val answer = run(su)
                probes += probe(form, su, answer)
                if (answer == null) continue
                ran = true
                if (probes.last().settled || answer.exit == null) break
            }
            if (ran) break
        }
        return choose(probes) to probes
    }

    /**
     * Whether the helper, started through a `su` that gives no groups ([inet] false), stopped
     * because it couldn't open its socket: what the root manager is missing, not root itself.
     */
    fun missingGroups(said: List<String>, inet: Boolean): Boolean =
        !inet && said.any { it.trim().startsWith(CANT_LISTEN) }

    /** How the helper says it couldn't open its socket ([InputServer.main]). */
    const val CANT_LISTEN = "can't listen"

    private const val UID_MARK = "nl-uid:"
    private const val GROUPS_MARK = "nl-groups:"

    private fun firstLine(text: String) = text.lineSequence().map { it.trim() }.firstOrNull { it.isNotEmpty() }.orEmpty()
}
