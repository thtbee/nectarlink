// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.diag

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
}
