// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.diag

import app.nectarlink.android.BuildConfig
import app.nectarlink.android.elevated.Elevated
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.io.IOException
import java.net.SocketTimeoutException
import java.net.UnknownHostException
import javax.net.ssl.SSLHandshakeException

class ReportsTest {
    @Test
    fun elevatedSaysWhereItIsAndWhyItFailed() {
        assertEquals("not_set_up", Reports.elevatedName(Elevated.State.NotSetUp))
        assertEquals("waiting", Reports.elevatedName(Elevated.State.Waiting))
        assertEquals("starting", Reports.elevatedName(Elevated.State.Starting))
        assertEquals("running", Reports.elevatedName(Elevated.State.Running))
        assertEquals("failed_shizuku_denied", Reports.elevatedName(Elevated.State.Failed(Elevated.Reason.ShizukuDenied)))
        assertEquals("failed_other", Reports.elevatedName(Elevated.State.Failed(Elevated.Reason.Other)))
    }

    @Test
    fun aReportSaysWhichBuildItCameFrom() {
        assertEquals("apk", Reports.installName("github"))
        assertEquals("play", Reports.installName("play"))
        assertEquals("fdroid", Reports.installName("fdroid"))
    }

    @Test
    fun reportsOnlyCheckPermissionsTheAppAsksFor() {
        val manifest = listOf(File("src/main/AndroidManifest.xml"), File("app/src/main/AndroidManifest.xml"))
            .first { it.isFile }
            .readText()
        val checks = Reports.permissionChecks(sdk = 36)
        assertTrue(checks.isNotEmpty())
        for ((name, permission) in checks) {
            assertTrue("$name checks $permission, which the app doesn't declare", "android:name=\"$permission\"" in manifest)
        }
        assertTrue("nothing to check before Android 13", Reports.permissionChecks(sdk = 32).isEmpty())
    }

    @Test
    fun theDailyCountStartsOnOnlyInTheGithubBuild() {
        assertEquals(BuildConfig.STORE == "github", BuildConfig.DAILY_COUNT_DEFAULT)
    }

    @Test
    fun servicePoolTriesPrimaryFirstAndKeepsIt() {
        val primary = "https://reports.nectarlink.org"
        val fallback = "https://nectarlink-reports.nectarlink.workers.dev"
        val pool = Reports.ServicePool { listOf(primary, fallback) }
        val tried = mutableListOf<String>()

        val (status, _) = pool.call("/v1/report") { url ->
            tried += url
            200.toUShort() to ByteArray(0)
        }
        assertEquals(200.toUShort(), status)
        assertEquals(listOf("$primary/v1/report"), tried)
        assertEquals(0, pool.preferredIndex())
    }

    @Test
    fun servicePoolFallsBackOnConnectionErrorAndRemembersChoice() {
        val primary = "https://reports.nectarlink.org"
        val fallback = "https://nectarlink-reports.nectarlink.workers.dev"
        val pool = Reports.ServicePool { listOf(primary, fallback) }
        val tried = mutableListOf<String>()

        val (status, body) = pool.call("/v1/report") { url ->
            tried += url
            if (url.startsWith(primary)) throw UnknownHostException("blocked")
            200.toUShort() to "ok".toByteArray()
        }
        assertEquals(200.toUShort(), status)
        assertEquals("ok", body.decodeToString())
        assertEquals(listOf("$primary/v1/report", "$fallback/v1/report"), tried)
        assertEquals(1, pool.preferredIndex())

        // Subsequent calls go straight to the remembered host without paying the timeout again.
        tried.clear()
        val (pingStatus, _) = pool.call("/v1/ping") { url ->
            tried += url
            204.toUShort() to ByteArray(0)
        }
        assertEquals(204.toUShort(), pingStatus)
        assertEquals(listOf("$fallback/v1/ping"), tried)
    }

    @Test
    fun servicePoolDoesNotFallBackOnHttpErrors() {
        val primary = "https://reports.nectarlink.org"
        val fallback = "https://nectarlink-reports.nectarlink.workers.dev"
        for (code in listOf(400, 403, 404, 429, 500, 503)) {
            val pool = Reports.ServicePool { listOf(primary, fallback) }
            val tried = mutableListOf<String>()
            val (status, _) = pool.call("/v1/report") { url ->
                tried += url
                code.toUShort() to ByteArray(0)
            }
            assertEquals(code.toUShort(), status)
            assertEquals("HTTP $code must not fall back", listOf("$primary/v1/report"), tried)
            assertEquals(0, pool.preferredIndex())
        }
    }

    @Test
    fun servicePoolKeepsPreferredWhenBothFailAndSwitchesBackWhenNetworkChanges() {
        val primary = "https://reports.nectarlink.org"
        val fallback = "https://nectarlink-reports.nectarlink.workers.dev"
        val pool = Reports.ServicePool { listOf(primary, fallback) }
        val tried = mutableListOf<String>()

        assertThrows(IOException::class.java) {
            pool.call("/v1/report") { url ->
                tried += url
                throw SocketTimeoutException("offline")
            }
        }
        assertEquals(listOf("$primary/v1/report", "$fallback/v1/report"), tried)
        assertEquals(0, pool.preferredIndex())

        // Move to fallback on TLS error.
        pool.call("/v1/ping") { url ->
            if (url.startsWith(primary)) throw SSLHandshakeException("tls blocked")
            204.toUShort() to ByteArray(0)
        }
        assertEquals(1, pool.preferredIndex())

        // Switching to a network that blocks fallback moves back to primary and remembers it.
        tried.clear()
        val (status, _) = pool.call("/v1/report/abc/reply") { url ->
            tried += url
            if (url.startsWith(fallback)) throw IOException("workers.dev blocked")
            200.toUShort() to ByteArray(0)
        }
        assertEquals(200.toUShort(), status)
        assertEquals(listOf("$fallback/v1/report/abc/reply", "$primary/v1/report/abc/reply"), tried)
        assertEquals(0, pool.preferredIndex())
    }
}
