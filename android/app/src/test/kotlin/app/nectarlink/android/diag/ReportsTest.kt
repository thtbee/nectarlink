// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.diag

import app.nectarlink.android.BuildConfig
import app.nectarlink.android.elevated.Elevated
import org.junit.Assert.assertEquals
import org.junit.Test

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
    fun thePlayBuildsFirstDailyCountWaitsADay() {
        // A fresh Play install: nothing goes the first day, so the user can turn it off first.
        assertEquals(true, Reports.firstCountWaits(play = true, started = false))
        assertEquals(false, Reports.firstCountWaits(play = true, started = true))
        // The GitHub and F-Droid builds are as they were.
        assertEquals(false, Reports.firstCountWaits(play = false, started = false))
    }

    @Test
    fun theDailyCountStartsOffOnlyInTheFDroidBuild() {
        assertEquals(BuildConfig.STORE != "fdroid", BuildConfig.DAILY_COUNT_DEFAULT)
    }
}
