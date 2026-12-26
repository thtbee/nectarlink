// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.core.Event
import app.nectarlink.core.Transfer
import app.nectarlink.core.TransferDirection
import app.nectarlink.core.TransferStatus
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** Clear on Home's Transfers card: finished ones go, the ones still going stay. */
class TransfersClearTest {

    private fun transfer(id: String, status: TransferStatus) = Transfer(
        id = id,
        deviceId = "pc",
        direction = TransferDirection.OUTGOING,
        names = listOf("$id.png"),
        files = 1u,
        total = 100uL,
        done = 50uL,
        status = status,
        recording = false,
        markers = emptyList(),
        openOnArrival = false,
        shareOnArrival = false,
    )

    @Test
    fun clearKeepsOnlyTransfersStillGoing() {
        val transfers = listOf(
            transfer("sent", TransferStatus.Done(saved = emptyList())),
            transfer("running", TransferStatus.Running),
            transfer("failed", TransferStatus.Failed(reason = "unreachable")),
            transfer("waiting", TransferStatus.Waiting),
            transfer("cancelled", TransferStatus.Cancelled),
            transfer("paused", TransferStatus.Paused),
            transfer("asked", TransferStatus.Requested),
            transfer("received", TransferStatus.Done(saved = listOf("/storage/received.png"))),
        )
        assertEquals(
            listOf("running", "waiting", "paused", "asked"),
            transfers.withoutFinished().map { it.id },
        )
    }

    @Test
    fun nothingLeftWhenEverythingFinished() {
        val state = CoreState()
            .reduce(Event.Transfer(transfer("a", TransferStatus.Done(saved = emptyList()))))
            .reduce(Event.Transfer(transfer("b", TransferStatus.Failed(reason = "denied"))))
        assertEquals(2, state.transfers.size)
        // The card shows only while there are transfers, so it goes away.
        assertTrue(state.transfers.withoutFinished().isEmpty())
    }
}
