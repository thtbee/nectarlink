// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.Device
import app.nectarlink.android.core.PairingState
import app.nectarlink.android.core.QueueItemUi
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.DiscoveredDevice
import app.nectarlink.core.FfiQueueKind
import app.nectarlink.core.FfiQueueStatus
import app.nectarlink.core.Link
import app.nectarlink.core.LocalSendPeer
import app.nectarlink.core.Transfer
import app.nectarlink.core.TransferDirection
import app.nectarlink.core.TransferStatus
import app.nectarlink.services.client.NectarlinkServiceContract
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Home's slices (HomeContract.kt): what each selects from the core's state, and that a
 * change lands only in the slice that shows it. HomeRoute collects each slice through
 * distinctUntilChanged, so an equal slice is one that recomposes nothing.
 */
class HomeContractTest {

    private fun device(id: String, name: String, kind: DeviceKind = DeviceKind.DESKTOP, rttMs: UInt = 5u) = Device(
        id = id,
        name = name,
        kind = kind,
        model = null,
        pairedAt = 1,
        link = Link.Online(relayed = false, rttMs = rttMs),
    )

    private fun transfer(
        id: String,
        direction: TransferDirection = TransferDirection.INCOMING,
        status: TransferStatus = TransferStatus.Running,
        deviceId: String = PC,
        done: ULong = 0uL,
    ) = Transfer(
        id = id,
        deviceId = deviceId,
        direction = direction,
        names = listOf("$id.txt"),
        files = 1u,
        total = 100uL,
        done = done,
        status = status,
        recording = false,
        markers = emptyList(),
        openOnArrival = false,
        shareOnArrival = false,
    )

    private fun queued(
        id: String,
        kind: FfiQueueKind = FfiQueueKind.FILES,
        status: FfiQueueStatus = FfiQueueStatus.Waiting,
        bytesDone: Long = 0L,
    ) = QueueItemUi(
        id = id,
        peerId = PC,
        peerName = "Desk",
        kind = kind,
        title = id,
        detail = "",
        totalBytes = 100L,
        bytesDone = bytesDone,
        createdAtMs = 1L,
        expiresAtMs = 1_000L,
        attempts = 0,
        status = status,
        error = null,
    )

    private val base = CoreState(
        devices = listOf(device(PC, "Desk"), device(PHONE, "Pixel", DeviceKind.PHONE)),
        transfers = listOf(
            transfer("in"),
            transfer("out", direction = TransferDirection.OUTGOING),
            transfer("sent", direction = TransferDirection.OUTGOING, status = TransferStatus.Done(emptyList())),
        ),
        sendQueue = listOf(
            queued("file", status = FfiQueueStatus.Sending),
            queued("clip", kind = FfiQueueKind.CLIPBOARD),
        ),
        localsendEnabled = true,
    )

    private fun CoreState.withProgress(id: String, done: ULong) =
        copy(transfers = transfers.map { if (it.id == id) it.copy(done = done) else it })

    // ---- A progress tick reaches only the card that shows it ----

    @Test
    fun incomingProgressChangesOnlyTheTransfersSlice() {
        val tick = base.withProgress("in", 40uL)
        assertEquals(homeUiState(base), homeUiState(tick))
        assertEquals(homeSendQueueSlice(base), homeSendQueueSlice(tick))
        assertNotEquals(homeTransfersSlice(base), homeTransfersSlice(tick))
    }

    @Test
    fun outgoingProgressReachesTheSendQueueCardToo() {
        // A queued file's row shows the progress of the transfer sending it.
        val tick = base.withProgress("out", 40uL)
        assertEquals(homeUiState(base), homeUiState(tick))
        assertNotEquals(homeSendQueueSlice(base), homeSendQueueSlice(tick))
        assertNotEquals(homeTransfersSlice(base), homeTransfersSlice(tick))
    }

    @Test
    fun aQueuedFilesBytesChangeOnlyTheSendQueueSlice() {
        val tick = base.copy(
            sendQueue = base.sendQueue.map { if (it.id == "file") it.copy(bytesDone = 40L) else it },
        )
        assertEquals(homeUiState(base), homeUiState(tick))
        assertEquals(homeTransfersSlice(base), homeTransfersSlice(tick))
        assertNotEquals(homeSendQueueSlice(base), homeSendQueueSlice(tick))
    }

    @Test
    fun changesHomeDoesNotShowLeaveEverySliceEqual() {
        val unrelated = base.copy(
            pairing = PairingState.Connecting("pc"),
            activeMediaColor = 0xFF00FFu,
            timelineRetentionDays = 30u,
            receivedFileRecords = 7,
            cachedPhotoFiles = 3,
            cachedMmsFiles = 2,
            awayMode = true,
            bluetoothLink = true,
            hasNetwork = false,
        )
        assertEquals(homeUiState(base), homeUiState(unrelated))
        assertEquals(homeTransfersSlice(base), homeTransfersSlice(unrelated))
        assertEquals(homeSendQueueSlice(base), homeSendQueueSlice(unrelated))
    }

    @Test
    fun aTransferStartingOrEndingChangesTheCount() {
        val more = base.copy(transfers = base.transfers + transfer("new"))
        assertEquals(3, homeUiState(base).transferCount)
        assertEquals(4, homeUiState(more).transferCount)
        assertNotEquals(homeUiState(base), homeUiState(more))
    }

    // ---- What each slice selects ----

    @Test
    fun theQueueSummaryLeavesClipsToTheirNotice() {
        val queue = homeUiState(base).queue
        assertEquals(1, queue.cardCount)
        assertEquals(listOf("clip"), queue.pendingClips.map { it.id })
        assertEquals(sendQueueCardItems(base.sendQueue, base.transfers).size, queue.cardCount)
        assertEquals(pendingClipsNewestFirst(base.sendQueue), queue.pendingClips)
    }

    @Test
    fun theSendQueueSliceKeepsTheWholeQueueAndOnlyActiveOutgoingTransfers() {
        val slice = homeSendQueueSlice(base.copy(transfers = base.transfers + transfer("wait", TransferDirection.OUTGOING, TransferStatus.Waiting)))
        assertEquals(base.sendQueue, slice.items)
        assertEquals(listOf("out", "wait"), slice.activeOutgoing.map { it.id })
        assertTrue(slice.showPeerChip)
        assertFalse(homeSendQueueSlice(base.copy(devices = base.devices.take(1))).showPeerChip)
    }

    @Test
    fun aQueuedFileIsOnOneCardOnly() {
        fun cards(queue: FfiQueueStatus, row: TransferStatus): Pair<Boolean, Boolean> {
            val state = CoreState(
                sendQueue = listOf(queued("file", status = queue)),
                transfers = listOf(transfer("file", TransferDirection.OUTGOING, row)),
            )
            assertEquals(homeUiState(state).queue.cardCount, homeSendQueueSlice(state).cardItems.size)
            assertEquals(homeUiState(state).transferCount, homeTransfersSlice(state).transfers.size)
            return homeSendQueueSlice(state).cardItems.isNotEmpty() to homeTransfersSlice(state).transfers.isNotEmpty()
        }
        val waits = true to false
        val goes = false to true
        // Offline, and again after the connection dropped.
        assertEquals(waits, cards(FfiQueueStatus.Waiting, TransferStatus.Waiting))
        assertEquals(goes, cards(FfiQueueStatus.Sending, TransferStatus.Running))
        assertEquals(goes, cards(FfiQueueStatus.Sending, TransferStatus.Paused))
        // Between the two updates of a reconnect or a drop.
        assertEquals(goes, cards(FfiQueueStatus.Sending, TransferStatus.Waiting))
        assertEquals(goes, cards(FfiQueueStatus.Waiting, TransferStatus.Running))
        assertEquals(goes, cards(FfiQueueStatus.Waiting, TransferStatus.Paused))
    }

    @Test
    fun theTransfersSliceNamesEachTransfersDeviceAsNameOfDoes() {
        val state = base.copy(transfers = base.transfers + transfer("x", deviceId = "gone"))
        val slice = homeTransfersSlice(state)
        assertEquals(state.transfers, slice.transfers)
        assertEquals(mapOf(PC to "Desk", "gone" to ""), slice.names)
    }

    @Test
    fun namesMatchNameOfForEveryKnownDevice() {
        val state = base.copy(
            discovered = listOf(DiscoveredDevice("near", "Nearby"), DiscoveredDevice("both", null)),
            localsendPeers = listOf(localSendPeer(PC, "Not the PC"), localSendPeer("both", "Laptop")),
        )
        val devices = homeUiState(state).devices
        for (id in listOf(PC, PHONE, "near", "both", "unknown")) {
            assertEquals(id, state.nameOf(id), devices.nameOf(id))
        }
        assertEquals("Desk", devices.nameOf(PC))
        assertEquals("Laptop", devices.nameOf("both"))
    }

    @Test
    fun ringingFromIsCoreStatesRingingFrom() {
        val ringing = base.copy(ringingPeer = PC, ringingDevices = setOf(PC))
        assertEquals("Desk", homeUiState(ringing).devices.ringingFrom)
        assertEquals(setOf(PC), homeUiState(ringing).devices.ringingDevices)
        assertEquals(null, homeUiState(base).devices.ringingFrom)
    }

    @Test
    fun accessReadsTheElevatedCapabilitiesAsCoreStateDoes() {
        val viaService = base.copy(
            romServiceAvailable = true,
            romServiceCapabilities = NectarlinkServiceContract.CAP_CLIPBOARD_SYNC,
        )
        val access = homeAccessSlice(viaService)
        assertTrue(access.clipboardSync)
        assertFalse(access.inputInjection)
        val elevated = homeAccessSlice(base.copy(elevated = true))
        assertTrue(elevated.clipboardSync)
        assertTrue(elevated.inputInjection)
        // The setup card lists the same as before, from the slice.
        for (state in listOf(base, viaService, base.copy(elevated = true), base.copy(assistBlocked = true))) {
            assertEquals(HomeSetupPrompt.missing(state), HomeSetupPrompt.missing(homeAccessSlice(state)))
        }
    }

    @Test
    fun storageRequestReadsFolderAccess() {
        assertFalse(homeUiState(base).access.storageHasSafFolders)
        assertTrue(homeUiState(base.copy(storageSafFolders = listOf("content://tree"))).access.storageHasSafFolders)
    }

    @Test
    fun aDevicesLinkChangeIsAHomeChange() {
        // The device card shows its link, so this is a change Home shows.
        val slower = base.copy(devices = listOf(device(PC, "Desk", rttMs = 80u)) + base.devices.drop(1))
        assertNotEquals(homeUiState(base), homeUiState(slower))
        assertEquals(homeTransfersSlice(base), homeTransfersSlice(slower))
    }

    @Test
    fun theLocalSendCardKnowsWhenPairedDevicesAreLeftOut() {
        assertEquals(0, homeUiState(base).localSend.pairedHidden)
        val paired = base.copy(localsendPairedHidden = 1)
        assertEquals(1, homeUiState(paired).localSend.pairedHidden)
        assertNotEquals(homeUiState(base), homeUiState(paired))
    }

    private fun localSendPeer(id: String, alias: String) = LocalSendPeer(
        id = id,
        alias = alias,
        deviceModel = null,
        deviceType = "desktop",
        fingerprint = id,
        ip = "192.168.1.2",
        port = 53317u,
        protocol = "https",
    )

    private companion object {
        const val PC = "pc"
        const val PHONE = "phone"
    }
}
