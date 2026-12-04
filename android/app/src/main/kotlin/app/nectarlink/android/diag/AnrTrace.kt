// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.diag

import java.util.Locale

/**
 * Where the app hung when Android said it wasn't responding (#946), from the
 * stack dump Android keeps with the exit record
 * (`ApplicationExitInfo.getTraceInputStream()` for `REASON_ANR`, Android 11+):
 * only the main thread's frames, as class and method names, and what kind of
 * wait timed out. Locks, other threads, file names and the reason's own text
 * stay out, since they can name things outside NectarLink's code.
 */
internal object AnrTrace {
    /** What a dump says: the main thread's frames, innermost first, and its `Subject:` line. */
    data class Dump(val frames: List<String>, val subject: String?)

    private const val MAX_FRAMES = 64
    private val FRAME = Regex("""^\s+at ([^\s(]+)\(""")

    /**
     * Reads [lines] of a dump up to the end of the main thread's stack, so a
     * long dump is never read whole. Frames are `class.method`.
     */
    fun read(lines: Sequence<String>): Dump {
        var subject: String? = null
        val frames = ArrayList<String>()
        var inMain = false
        for (line in lines) {
            if (inMain) {
                if (line.isBlank() || line.startsWith("\"")) break
                FRAME.find(line)?.let { if (frames.size < MAX_FRAMES) frames += it.groupValues[1] }
                continue
            }
            if (subject == null && line.startsWith("Subject: ")) subject = line.removePrefix("Subject: ")
            if (line.startsWith("\"main\" ")) inMain = true
        }
        return Dump(frames, subject)
    }

    /**
     * Where, as a crash record says it: the top three frames in NectarLink's
     * own code, or the top frame when none of them is ours (the main thread
     * idle, or stuck inside Android). Null without frames.
     */
    fun location(frames: List<String>): String? {
        if (frames.isEmpty()) return null
        val ours = frames.filter { it.startsWith("app.nectarlink.") }.distinct().take(3)
        return ours.ifEmpty { frames.take(1) }.joinToString(" < ")
    }

    /**
     * What timed out, from Android's reason (the exit's description or the
     * dump's `Subject:`), as one of a few fixed words: the reason itself
     * names windows, intents and components.
     */
    fun kind(reason: String?): String? {
        val text = reason?.trim()?.lowercase(Locale.ROOT)
        if (text.isNullOrEmpty()) return null
        // Contained rather than leading: some phones put their own words first
        // ("user request after error: ...").
        return when {
            "input dispatching timed out" in text -> "input"
            "broadcast of" in text -> "broadcast"
            "startforegroundservice" in text || "foreground service" in text -> "foreground service"
            "executing service" in text -> "service"
            "contentprovider" in text || "content provider" in text -> "content provider"
            "onstartjob" in text || "onstopjob" in text -> "job"
            else -> "other"
        }
    }

    /** The record's message: "not responding", with what timed out when Android said. */
    fun message(kind: String?): String = if (kind == null) "not responding" else "not responding ($kind)"
}
