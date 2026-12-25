// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.pairing

import com.google.zxing.BarcodeFormat
import com.google.zxing.DecodeHintType
import com.google.zxing.MultiFormatReader
import com.google.zxing.qrcode.QRCodeWriter
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Test
import java.nio.ByteBuffer

class QrScannerDecodeTest {

    private fun newReader(): MultiFormatReader = MultiFormatReader().apply {
        setHints(mapOf(DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE)))
    }

    private fun qrLuminanceBuffer(
        text: String,
        size: Int,
        rowStride: Int = size,
        trimLastRowPadding: Boolean = false,
    ): ByteBuffer {
        val matrix = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, size, size)
        val totalBytes = if (trimLastRowPadding) {
            (size - 1) * rowStride + size
        } else {
            size * rowStride
        }
        val bytes = ByteArray(totalBytes) { 0x7F.toByte() }
        for (y in 0 until size) {
            val rowOffset = y * rowStride
            for (x in 0 until size) {
                bytes[rowOffset + x] = if (matrix[x, y]) 0.toByte() else (-1).toByte()
            }
        }
        return ByteBuffer.wrap(bytes)
    }

    @Test
    fun `decodes qr across row strides and reuses plane buffer across size changes`() {
        val reader = newReader()
        val planeBuffer = PlaneBuffer()

        val smallText = "nectarlink://pair?id=small-frame"
        val smallDecoded = decodeLuminance(
            reader = reader,
            planeBuffer = planeBuffer,
            buffer = qrLuminanceBuffer(smallText, size = 160, rowStride = 160),
            width = 160,
            height = 160,
            rowStride = 160,
        )
        assertEquals(smallText, smallDecoded)

        // Grow to a larger frame with padded row stride and trimmed trailing last-row padding.
        val largeText = "nectarlink://pair?id=large-strided-frame"
        val largeDecoded = decodeLuminance(
            reader = reader,
            planeBuffer = planeBuffer,
            buffer = qrLuminanceBuffer(largeText, size = 240, rowStride = 304, trimLastRowPadding = true),
            width = 240,
            height = 240,
            rowStride = 304,
        )
        assertEquals(largeText, largeDecoded)

        // Verify the backing array is reused when subsequent frames are the same size or smaller.
        val largeBacking = planeBuffer.copyFrom(ByteBuffer.allocate(304 * 240))
        val shrunkText = "nectarlink://pair?id=shrunk-frame"
        val shrunkDecoded = decodeLuminance(
            reader = reader,
            planeBuffer = planeBuffer,
            buffer = qrLuminanceBuffer(shrunkText, size = 160, rowStride = 192, trimLastRowPadding = true),
            width = 160,
            height = 160,
            rowStride = 192,
        )
        assertEquals(shrunkText, shrunkDecoded)
        val afterShrinkBacking = planeBuffer.copyFrom(ByteBuffer.allocate(160 * 160))
        assertSame(largeBacking, afterShrinkBacking)
    }

    @Test
    fun `rejects invalid dimensions and truncated buffers cleanly`() {
        val reader = newReader()
        val planeBuffer = PlaneBuffer()

        assertNull(decodeLuminance(reader, planeBuffer, ByteBuffer.allocate(16), width = 0, height = 16, rowStride = 16))
        assertNull(decodeLuminance(reader, planeBuffer, ByteBuffer.allocate(16), width = 16, height = 0, rowStride = 16))
        assertNull(decodeLuminance(reader, planeBuffer, ByteBuffer.allocate(256), width = 16, height = 16, rowStride = 8))

        // Required bytes for 16x16 with stride 20 is 15 * 20 + 16 = 316; 315 must be rejected.
        assertNull(decodeLuminance(reader, planeBuffer, ByteBuffer.allocate(315), width = 16, height = 16, rowStride = 20))
    }
}
