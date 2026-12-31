// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
    private const val OUR_FRAMES = 3
    private const val FALLBACK_FRAMES = 5
    private const val MAX_LOCATION = 200
    private const val BACKGROUND = "in the background"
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
     * own code, or the top five main-thread frames when none of them is ours
     * (so framework-level hangs stay visible instead of collapsing to a single
     * frame, #1482). Whole frames only within [MAX_LOCATION]. Null without frames.
     */
    fun location(frames: List<String>): String? {
        if (frames.isEmpty()) return null
        val ours = frames.filter { it.startsWith("app.nectarlink.") }.distinct().take(OUR_FRAMES)
        val chosen = ours.ifEmpty { frames.distinct().take(FALLBACK_FRAMES) }
        var text = chosen.first()
        for (frame in chosen.drop(1)) {
            val longer = "$text < $frame"
            if (longer.length > MAX_LOCATION) break
            text = longer
        }
        return text
    }

    /**
     * What timed out, from Android's reason (the exit's description or the
     * dump's `Subject:`), as one of a few fixed phrases: the reason itself
     * names windows, intents and components that can hold user text.
     */
    fun kind(reason: String?): String? {
        val text = reason?.trim()?.lowercase(Locale.ROOT)
        if (text.isNullOrEmpty()) return null
        // Contained rather than leading: some phones put their own words first
        // ("user request after error: ...").
        return when {
            "does not have a focused window" in text || "no window has focus" in text -> "no focused window"
            "input dispatching timed out" in text -> inputKind(text)
            "broadcast of" in text -> "broadcast"
            "startforegroundservice" in text || "foreground service" in text -> "foreground service"
            "executing service" in text -> "service"
            "contentprovider" in text || "content provider" in text -> "content provider"
            "onstartjob" in text || "onstopjob" in text -> "job"
            "failed to complete startup" in text -> "startup"
            // Android ends an app that isn't on screen without asking, and says only this:
            // nobody saw it freeze. Before Android 12 the dump doesn't say more (#1764).
            text == "bg anr" -> BACKGROUND
            else -> "other"
        }
    }

    /**
     * Picks the more specific kind from Android's exit [description] and the
     * trace dump's [subject]: some builds put only the broad reason in
     * [description] ("Input dispatching timed out") and the sub-reason in the
     * dump's `Subject:` line.
     */
    fun kind(description: String?, subject: String?): String? {
        val fromDescription = kind(description)
        val fromSubject = kind(subject)
        return when {
            fromDescription == null -> fromSubject
            fromSubject == null -> fromDescription
            specificity(fromSubject) > specificity(fromDescription) -> fromSubject
            else -> fromDescription
        }
    }

    private fun inputKind(text: String): String = when {
        "input channel is full" in text -> "input: channel full"
        "input channel is not registered" in text -> "input: channel unregistered"
        "window is paused" in text || "application is paused" in text -> "input: window paused"
        "for motionevent" in text || "non-key event" in text -> "input: motion event"
        "for keyevent" in text || "send key event" in text -> "input: key event"
        "for focusevent" in text -> "input: focus event"
        "is not responding" in text -> "input: window not responding"
        "waiting because" in text || "waiting to send" in text -> "input: waiting"
        else -> "input"
    }

    private fun specificity(kind: String): Int = when (kind) {
        "other" -> 0
        BACKGROUND, "input" -> 1
        else -> 2
    }

    /** The record's message: "not responding", with what timed out when Android said. */
    fun message(kind: String?): String = if (kind == null) "not responding" else "not responding ($kind)"
}
