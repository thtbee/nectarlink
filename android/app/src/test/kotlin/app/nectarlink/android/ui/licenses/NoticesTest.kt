// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.licenses

import java.io.ByteArrayInputStream
import java.io.EOFException
import java.io.FilterInputStream
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** The Licenses page's list and texts, read as the build packs them. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = android.app.Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class NoticesTest {
    private val index = """
        {"entries":[
          {"part":"app","name":"NectarLink","version":"0.1.8","license":"GPL","url":"https://example.org","texts":[1,0]},
          {"part":"library","name":"net.java.dev.jna:jna","version":"5.19.1","license":"Apache-2.0","url":"","texts":[0]},
          {"part":"crate","name":"iroh","version":"1.3.0","license":"MIT","url":"","texts":[]},
          {"part":"crate","name":"iroh","version":"1.7.0","license":"MIT","url":"","texts":[1]}
        ],"texts":[[0,5],[6,3]]}
    """.trimIndent()

    @Test
    fun `an entry keeps its texts in their order`() {
        val notices = Notices.parse(index)
        assertEquals(listOf(TextPlace(6, 3), TextPlace(0, 5)), notices.of(NoticePart.APP).single().texts)
        assertEquals(listOf("1.3.0", "1.7.0"), notices.of(NoticePart.CRATE).map { it.version })
        assertEquals(listOf(TextPlace(6, 3)), notices.find("iroh", "1.7.0")?.texts)
        assertNull(notices.find("iroh", "2.0.0"))
        assertEquals(emptyList<Notice>(), notices.of(NoticePart.ASSET))
    }

    @Test
    fun `a text is found by its place in bytes, not letters`() {
        val file = "ü ©x\nabc\n".encodeToByteArray()
        val first = "ü ©x".encodeToByteArray().size
        assertEquals("ü ©x", ByteArrayInputStream(file).readText(TextPlace(0, first)))
        assertEquals("abc", ByteArrayInputStream(file).readText(TextPlace(first + 1, 3)))
    }

    @Test
    fun `a stream that skips and reads little at a time gives the same text`() {
        val slow = object : FilterInputStream(ByteArrayInputStream("0123456789".encodeToByteArray())) {
            private var calls = 0
            override fun skip(n: Long): Long = if (calls++ % 2 == 0) 0 else super.skip(1)
            override fun read(b: ByteArray, off: Int, len: Int): Int = super.read(b, off, minOf(len, 2))
        }
        assertEquals("56789", slow.readText(TextPlace(5, 5)))
    }

    @Test
    fun `a place past the end is an error, not a cut text`() {
        assertThrows(EOFException::class.java) { ByteArrayInputStream(ByteArray(4)).readText(TextPlace(2, 5)) }
        assertThrows(EOFException::class.java) { ByteArrayInputStream(ByteArray(4)).readText(TextPlace(9, 1)) }
    }

    @Test
    fun `the lines a paragraph was cut into are joined and everything else keeps its own`() {
        val text = """
            |                    GNU GENERAL PUBLIC LICENSE
            |                       Version 3, 29 June 2007
            |
            |  The GNU General Public License is a free, copyleft license for
            |software and other kinds of works.
            |
            |Copyright (c) 2011 The LibYuv Project Authors. All rights reserved.
            |Copyright (c) 2013 Somebody Else
            |
            |  * Redistributions of source code must retain the above
            |    copyright notice.
            |  * Neither the name of Google nor the names of its contributors may
            |  * be used.
            |======================================================================
            |After a ruler
        """.trimMargin()
        assertEquals(
            listOf(
                "GNU GENERAL PUBLIC LICENSE\nVersion 3, 29 June 2007",
                "The GNU General Public License is a free, copyleft license for software and other kinds of works.",
                "Copyright (c) 2011 The LibYuv Project Authors. All rights reserved.\nCopyright (c) 2013 Somebody Else",
                "* Redistributions of source code must retain the above copyright notice.\n" +
                    "* Neither the name of Google nor the names of its contributors may\n* be used.\n" +
                    "======================================================================\nAfter a ruler",
            ),
            paragraphs(text),
        )
        assertEquals(emptyList<String>(), paragraphs("\n \n"))
        assertEquals(listOf("one", "two"), paragraphs("one\r\n\r\ntwo\r\n"))
    }
}
