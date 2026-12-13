// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.diag

import app.nectarlink.android.BuildConfig
import app.nectarlink.android.elevated.Elevated
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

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
}
