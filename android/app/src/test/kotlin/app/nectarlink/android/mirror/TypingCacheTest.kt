// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** Assist's typing cache, as the field reports what it holds after each edit. */
class TypingCacheTest {
    private val name = "name field"
    private val password = "password field"

    /** Types [typed] into [field] the way InputService does: from the cache when it lags. */
    private fun TypingCache.type(field: Any, rawText: String, rawCursor: Int, typed: String, now: Long): String {
        val lag = lagging(field, rawText, now)
        val text = lag?.text ?: rawText
        val cursor = lag?.cursor ?: rawCursor
        val after = text.substring(0, cursor) + typed + text.substring(cursor)
        remember(field, text, after, cursor + typed.length, now)
        return after
    }

    @Test
    fun `a field that still shows its old text keeps the letters just typed`() {
        val cache = TypingCache()
        assertEquals("a", cache.type(name, "", 0, "a", now = 0))
        // The field hasn't caught up with "a" yet, then not with "ab".
        assertEquals("ab", cache.type(name, "", 0, "b", now = 100))
        assertEquals("abc", cache.type(name, "a", 1, "c", now = 200))
    }

    @Test
    fun `typing after Tab doesn't carry the last field's text along`() {
        val cache = TypingCache()
        cache.type(name, "", 0, "alice", now = 0)
        // A different field within the lag window: its own (empty) text wins.
        assertNull(cache.lagging(password, "", now = 100))
        assertEquals("p", cache.type(password, "", 0, "p", now = 100))
    }

    @Test
    fun `a sent message doesn't come back once the cache is dropped`() {
        val cache = TypingCache()
        cache.type(name, "", 0, "o", now = 0)
        cache.type(name, "o", 1, "k", now = 100)
        // Enter or Send clears it; the app empties the box.
        cache.clear()
        assertEquals("n", cache.type(name, "", 0, "n", now = 200))
    }

    @Test
    fun `letters another path typed between two accents stay`() {
        val cache = TypingCache()
        assertEquals("é", cache.type(name, "", 0, "é", now = 0))
        // The helper typed "t": the field shows a text this burst never made.
        assertNull(cache.lagging(name, "ét", now = 150))
        assertEquals("été", cache.type(name, "ét", 2, "é", now = 150))
    }

    @Test
    fun `an old cache gives way to the field`() {
        val cache = TypingCache()
        cache.type(name, "", 0, "a", now = 0)
        assertNull(cache.lagging(name, "", now = TypingCache.FRESH_MS))
        // And it stays dropped, even back inside the window.
        assertNull(cache.lagging(name, "", now = 1))
    }

    @Test
    fun `a field showing the typed text needs no cache`() {
        val cache = TypingCache()
        cache.type(name, "", 0, "a", now = 0)
        assertNull(cache.lagging(name, "a", now = 50))
        assertEquals(1, cache.cursorFor(name, "a"))
        assertNull(cache.cursorFor(password, "a"))
        assertNull(cache.cursorFor(name, "b"))
    }

    @Test
    fun `a lagging field gets the cached cursor even at the start`() {
        val cache = TypingCache()
        cache.remember(name, "ab", "b", 0, now = 0)
        assertEquals(TypingCache.Typed("b", 0), cache.lagging(name, "ab", now = 50))
    }

    @Test
    fun `only recent texts count as lag`() {
        val cache = TypingCache()
        var raw = ""
        for (i in 0 until TypingCache.MAX_BURST + 4) {
            raw = cache.type(name, raw, raw.length, "x", now = i * 10L)
        }
        // The empty field the burst began with is long gone from it.
        assertNull(cache.lagging(name, "", now = 200))
    }
}
