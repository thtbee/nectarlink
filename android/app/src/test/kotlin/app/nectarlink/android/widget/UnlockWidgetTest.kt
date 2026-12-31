// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.widget

import app.nectarlink.android.R
import app.nectarlink.android.core.Device
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Feature
import app.nectarlink.core.FeatureStatus
import app.nectarlink.core.Link
import app.nectarlink.core.Upgrade
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** The Unlock PC widget (#1341): which PC a tap unlocks, and the app's unlock rules. */
class UnlockWidgetTest {
    private fun pc(
        id: String = "pc",
        online: Boolean = true,
        unlock: FeatureStatus? = FeatureStatus.Available,
        unlockEnabled: Boolean = true,
    ) = Device(
        id = id,
        name = "Desk",
        kind = DeviceKind.DESKTOP,
        os = "windows",
        model = null,
        pairedAt = 1,
        link = if (online) Link.Online(relayed = false, usb = false, rttMs = 8u) else Link.Offline(lastSeen = null),
        features = listOfNotNull(unlock?.let { Feature(UnlockWidget.UNLOCK_FROM_PHONE, it) }),
        unlockEnabled = unlockEnabled,
    )

    @Test
    fun withNoPcItOpensTheAppToPair() {
        assertEquals(UnlockTarget.Pair, UnlockWidget.target(emptyList(), pickedId = null))
        // A PC picked and since unpaired doesn't count.
        assertEquals(UnlockTarget.Pair, UnlockWidget.target(emptyList(), pickedId = "gone"))
    }

    @Test
    fun withOnePcItUnlocksThatOne() {
        val desk = pc()
        assertEquals(UnlockTarget.Pc(desk), UnlockWidget.target(listOf(desk), pickedId = null))
        // Another one was picked, and isn't paired any more: never this one instead.
        assertEquals(UnlockTarget.Choose, UnlockWidget.target(listOf(desk), pickedId = "gone"))
    }

    @Test
    fun withSeveralItAsksWhichUntilOneIsPicked() {
        val desk = pc(id = "desk")
        val laptop = pc(id = "laptop")
        assertEquals(UnlockTarget.Choose, UnlockWidget.target(listOf(desk, laptop), pickedId = null))
        assertEquals(UnlockTarget.Pc(laptop), UnlockWidget.target(listOf(desk, laptop), pickedId = "laptop"))
        // The picked one was unpaired: ask again rather than guess.
        assertEquals(UnlockTarget.Choose, UnlockWidget.target(listOf(desk, laptop), pickedId = "gone"))
    }

    @Test
    fun aConnectedPcWithUnlockingSetUpAndOnCanBeAsked() {
        assertNull(UnlockWidget.blocked(pc()))
    }

    @Test
    fun anOfflinePcSaysItIsntConnected() {
        assertEquals(R.string.widget_unlock_offline, UnlockWidget.blocked(pc(online = false)))
    }

    @Test
    fun unlockingOffOnThisPhoneSaysSo() {
        assertEquals(R.string.pc_unlock_off, UnlockWidget.blocked(pc(unlockEnabled = false)))
    }

    @Test
    fun aPcWithoutUnlockingSetUpSaysSo() {
        // No sign-in add-on on Windows, or a PC too old to say.
        val needsSetup = FeatureStatus.Locked(Upgrade("installAddon", "desktop", 2u))
        assertEquals(R.string.pc_unlock_off, UnlockWidget.blocked(pc(unlock = needsSetup)))
        assertEquals(R.string.pc_unlock_off, UnlockWidget.blocked(pc(unlock = null)))
    }

    @Test
    fun aPcNoLongerPairedSaysThereIsNone() {
        assertEquals(R.string.widget_pc_no_pc, UnlockWidget.blocked(null))
    }
}
