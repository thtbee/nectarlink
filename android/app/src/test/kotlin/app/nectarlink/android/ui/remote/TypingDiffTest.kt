// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import org.junit.Assert.assertEquals
import org.junit.Test

class TypingDiffTest {
    @Test
    fun aKeyTypedIsSentAsItself() {
        assertEquals(TypingDiff(0, "a"), typingDiff("", "a"))
        assertEquals(TypingDiff(0, "%"), typingDiff("50", "50%"))
    }

    @Test
    fun symbolsInARowEachArrive() {
        assertEquals(TypingDiff(0, "%"), typingDiff("5%", "5%%"))
    }

    @Test
    fun backspaceDeletesOneCharacter() {
        assertEquals(TypingDiff(1, ""), typingDiff("hello", "hell"))
    }

    @Test
    fun anAutocorrectedWordIsDeletedAndRetyped() {
        assertEquals(TypingDiff(2, "he "), typingDiff("teh", "the "))
        // Only what differs goes: "anyt" stays, "ing" becomes "hing ".
        assertEquals(TypingDiff(3, "hing "), typingDiff("is anyting", "is anything "))
    }

    @Test
    fun deletingWordsInTheMiddleRetypesWhatFollows() {
        assertEquals(TypingDiff(12, "is fine"), typingDiff("this part is fine", "this is fine"))
    }

    @Test
    fun aPastedOrSuggestedChunkIsSentWhole() {
        assertEquals(TypingDiff(0, "world"), typingDiff("hello ", "hello world"))
    }

    @Test
    fun anEmojiIsOneCharacterToDeleteAndIsNeverSplit() {
        val grin = "😀"
        val cry = "😢"
        assertEquals(TypingDiff(1, ""), typingDiff("hi$grin", "hi"))
        // Emoji that share their first half: replace the whole emoji.
        assertEquals(TypingDiff(1, cry), typingDiff("hi$grin", "hi$cry"))
    }

    @Test
    fun noChangeSendsNothing() {
        assertEquals(TypingDiff(0, ""), typingDiff("same", "same"))
    }

    private fun keysFor(old: String, new: String): List<String> {
        val diff = typingDiff(typedOnPc(old), typedOnPc(new))
        val keys = MutableList(diff.backspaces) { "<back>" }
        typeLines(diff.added, type = { keys += it }, enter = { keys += "<enter>" })
        return keys
    }

    @Test
    fun aLineBreakIsEnterAndOneBackspaceTakesItBack() {
        assertEquals(listOf("hello", "<enter>", "world"), keysFor("", "hello\nworld"))
        assertEquals(listOf("<enter>"), keysFor("hello", "hello\n"))
        assertEquals(listOf("one", "<enter>", "<enter>", "two", "<enter>"), keysFor("", "one\n\ntwo\n"))
        assertEquals(listOf("<back>", "<back>"), keysFor("hello\nw", "hello"))
        // Voice typing that changes its mind across the line break.
        assertEquals(listOf("<back>", "<back>", "<back>", " we"), keysFor("hello\nwe", "hello we"))
    }

    @Test
    fun whatNeverGoesToThePcIsntTakenBackThere() {
        // Copied on Windows: one line break, not two.
        assertEquals(listOf("a", "<enter>", "b"), keysFor("", "a\r\nb"))
        assertEquals(listOf("<back>", "<back>"), keysFor("a\r\nb", "a"))
        assertEquals(listOf("a b"), keysFor("", "a\tb\u0007"))
        assertEquals(listOf("<back>", "<back>"), keysFor("a\tb\u0007", "a"))
        assertEquals(emptyList<String>(), keysFor("a", "a\u0007"))
    }
}
