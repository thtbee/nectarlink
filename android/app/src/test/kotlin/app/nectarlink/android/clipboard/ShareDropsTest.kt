// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.clipboard

import app.nectarlink.android.clipboard.ShareDrops.Item
import app.nectarlink.android.clipboard.ShareDrops.Plan
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ShareDropsTest {

    private fun item(
        uri: String? = null,
        readable: Boolean = true,
        text: String? = null,
        html: String? = null,
    ): Item<String>? = ShareDrops.item(
        uri = uri,
        scheme = uri?.substringBefore(':', missingDelimiterValue = ""),
        uriText = uri,
        readable = readable,
        text = text,
        html = html,
    )

    @Test
    fun `accepts text, pictures and files but not an intent alone`() {
        assertTrue(ShareDrops.accepts(listOf("text/plain")))
        assertTrue(ShareDrops.accepts(listOf("image/jpeg")))
        assertTrue(ShareDrops.accepts(listOf("application/pdf", "text/vnd.android.intent")))
        assertFalse(ShareDrops.accepts(listOf("text/vnd.android.intent")))
        assertFalse(ShareDrops.accepts(listOf("TEXT/VND.ANDROID.INTENT")))
        assertFalse(ShareDrops.accepts(listOf("", " ")))
        assertFalse(ShareDrops.accepts(emptyList()))
    }

    @Test
    fun `a readable content uri is a stream`() {
        assertEquals(Item<String>(stream = "content://media/external/images/1"), item("content://media/external/images/1"))
        assertEquals(Item<String>(stream = "CONTENT://x/1"), item("CONTENT://x/1"))
    }

    @Test
    fun `an unreadable content uri falls back to its text, or is nothing`() {
        assertNull(item("content://other/secret", readable = false))
        assertEquals(
            Item<String>(text = "Caption"),
            item("content://other/secret", readable = false, text = "Caption"),
        )
    }

    @Test
    fun `a web or map link given only as a uri goes as text`() {
        assertEquals(Item<String>(text = "https://example.com/a"), item("https://example.com/a"))
        assertEquals(Item<String>(text = "http://example.com"), item("http://example.com"))
        assertEquals(Item<String>(text = "geo:0,0?q=Paris"), item("geo:0,0?q=Paris"))
    }

    @Test
    fun `a link's own text wins over its uri`() {
        assertEquals(
            Item<String>(text = "Example page https://example.com"),
            item("https://example.com", text = "Example page https://example.com"),
        )
    }

    @Test
    fun `file paths and other schemes are nothing without text`() {
        assertNull(item("file:///sdcard/Download/a.pdf"))
        assertNull(item("intent://scan/#Intent;end"))
        assertNull(item("javascript:alert(1)"))
    }

    @Test
    fun `blank text is nothing and blank html is dropped`() {
        assertNull(item(text = "   \n"))
        assertNull(item())
        assertEquals(Item<String>(text = "Hi", html = null), item(text = "Hi", html = " "))
        assertEquals(Item<String>(text = "Hi", html = "<b>Hi</b>"), item(text = "Hi", html = "<b>Hi</b>"))
    }

    @Test
    fun `streams win over text and repeats are sent once`() {
        val plan = ShareDrops.plan(
            listOf(
                Item<String>(text = "A caption"),
                Item(stream = "content://a/1"),
                Item(stream = "content://a/2"),
                Item(stream = "content://a/1"),
            ),
        )
        assertEquals(Plan.Files(listOf("content://a/1", "content://a/2")), plan)
    }

    @Test
    fun `one stream is one file`() {
        assertEquals(Plan.Files(listOf("content://a/1")), ShareDrops.plan(listOf(Item(stream = "content://a/1"))))
    }

    @Test
    fun `texts go one per line, with html only from a single item`() {
        assertEquals(
            Plan.Text("first\nsecond", null),
            ShareDrops.plan(listOf(Item<String>(text = "first", html = "<p>first</p>"), Item<String>(text = "second"))),
        )
        assertEquals(
            Plan.Text("only", "<p>only</p>"),
            ShareDrops.plan(listOf(Item<String>(text = "only", html = "<p>only</p>"))),
        )
    }

    @Test
    fun `nothing to send is null`() {
        assertNull(ShareDrops.plan(emptyList<Item<String>>()))
        assertNull(ShareDrops.plan(listOf(Item<String>(text = " "))))
    }

    @Test
    fun `selected text is sent as it is unless blank`() {
        assertEquals("  hello  ", ShareDrops.selectedText("  hello  "))
        assertEquals("https://example.com", ShareDrops.selectedText(StringBuilder("https://example.com")))
        assertNull(ShareDrops.selectedText(null))
        assertNull(ShareDrops.selectedText(""))
        assertNull(ShareDrops.selectedText(" \t\n"))
    }

    private data class Pc(val name: String, val online: Boolean)

    @Test
    fun `the known target is the chat's device first`() {
        val chat = Pc("Laptop", online = false)
        val desk = Pc("Desk", online = true)
        assertEquals(chat, ShareDrops.knownTarget(chat, listOf(chat, desk)) { it.online })
    }

    @Test
    fun `the known target is the only connected device, or the only paired one`() {
        val desk = Pc("Desk", online = true)
        val laptop = Pc("Laptop", online = false)
        assertEquals(desk, ShareDrops.knownTarget(null, listOf(desk, laptop)) { it.online })
        assertEquals(laptop, ShareDrops.knownTarget(null, listOf(laptop)) { it.online })
    }

    @Test
    fun `no known target when the user picks or nothing is paired`() {
        val desk = Pc("Desk", online = true)
        val tower = Pc("Tower", online = true)
        val laptop = Pc("Laptop", online = false)
        val mini = Pc("Mini", online = false)
        assertNull(ShareDrops.knownTarget(null, listOf(desk, tower, laptop)) { it.online })
        assertNull(ShareDrops.knownTarget(null, listOf(laptop, mini)) { it.online })
        assertNull(ShareDrops.knownTarget(null, emptyList<Pc>()) { it.online })
    }
}
