// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.core.NectarlinkException
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

class KeystoreKeyProtectorTest {

    private val testKey = SecretKeySpec(ByteArray(32) { (it + 1).toByte() }, "AES")

    @Test
    fun `protect produces 12-byte IV followed by AES-GCM ciphertext and tag and round-trips`() {
        val protector = KeystoreKeyProtector(secretKey = { testKey })
        for (plaintext in listOf(ByteArray(0), "identity-key-bytes".toByteArray(), ByteArray(1024) { it.toByte() })) {
            val sealed = protector.protect(plaintext)
            assertEquals(12 + plaintext.size + 16, sealed.size)
            assertArrayEquals(plaintext, protector.unprotect(sealed))

            // Verify byte-for-byte compatibility with standard iv + doFinal layout.
            val verifyCipher = Cipher.getInstance("AES/GCM/NoPadding")
            verifyCipher.init(Cipher.DECRYPT_MODE, testKey, GCMParameterSpec(128, sealed, 0, 12))
            assertArrayEquals(plaintext, verifyCipher.doFinal(sealed, 12, sealed.size - 12))
        }
    }

    @Test
    fun `VirtualMachineError is recorded via onFatal and rethrown`() {
        val oom = OutOfMemoryError("heap full")
        val fatal = mutableListOf<Pair<String, Throwable>>()
        val protector = KeystoreKeyProtector(
            onFatal = { what, err -> fatal += what to err },
            secretKey = { throw oom },
        )

        assertSame(oom, runCatching { protector.protect(byteArrayOf(1, 2, 3)) }.exceptionOrNull())
        assertSame(oom, runCatching { protector.unprotect(ByteArray(32)) }.exceptionOrNull())
        assertEquals(listOf("KeystoreKeyProtector.protect", "KeystoreKeyProtector.unprotect"), fatal.map { it.first })
        assertTrue(fatal.all { it.second === oom })
    }

    @Test
    fun `a failing fatal recorder never hides the VirtualMachineError`() {
        val oom = OutOfMemoryError("original")
        val protector = KeystoreKeyProtector(
            onFatal = { _, _ -> throw OutOfMemoryError("while recording") },
            secretKey = { throw oom },
        )

        assertSame(oom, runCatching { protector.protect(byteArrayOf(1)) }.exceptionOrNull())
    }

    @Test
    fun `non-VM throwables are converted to NectarlinkException Internal without calling onFatal`() {
        val fatal = mutableListOf<String>()
        val protector = KeystoreKeyProtector(
            onFatal = { what, _ -> fatal += what },
            secretKey = { throw AssertionError("keystore glitch") },
        )

        val err = runCatching { protector.protect(byteArrayOf(1)) }.exceptionOrNull()
        assertTrue(err is NectarlinkException.Internal)
        assertTrue(fatal.isEmpty())
    }
}
