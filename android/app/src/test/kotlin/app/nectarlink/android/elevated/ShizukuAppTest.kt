// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.app.Application
import android.content.pm.ApplicationInfo
import android.content.pm.PackageInfo
import android.content.pm.Signature
import android.content.pm.SigningInfo
import app.nectarlink.android.elevated.ShizukuElevated.App
import java.security.MessageDigest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.shadow.api.Shadow

/** Which app Elevated offers beside Wireless debugging: Shizuku, or Shevery (#1865). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class ShizukuAppTest {
    private val context: Application get() = RuntimeEnvironment.getApplication()

    private fun which(opens: Boolean = false, installed: Boolean = opens, shevery: Boolean = false, running: Boolean = false) =
        ShizukuElevated.which(shizukuOpens = opens, shizukuInstalled = installed, shevery = shevery, running = running)

    /** Installs [name], signed with a certificate for each of [certificates]. */
    private fun install(name: String, vararg certificates: ByteArray) {
        val signing = Shadow.newInstanceOf(SigningInfo::class.java)
        shadowOf(signing).setSignatures(certificates.map { Signature(it) }.toTypedArray())
        shadowOf(context.packageManager).installPackage(
            PackageInfo().apply {
                packageName = name
                applicationInfo = ApplicationInfo().apply { packageName = name }
                signingInfo = signing
            },
        )
    }

    private fun sha256(bytes: ByteArray): String =
        MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

    @Test
    fun `the app that is there is offered`() {
        assertNull(which())
        assertEquals(App.Shizuku, which(opens = true))
        assertEquals(App.Shevery, which(shevery = true))
        // Shevery's stand-in under Shizuku's name can't be opened.
        assertEquals(App.Shevery, which(installed = true, shevery = true))
        assertEquals(App.Shizuku, which(opens = true, shevery = true))
        // A fork under another name, while its service answers.
        assertEquals(App.Shizuku, which(running = true))
        assertEquals(App.Shizuku, which(installed = true))
    }

    @Test
    fun `an app is told by its certificate`() {
        val (own, other) = byteArrayOf(1, 2, 3) to byteArrayOf(4, 5, 6)
        val pm = context.packageManager
        assertFalse("not installed", ShizukuElevated.signedWith(pm, "org.example.tool", sha256(own)))
        install("org.example.tool", own)
        assertTrue(ShizukuElevated.signedWith(pm, "org.example.tool", sha256(own)))
        assertFalse(ShizukuElevated.signedWith(pm, "org.example.tool", sha256(other)))
        install("org.example.two", own, other)
        assertFalse("one of two", ShizukuElevated.signedWith(pm, "org.example.two", sha256(own)))
    }

    @Test
    fun `another app under Shevery's name is not offered`() {
        install(App.Shevery.packageName, byteArrayOf(1, 2, 3))
        assertNull(ShizukuElevated.app(context))
    }

    @Test
    fun `the app asks for Shevery's permission`() {
        val manifest = listOf(java.io.File("src/main/AndroidManifest.xml"), java.io.File("app/src/main/AndroidManifest.xml"))
            .first { it.isFile }
            .readText()
        assertTrue("<uses-permission android:name=\"com.hamondev.shevery.permission.PRIVILEGED_API\" />" in manifest)
    }
}
