// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import app.nectarlink.android.elevated.InputServer.digitsToLong
import app.nectarlink.android.elevated.InputServer.reply

/**
 * The phone's messages, changed as the shell: marking a conversation read, one message
 * unread, and deleting a conversation or some of its messages. Never in the Play build,
 * where [InputServer] doesn't take the lines for it.
 */
internal object HelperSms {
    private val smsReadLock = Any()

    private val APP_OP_MODES = setOf("allow", "ignore", "deny", "default", "foreground")

    /**
     * The mode in `appops get` output (`WRITE_SMS: ignore`, or `No operations.`
     * for an op never changed, which is `default`), or null when it isn't one
     * of the modes `appops set` takes.
     */
    internal fun parseAppOpMode(output: String): String? {
        if (output.trim().startsWith("No operations")) return "default"
        val mode = Regex("""^\s*\w+:\s*(\w+)""").find(output)?.groupValues?.get(1)
        return mode?.takeIf { it in APP_OP_MODES }
    }

    /**
     * The commands that mark a conversation's received texts and picture messages
     * (every text in a group is one) read: allow the write, make it, put the app-op back to the mode it had (`previousMode`,
     * from [parseAppOpMode]).
     */
    internal fun smsReadCommands(thread: Long, previousMode: String): List<Array<String>> = listOf(
        arrayOf("appops", "set", "com.android.shell", "WRITE_SMS", "allow"),
        arrayOf(
            "content", "update", "--uri", "content://sms/inbox",
            "--bind", "read:i:1", "--bind", "seen:i:1",
            "--where", "thread_id=$thread AND read=0",
        ),
        arrayOf(
            "content", "update", "--uri", "content://mms/inbox",
            "--bind", "read:i:1", "--bind", "seen:i:1",
            "--where", "thread_id=$thread AND read=0",
        ),
        arrayOf("appops", "set", "com.android.shell", "WRITE_SMS", previousMode),
    )

    /** Texts (`sms`) and picture messages (`mms`) of a conversation, by their numbers in the phone's messages. */
    internal class SmsIds(val sms: List<Long>, val mms: List<Long>) {
        val isEmpty get() = sms.isEmpty() && mms.isEmpty()
    }

    /**
     * The messages a comma-separated list names (`sms:12,mms:7`, from the app, which checked
     * them), or null if anything in it isn't `sms:` or `mms:` and a number.
     */
    internal fun parseSmsIds(csv: String): SmsIds? {
        val sms = mutableListOf<Long>()
        val mms = mutableListOf<Long>()
        for (token in csv.split(',')) {
            val (kind, number) = token.split(':', limit = 2).takeIf { it.size == 2 } ?: return null
            val id = digitsToLong(number)?.takeIf { it > 0 } ?: return null
            when (kind) {
                "sms" -> sms += id
                "mms" -> mms += id
                else -> return null
            }
        }
        return SmsIds(sms, mms)
    }

    internal class SmsUnreadRequest(val seq: Long, val mms: Boolean, val id: Long)

    /** `<seq> sms|mms <id>`, or null when it's anything else. */
    internal fun parseSmsUnreadRequest(rest: String): SmsUnreadRequest? {
        val (seq, kind, id) = rest.trim().split(' ').takeIf { it.size == 3 } ?: return null
        return SmsUnreadRequest(
            digitsToLong(seq) ?: return null,
            when (kind) {
                "sms" -> false
                "mms" -> true
                else -> return null
            },
            digitsToLong(id)?.takeIf { it > 0 } ?: return null,
        )
    }

    /** What one deletion removes from a conversation. */
    internal sealed interface SmsDeleteTarget {
        /**
         * The whole conversation, but only what is dated up to [before] (ms), the newest message
         * the PC showed: a text that came since, which nobody saw, stays.
         */
        class Upto(val before: Long) : SmsDeleteTarget

        /** Only these messages of it. */
        class Only(val ids: SmsIds) : SmsDeleteTarget
    }

    internal class SmsDeleteRequest(val seq: Long, val thread: Long, val target: SmsDeleteTarget)

    /**
     * `<seq> <thread> @<ms>` (a whole conversation, only what is dated up to then: the newest the
     * PC showed) or `<seq> <thread> <sms:1,mms:2>` (some of its messages), or null when it's
     * anything else. A conversation without its date, or a list that doesn't parse, is nothing:
     * there is no unbounded delete.
     */
    internal fun parseSmsDeleteRequest(rest: String): SmsDeleteRequest? {
        val parts = rest.trim().split(' ')
        if (parts.size != 3) return null
        val seq = digitsToLong(parts[0]) ?: return null
        val thread = digitsToLong(parts[1])?.takeIf { it > 0 } ?: return null
        val last = parts[2]
        if (last.startsWith("@")) {
            val before = digitsToLong(last.substring(1))?.takeIf { it > 0 } ?: return null
            return SmsDeleteRequest(seq, thread, SmsDeleteTarget.Upto(before))
        }
        val ids = parseSmsIds(last)?.takeIf { !it.isEmpty } ?: return null
        return SmsDeleteRequest(seq, thread, SmsDeleteTarget.Only(ids))
    }

    /**
     * The commands that mark one received message unread: the same allow, change and put back as
     * [smsReadCommands], on a text (`content://sms/<id>`) or a picture message (`content://mms/<id>`).
     */
    internal fun smsUnreadCommands(mms: Boolean, id: Long, previousMode: String): List<Array<String>> = listOf(
        arrayOf("appops", "set", "com.android.shell", "WRITE_SMS", "allow"),
        arrayOf(
            "content", "update", "--uri", "content://${if (mms) "mms" else "sms"}/$id",
            "--bind", "read:i:0",
        ),
        arrayOf("appops", "set", "com.android.shell", "WRITE_SMS", previousMode),
    )

    /** What reads back whether a message is still unread (see [parseReadFlag]). */
    internal fun smsUnreadCheck(mms: Boolean, id: Long): Array<String> =
        arrayOf("content", "query", "--uri", "content://${if (mms) "mms" else "sms"}/$id", "--projection", "read")

    /** The `read` column in `content query` output (`Row: 0 read=0`), or null when it isn't there. */
    internal fun parseReadFlag(output: String): Int? =
        Regex("""\bread=(\d+)""").find(output)?.groupValues?.get(1)?.toIntOrNull()

    /**
     * The latest date a whole-conversation deletion takes in [store], from [before] (ms). The
     * phone's conversation list keeps its date to the second, rounded down, while a text keeps
     * its own milliseconds, so the newest text the PC showed is usually a little later than the
     * date it was given: the bound is the end of that second. Picture messages are dated in
     * seconds.
     */
    internal fun smsDateBound(store: String, before: Long): Long =
        if (store == "mms") before / 1000 else before / 1000 * 1000 + 999

    /**
     * The selection of a deletion in a store: the messages [ids] of a conversation, or the whole
     * conversation up to the date it was given (see [smsDateBound]). The thread's number scopes
     * both, and there is no selection without a bound.
     */
    private fun smsDeleteWhere(store: String, thread: Long, target: SmsDeleteTarget, ids: List<Long>): String =
        when (target) {
            is SmsDeleteTarget.Only -> "thread_id=$thread AND _id IN (${ids.joinToString(",")})"
            is SmsDeleteTarget.Upto -> "thread_id=$thread AND date<=${smsDateBound(store, target.before)}"
        }

    /** The stores a deletion touches, with the numbers it names in each (none for a whole conversation). */
    private fun smsDeleteStores(target: SmsDeleteTarget): List<Pair<String, List<Long>>> = when (target) {
        is SmsDeleteTarget.Upto -> listOf("sms" to emptyList(), "mms" to emptyList())
        is SmsDeleteTarget.Only -> listOf("sms" to target.ids.sms, "mms" to target.ids.mms).filter { it.second.isNotEmpty() }
    }

    /**
     * The commands that delete a conversation, or only some of its messages: the same allow,
     * change and put back as [smsReadCommands]. Texts and picture messages are two stores.
     */
    internal fun smsDeleteCommands(thread: Long, target: SmsDeleteTarget, previousMode: String): List<Array<String>> =
        listOf(arrayOf("appops", "set", "com.android.shell", "WRITE_SMS", "allow")) +
            smsDeleteStores(target).map { (store, ids) ->
                arrayOf("content", "delete", "--uri", "content://$store", "--where", smsDeleteWhere(store, thread, target, ids))
            } +
            listOf(arrayOf("appops", "set", "com.android.shell", "WRITE_SMS", previousMode))

    /** What lists the messages a deletion should have removed (see [parseRowCount]), per store. */
    internal fun smsDeleteChecks(thread: Long, target: SmsDeleteTarget): List<Array<String>> =
        smsDeleteStores(target).map { (store, ids) ->
            arrayOf(
                "content", "query", "--uri", "content://$store", "--projection", "_id",
                "--where", smsDeleteWhere(store, thread, target, ids),
            )
        }

    /** How many rows `content query` printed, or null when its output isn't a result at all. */
    internal fun parseRowCount(output: String): Int? {
        val rows = output.lineSequence().count { it.startsWith("Row:") }
        return if (rows > 0 || output.trim().startsWith("No result found")) rows else null
    }

    /**
     * Runs the commands [build] makes (from the mode the SMS write app-op had) as the one
     * change the phone's messages take from the shell. The phone's messages only take writes
     * from the default SMS app, and drop the shell's silently while its SMS write app-op is
     * `ignore` (the default): allowed for the one change, then back to the mode it had, even
     * when a command fails. One at a time. False when a command couldn't be run.
     */
    private fun writeSms(build: (String) -> List<Array<String>>): Boolean = synchronized(smsReadLock) {
        // A mode that can't be read is put back as `default`, as it
        // is unless something changed it.
        val previous = capture(arrayOf("appops", "get", "com.android.shell", "WRITE_SMS"))?.let(::parseAppOpMode) ?: "default"
        val commands = build(previous)
        var ran = true
        try {
            for (cmd in commands.dropLast(1)) {
                ran = runCatching { Runtime.getRuntime().exec(cmd).waitFor() }.isSuccess && ran
            }
        } finally {
            runCatching { Runtime.getRuntime().exec(commands.last()).waitFor() }
        }
        ran
    }

    /** What a command prints (errors too), or null when it can't be run. */
    private fun capture(cmd: Array<String>): String? = runCatching {
        val proc = ProcessBuilder(*cmd).redirectErrorStream(true).start()
        val out = proc.inputStream.bufferedReader().readText()
        proc.waitFor()
        out
    }.getOrNull()

    /**
     * Marks a conversation's received texts read, off this thread, which carries input.
     */
    internal fun markSmsRead(thread: Long) {
        Thread { writeSms { previous -> smsReadCommands(thread, previous) } }.start()
    }

    /**
     * Marks one received message unread, and tells the app how it went (`SW <seq> ok|fail`):
     * ok only when the message reads back unread, because the phone's messages ignore a
     * write they don't take without saying so.
     */
    internal fun markSmsUnread(seq: Long, mms: Boolean, id: Long) {
        Thread {
            val ok = writeSms { previous -> smsUnreadCommands(mms, id, previous) } &&
                capture(smsUnreadCheck(mms, id))?.let(::parseReadFlag) == 0
            reply("SW $seq ${if (ok) "ok" else "fail"}")
        }.start()
    }

    /**
     * Deletes a conversation up to a date, or some of its messages, and tells the app how it
     * went (`SW <seq> ok|fail`): ok only when nothing of it reads back.
     */
    internal fun deleteSms(seq: Long, thread: Long, target: SmsDeleteTarget) {
        Thread {
            val ok = writeSms { previous -> smsDeleteCommands(thread, target, previous) } &&
                smsDeleteChecks(thread, target).all { capture(it)?.let(::parseRowCount) == 0 }
            reply("SW $seq ${if (ok) "ok" else "fail"}")
        }.start()
    }
}
