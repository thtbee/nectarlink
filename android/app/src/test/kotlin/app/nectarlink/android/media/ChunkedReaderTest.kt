// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.media

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import java.io.IOException
import java.util.Collections
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

class ChunkedReaderTest {
    private val chunk = ChunkedReader.CHUNK.toInt()
    private val file = ByteArray(chunk * 5 + 1234) { (it % 251).toByte() }

    /** Reads from [file], recording each read's offset. */
    private class Pc(private val file: ByteArray) {
        val reads: MutableList<Long> = Collections.synchronizedList(mutableListOf())
        @Volatile var failing = false

        fun read(offset: Long, length: Long): ByteArray {
            reads += offset
            if (failing) throw IllegalStateException("offline")
            val from = offset.toInt().coerceAtMost(file.size)
            return file.copyOfRange(from, (from + length.toInt()).coerceAtMost(file.size))
        }
    }

    private fun readAll(reader: ChunkedReader, at: Long, size: Int): ByteArray {
        val out = ByteArray(size)
        var done = 0
        while (done < size) {
            val n = reader.readAt(at + done, out, done, size - done)
            if (n < 0) break
            done += n
        }
        return out.copyOf(done)
    }

    @Test
    fun readsComeBackAsTheFileIsAcrossPieces() {
        val pc = Pc(file)
        val reader = ChunkedReader(file.size.toLong(), pc::read)
        // Across a piece's end, and the file's.
        val at = chunk - 100L
        assertArrayEquals(file.copyOfRange(at.toInt(), at.toInt() + 300), readAll(reader, at, 300))
        val tail = file.size - 50L
        assertArrayEquals(file.copyOfRange(tail.toInt(), file.size), readAll(reader, tail, 500))
        assertEquals(-1, reader.readAt(file.size.toLong(), ByteArray(10), 0, 10))
        reader.close()
    }

    @Test
    fun piecesAheadAreReadAndAPieceIsReadOnce() {
        val pc = Pc(file)
        val reader = ChunkedReader(file.size.toLong(), pc::read)
        readAll(reader, 0, 10)
        readAll(reader, 20, 10)
        // Read ahead lands soon after.
        val deadline = System.currentTimeMillis() + 5_000
        while (pc.reads.size < 4 && System.currentTimeMillis() < deadline) Thread.sleep(10)
        assertEquals(listOf(0L, chunk.toLong(), 2L * chunk, 3L * chunk), pc.reads.sorted())
        reader.close()
    }

    @Test
    fun aFailedPieceIsReadAgainNextTime() {
        val pc = Pc(file)
        val reader = ChunkedReader(file.size.toLong(), pc::read)
        pc.failing = true
        try {
            reader.readAt(0, ByteArray(10), 0, 10)
            fail("a failed read says so")
        } catch (_: IOException) {
        }
        pc.failing = false
        assertArrayEquals(file.copyOfRange(0, 10), readAll(reader, 0, 10))
        reader.close()
    }

    @Test
    fun closingLetsGoOfAReadThePcNeverAnswers() {
        // Two reads on their way fill both threads, so the third, after a seek, waits behind them.
        val answers = CountDownLatch(1)
        val asked = CountDownLatch(2)
        val reader = ChunkedReader(file.size.toLong()) { _, _ ->
            asked.countDown()
            answers.awaitUninterruptibly()
            ByteArray(0)
        }
        val results = Collections.synchronizedList(mutableListOf<Int>())
        val waiting = listOf(0L, 4L * chunk).map { at ->
            thread { results += reader.readAt(at, ByteArray(10), 0, 10) }.also { asked.await(1, TimeUnit.SECONDS) }
        }
        val deadline = System.currentTimeMillis() + 5_000
        while (waiting.any { it.state != Thread.State.TIMED_WAITING } && System.currentTimeMillis() < deadline) Thread.sleep(5)
        reader.close()
        waiting.forEach { it.join(2_000) }
        assertEquals(listOf(-1, -1), results.toList())
        answers.countDown()
    }

    /** As a call into the core: an interrupt doesn't end it. */
    private fun CountDownLatch.awaitUninterruptibly() {
        while (true) {
            try {
                return await()
            } catch (_: InterruptedException) {
            }
        }
    }

    @Test
    fun aClosedReaderReadsNothing() {
        val reader = ChunkedReader(file.size.toLong(), Pc(file)::read)
        reader.close()
        assertTrue(reader.readAt(0, ByteArray(10), 0, 10) < 0)
    }
}
