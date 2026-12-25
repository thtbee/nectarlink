// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.recorder

import java.io.File
import java.nio.ByteBuffer
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class AdtsFileTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val mono48 = AdtsFile.Format(48_000, 1)

    private fun written(vararg frames: ByteArray, format: AdtsFile.Format = mono48): File {
        val file = folder.newFile()
        AdtsWriter(file, format).use { out -> frames.forEach { out.write(ByteBuffer.wrap(it)) } }
        return file
    }

    @Test
    fun `the header says aac lc, the rate, the channels and the whole frame's size`() {
        assertArrayEquals(
            byteArrayOf(0xFF.toByte(), 0xF1.toByte(), 0x4C, 0x40, 0x26, 0x7F, 0xFC.toByte()),
            AdtsFile.header(300, mono48),
        )
        assertArrayEquals(byteArrayOf(0x11, 0x88.toByte()), AdtsFile.config(mono48))
    }

    @Test
    fun `frames come back as they were written`() {
        val frames = listOf(ByteArray(300) { it.toByte() }, ByteArray(1), ByteArray(2_000) { 7 })
        val file = written(*frames.toTypedArray())
        val read = mutableListOf<ByteArray>()
        val contents = AdtsFile.read(file) { bytes, size, _ -> read += bytes.copyOf(size) }
        assertEquals(AdtsFile.Contents(mono48, 3), contents)
        frames.zip(read).forEach { (a, b) -> assertArrayEquals(a, b) }
    }

    @Test
    fun `a file cut off in the middle keeps every whole frame`() {
        val file = written(ByteArray(300), ByteArray(300), ByteArray(300))
        for (cut in listOf(1, 299, 303)) {
            val short = folder.newFile()
            short.writeBytes(file.readBytes().let { it.copyOf(it.size - cut) })
            assertEquals("cut by $cut", 2L, AdtsFile.read(short)?.frames)
        }
    }

    @Test
    fun `nothing whole in it is no recording`() {
        assertNull(AdtsFile.read(folder.newFile()))
        assertNull(AdtsFile.read(folder.newFile().apply { writeBytes(ByteArray(500)) }))
    }

    @Test
    fun `its length is counted from its frames`() {
        val file = written(*Array(469) { ByteArray(10) })
        assertEquals(10_005L, AdtsFile.read(file)?.durationMs)
    }
}
