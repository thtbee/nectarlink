// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.clipboard

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SecretTextTest {
    @Test
    fun codesPasswordsKeysAndCardsAreHidden() {
        for (text in listOf(
            "482913",
            " 482-913 ",
            "G-482913",
            "1234 5678",
            "Passw0rd!",
            "correct7horse\$battery",
            "aB3dE9fGh2KlM5",
            "Password: hunter2",
            "Passwort ist geheim1",
            "密码：abc123",
            "4111 1111 1111 1111",
            "ghp_0123456789abcdefghijklmnop",
            "sk-proj-0123456789abcdefghij",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0In0.dBjftJeZ4CVP",
            "-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n-----END OPENSSH PRIVATE KEY-----",
            "-----BEGIN PGP PRIVATE KEY BLOCK-----\n\nabc\n-----END PGP PRIVATE KEY BLOCK-----",
            // As long as an RSA key is.
            "-----BEGIN PGP PRIVATE KEY BLOCK-----\n\n" + "abcd".repeat(1_700),
        )) {
            assertTrue(text, looksSecret(text))
        }
    }

    @Test
    fun ordinaryTextShows() {
        for (text in listOf(
            "",
            "Hello from my PC",
            "Meet at 18:30, room 204",
            "https://example.com/a?id=Ab12Cd34Ef56",
            "mail+news2@example.com",
            "holiday-film-2026.mp4",
            "C:\\Users\\me\\Documents\\Plan7.docx",
            "/storage/emulated/0/DCIM/IMG_0001.jpg",
            "+49 151 23456789",
            "2026-12-22",
            "v0.1.8-nightly.4",
            "#FFDDB8",
            "HomeLayout3Test",
            "Straße 12",
            "4111 1111 1111 1112",
            "What is the password for the Wi-Fi?",
            "Password is required",
            "-----BEGIN PGP PUBLIC KEY BLOCK-----\n\nabc\n-----END PGP PUBLIC KEY BLOCK-----",
        )) {
            assertFalse(text, looksSecret(text))
        }
    }
}
