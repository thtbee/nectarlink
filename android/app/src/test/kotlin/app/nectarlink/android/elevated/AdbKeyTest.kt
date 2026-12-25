// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.security.KeyPairGenerator
import java.security.cert.CertificateFactory
import java.security.cert.X509Certificate

class AdbKeyTest {
    @get:Rule val folder = TemporaryFolder()

    @Test
    fun theCertificateIsValidAndSelfSigned() {
        val pair = KeyPairGenerator.getInstance("RSA").apply { initialize(2048) }.generateKeyPair()
        val der = AdbKey.selfSignedCertificate(pair, "CN=Nectarlink")
        val cert = CertificateFactory.getInstance("X.509").generateCertificate(der.inputStream()) as X509Certificate
        assertEquals(3, cert.version)
        assertEquals("CN=Nectarlink", cert.subjectX500Principal.name)
        assertEquals(cert.subjectX500Principal, cert.issuerX500Principal)
        assertArrayEquals(pair.public.encoded, cert.publicKey.encoded)
        cert.checkValidity()
        cert.verify(pair.public) // Signed by its own key.
        assertEquals("SHA256withRSA", cert.sigAlgName)
    }

    @Test
    fun theKeyIsKept() {
        val dir = folder.newFolder()
        val first = AdbKey.load(dir)
        val again = AdbKey.load(dir)
        assertArrayEquals(first.privateKey.encoded, again.privateKey.encoded)
        assertArrayEquals(first.certificate.encoded, again.certificate.encoded)
        AdbKey.delete(dir)
        val fresh = AdbKey.load(dir)
        assert(!fresh.privateKey.encoded.contentEquals(first.privateKey.encoded))
    }

    /**
     * Pairing on Android 17 tries every candidate port at once, each with a
     * connection of its own, so the first pairing loads the key from several
     * threads while none exists yet. They must all get the one key that is
     * then kept, or adbd remembers a key the next connection doesn't use.
     */
    @Test
    fun loadsAtOnceShareOneKey() {
        val dir = folder.newFolder()
        val start = java.util.concurrent.CountDownLatch(1)
        val loads = (1..8).map {
            java.util.concurrent.CompletableFuture.supplyAsync {
                start.await()
                AdbKey.load(dir)
            }
        }
        start.countDown()
        val keys = loads.map { it.get() }
        val kept = AdbKey.load(dir)
        for (key in keys) {
            assertArrayEquals(kept.privateKey.encoded, key.privateKey.encoded)
            assertArrayEquals(kept.certificate.encoded, key.certificate.encoded)
        }
        assertArrayEquals(kept.certificate.publicKey.encoded, publicOf(kept))
    }

    /**
     * A key and a certificate of different keys (left by loads racing before
     * that was fixed) can never connect: a matching pair replaces them.
     */
    @Test
    fun aKeyAndCertificateThatDontMatchAreReplaced() {
        val dir = folder.newFolder()
        val first = AdbKey.load(dir)
        val other = folder.newFolder().let { AdbKey.load(it) }
        java.io.File(dir, "adb.crt").writeBytes(other.certificate.encoded)
        val loaded = AdbKey.load(dir)
        assertArrayEquals(loaded.certificate.publicKey.encoded, publicOf(loaded))
        assert(!loaded.privateKey.encoded.contentEquals(first.privateKey.encoded))
        assertArrayEquals(loaded.certificate.encoded, AdbKey.load(dir).certificate.encoded)
    }

    private fun publicOf(key: AdbKey): ByteArray {
        val rsa = key.privateKey as java.security.interfaces.RSAPrivateCrtKey
        val spec = java.security.spec.RSAPublicKeySpec(rsa.modulus, rsa.publicExponent)
        return java.security.KeyFactory.getInstance("RSA").generatePublic(spec).encoded
    }
}
