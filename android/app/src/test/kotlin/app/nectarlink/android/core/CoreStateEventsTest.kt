// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.android.webcam.WebcamRequest
import app.nectarlink.core.Battery
import app.nectarlink.core.DeckLayout
import app.nectarlink.core.DeviceInfo
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.DiscoveredDevice
import app.nectarlink.core.Event
import app.nectarlink.core.Feature
import app.nectarlink.core.FeatureStatus
import app.nectarlink.core.FfiQueueKind
import app.nectarlink.core.FfiQueueStatus
import app.nectarlink.core.Link
import app.nectarlink.core.Notification
import app.nectarlink.core.PairedDevice
import app.nectarlink.core.PairingFailure
import app.nectarlink.core.PowerLevel
import app.nectarlink.core.ProximityLevel
import app.nectarlink.core.ProximitySettings
import app.nectarlink.core.ProximityView
import app.nectarlink.core.Transfer
import app.nectarlink.core.TransferDirection
import app.nectarlink.core.TransferStatus
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Every event the core sends, folded into [CoreState], pinned before Core.kt
 * and CoreState.kt are split: what each one changes, and that the ones the
 * phone's UI doesn't show leave the state exactly as it was.
 */
class CoreStateEventsTest {
    private fun paired(id: String, name: String, kind: DeviceKind, pairedAt: Long, link: Link = Link.Offline(null)) =
        PairedDevice(
            id = id,
            info = DeviceInfo(name, kind, if (kind == DeviceKind.PHONE) "android" else "windows", "1", "Model", 0xFF336699u),
            pairedAt = pairedAt,
            link = link,
            canWake = false,
            reconnect = true,
        )

    private fun online(rttMs: UInt = 5u, relayed: Boolean = false) = Link.Online(relayed = relayed, usb = false, rttMs = rttMs)

    /** A PC online and a phone offline. */
    private fun twoDevices(): CoreState = CoreState()
        .reduce(Event.DeviceAdded(paired(PC, "Desk", DeviceKind.DESKTOP, 10)))
        .reduce(Event.DeviceAdded(paired(PHONE, "Pixel", DeviceKind.PHONE, 20)))
        .reduce(Event.LinkChanged(PC, online()))

    private val note = Notification("k", "com.chat", "Chat", "Sam", "Hi", null, 0L, emptyList(), false, null, null)

    private val proximityView = ProximityView(
        state = "near",
        reason = null,
        level = ProximityLevel.ROOM,
        notify = true,
        control = false,
        clipboard = false,
        overrideUntilMs = null,
        rssiDbm = null,
        pcBeacon = null,
        scanning = false,
        notificationsHeld = false,
    )

    private val deckState = app.nectarlink.core.DeckState(
        playing = true,
        volume = 40u,
        muted = false,
        micMuted = null,
        outputDevices = emptyList(),
        togglesOn = emptyList(),
        wifi = null,
        bluetooth = null,
        locked = null,
    )

    private fun transfer(id: String, status: TransferStatus) = Transfer(
        id = id,
        deviceId = PC,
        direction = TransferDirection.INCOMING,
        names = listOf("$id.txt"),
        files = 1u,
        total = 10uL,
        done = 0uL,
        status = status,
        recording = false,
        markers = emptyList(),
        openOnArrival = false,
        shareOnArrival = false,
    )

    /** The events the phone's UI doesn't show, or that Core handles itself. */
    private val quiet: List<Event> = listOf(
        Event.UpdateHint(PC, "nightly", "0.1.7"),
        Event.NotificationsReset(PC, listOf(note)),
        Event.NotificationPosted(PC, note),
        Event.NotificationRemoved(PC, "k"),
        Event.ClipboardReceived(PC),
        Event.ClipboardHistoryChanged,
        Event.TimelineChanged,
        Event.ChatReceived(PC, "n1", "hi"),
        Event.ChatChanged(PC, "n1", null),
        Event.LocalSendChanged,
        Event.QueueChanged,
        Event.QueueDroppedOnUnpair(PC, "Desk", 2u),
        Event.MediaChanged(PC, emptyList()),
        Event.PhotoAdded(PC, "p1"),
        Event.PhotosChanged(PC),
        // Only phones that say they show it hear of a PC's photo backup; this one doesn't.
        Event.PhotoBackup(
            PC,
            app.nectarlink.core.PhotoBackup(
                step = app.nectarlink.core.PhotoBackupStep.DONE,
                videos = true,
                left = 0u,
                copied = 7u,
                held = 0u,
                finished = null,
            ),
        ),
        Event.PhotoBackupSending(PC, 1uL, 2uL, false),
        Event.CallChanged(PC, "c1"),
        Event.CallLogChanged(PC),
        Event.ContactsChanged(PC),
        Event.DiagLogAsked(PC),
        // Kept by WifiSharing, not in the state.
        Event.WifiOffered(PC, app.nectarlink.core.WifiOffer("a1", "Cafe", app.nectarlink.core.WifiSecurity.PSK, false)),
        Event.WifiOfferEnded(PC, "a1"),
        Event.WifiShareEnded(PC, "a1", app.nectarlink.core.WifiShareEnd.NoAnswer),
        Event.PermissionAsked(PC, "sms"),
        Event.ReportLogArrived(PC, true),
        Event.SmsChanged(PC, "t1"),
        Event.PhoneToggles(
            PC,
            app.nectarlink.core.PhoneToggles(
                dnd = false,
                ringer = "normal",
                flashlight = null,
                volume = 5u,
                brightness = 100u,
                wifi = true,
                bluetooth = false,
                location = null,
                ringVolume = 40u,
                notificationVolume = 40u,
                alarmVolume = 90u,
                autoBrightness = null,
            ),
        ),
        Event.Mirroring(PC, 1u, true),
        Event.StorageChanged(PC, "/"),
        Event.PcOutputs(PC, listOf(app.nectarlink.core.PcOutput("spk", "Speakers", true, 40u, false))),
        // Felt by the Gamepad while it's open.
        Event.PadRumble(PC, 200u, 30u),
        Event.PcBacklights(PC, listOf(app.nectarlink.core.PcBacklight("panel", "", true, 60u))),
        Event.Webcam(PC, true),
        Event.PcAudioFrame(PC, 48_000u, 2u, ByteArray(4)),
        Event.CallAudioUplink(PC, ByteArray(4)),
        Event.PcMirrorConfig(PC, "h264", 1920u, 1080u, null),
        Event.PcMirrorFrame(PC, true, 1_000uL, ByteArray(4)),
        Event.PcMirrorEnded(PC),
        Event.PcMirrorCaptureFailed(PC),
        Event.PcMirrorRefused(PC),
        Event.OtherPhoneInUse(PC, true),
        Event.PcMirrorSecureScreen(PC, true, false),
        Event.PhoneScreenOver(PHONE, app.nectarlink.core.PhoneScreenEnd.STOPPED),
        Event.PhoneScreenTouchBlocked(PHONE),
        Event.SecureDesktopActive(PC, ByteArray(16), 1920u, 1080u, ByteArray(4)),
        Event.SecureDesktopFrame(PC, ByteArray(16), 1280u, 720u, ByteArray(4)),
        Event.SecureDesktopLive(PC, ByteArray(16), false),
        Event.SecureDesktopEnded(PC, ByteArray(16), "desktop_closed"),
        Event.SecureDesktopEnrollAsk(PC, false, false),
        Event.SecureDesktopEnrollEnded(PC, true, ""),
        Event.ProximityAsked(PC),
        Event.TooOldChanged(PC, true),
        Event.DoorbellEnded(PC),
        Event.NetworkStuck,
        Event.LanAnnouncementChanged,
        // Test calls of a PC's audio: Core plays and ends them; the state is left alone.
        Event.CallAudioTestUplink(PC, ByteArray(4)),
        Event.CallAudioTestEnded(PC),
    )

    /** The events that can change what the phone shows. */
    private val shown: List<Event> = listOf(
        Event.DeviceAdded(paired("c", "Laptop", DeviceKind.LAPTOP, 30)),
        Event.DeviceRemoved(PC),
        Event.LinkChanged(PC, Link.Offline(null)),
        Event.PeerInfoChanged(PC, DeviceInfo("Office", DeviceKind.DESKTOP, "windows", "1", null, null)),
        Event.PeerPowerChanged(PHONE, PowerLevel.ASSIST),
        Event.Battery(PHONE, Battery(50u, false, null, null)),
        Event.Ring(PC, true),
        Event.RemoteRing(PC, true),
        Event.Discovered(DiscoveredDevice("n", "Nearby")),
        Event.DiscoveryExpired("n"),
        Event.PairingCode("n", "123456", DeviceInfo("Nearby", DeviceKind.DESKTOP, "windows", "1", null, null), false),
        Event.Paired(paired("n", "Nearby", DeviceKind.DESKTOP, 40)),
        Event.PairingFailed(PairingFailure.Expired),
        Event.Capabilities(PC, listOf(Feature("files.send", FeatureStatus.Available))),
        Event.Transfer(transfer("t", TransferStatus.Running)),
        Event.RemoteInputRequested(PC),
        Event.Proximity(PC, proximityView),
        Event.WakeInfoChanged(PC, true),
        Event.ReconnectChanged(PC, false),
        Event.RemovedByPeer(PC, true),
        Event.BluetoothOnlyChanged(PC, on = true, there = false, possible = true),
        Event.DeckLayout(PC, DeckLayout(emptyList())),
        Event.DeckState(PC, deckState),
        Event.StorageRequested(PC),
    )

    @Test
    fun everyEventKindIsCovered() {
        val kinds = Event::class.java.declaredClasses
            .filter { Event::class.java.isAssignableFrom(it) && it != Event::class.java }
            .map { it.simpleName }
            .toSet()
        val covered = (quiet + shown).map { it.javaClass.simpleName }
        assertEquals("each kind once", covered.size, covered.toSet().size)
        assertEquals(kinds, covered.toSet())
        assertEquals(82, kinds.size)
    }

    @Test
    fun eventsTheUiDoesntShowLeaveTheStateAsItIs() {
        val state = twoDevices()
        for (event in quiet) {
            val kind = event.javaClass.simpleName
            assertSame(kind, state, state.reduce(event))
            assertFalse(kind, event.affectsCoreState())
        }
    }

    @Test
    fun eventsThatCanChangeTheStateAreFolded() {
        for (event in shown) {
            assertTrue(event.javaClass.simpleName, event.affectsCoreState())
        }
    }

    @Test
    fun deviceAddedKeepsOneOfEachInOrder() {
        var state = twoDevices()
        assertEquals(listOf(PC, PHONE), state.devices.map { it.id })
        val pc = state.device(PC)!!
        assertEquals("Desk", pc.name)
        assertEquals(DeviceKind.DESKTOP, pc.kind)
        assertEquals("windows", pc.os)
        assertEquals("Model", pc.model)
        assertEquals(0xFF336699u, pc.accent)
        assertEquals(10L, pc.pairedAt)
        assertTrue(pc.reconnect)
        assertTrue(state.device(PHONE)!!.isAndroid)
        // Paired again: replaced, not added twice; online ones first, then by pairing.
        state = state.reduce(Event.DeviceAdded(paired(PHONE, "Pixel 9", DeviceKind.PHONE, 20, online())))
        assertEquals(listOf(PC, PHONE), state.devices.map { it.id })
        assertEquals("Pixel 9", state.device(PHONE)!!.name)
        state = state.reduce(Event.LinkChanged(PC, Link.Offline(null)))
        assertEquals(listOf(PHONE, PC), state.devices.map { it.id })
    }

    @Test
    fun deviceRemovedForgetsEverythingAboutIt() {
        val queued = QueueItemUi(
            id = "q1",
            peerId = PC,
            peerName = "Desk",
            kind = FfiQueueKind.FILES,
            title = "a.txt",
            detail = "",
            totalBytes = 10L,
            createdAtMs = 0L,
            expiresAtMs = 0L,
            attempts = 0,
            status = FfiQueueStatus.Waiting,
            why = null,
        )
        val settings = ProximitySettings(notify = true, control = true, clipboard = false, level = ProximityLevel.ROOM, deskEnter = null)
        val state = twoDevices()
            .reduce(Event.Ring(PC, true))
            .reduce(Event.RemoteRing(PC, true))
            .reduce(Event.StorageRequested(PC))
            .reduce(Event.Proximity(PC, proximityView))
            .withProximitySettings(PC, settings)
            .copy(
                sendQueue = listOf(queued, queued.copy(id = "q2", peerId = PHONE)),
                webcamRequest = WebcamRequest(PC),
                micRequestFrom = PC,
                keyboardFromPc = setOf(PC, PHONE),
            )

        val removed = state.reduce(Event.DeviceRemoved(PC))
        assertEquals(listOf(PHONE), removed.devices.map { it.id })
        assertEquals(listOf("q2"), removed.sendQueue.map { it.id })
        assertNull(removed.ringingPeer)
        assertTrue(removed.ringingDevices.isEmpty())
        assertNull(removed.storageRequestedFrom)
        assertNull(removed.webcamRequest)
        assertNull(removed.micRequestFrom)
        assertEquals(setOf(PHONE), removed.keyboardFromPc)
        assertTrue(removed.proximitySettings.isEmpty())
        assertTrue(removed.proximity.isEmpty())
    }

    @Test
    fun linkChangesSkipJitterAndClearWhatAnOfflinePcHad() {
        val state = twoDevices()
        assertSame("an unknown device", state, state.reduce(Event.LinkChanged("zz", online())))
        assertSame("a round trip within 3 ms", state, state.reduce(Event.LinkChanged(PC, online(rttMs = 7u))))

        val slower = state.reduce(Event.LinkChanged(PC, online(rttMs = 40u)))
        assertEquals(online(rttMs = 40u), slower.device(PC)!!.link)
        val relayed = state.reduce(Event.LinkChanged(PC, online(relayed = true)))
        assertEquals(online(relayed = true), relayed.device(PC)!!.link)

        val gone = state.copy(keyboardFromPc = setOf(PC), micRequestFrom = PC)
            .reduce(Event.LinkChanged(PC, Link.Offline(100L)))
        assertFalse(gone.device(PC)!!.online)
        assertTrue(gone.keyboardFromPc.isEmpty())
        assertNull(gone.micRequestFrom)

        // Coming online ends a wake.
        val back = gone.withWakeState(PC, WakeState.Waking).reduce(Event.LinkChanged(PC, online()))
        assertEquals(WakeState.Idle, back.device(PC)!!.wakeState)
    }

    @Test
    fun peerInfoPowerBatteryAndCapabilitiesAreKeptPerDevice() {
        var state = twoDevices()
        state = state.reduce(Event.PeerInfoChanged(PC, DeviceInfo("Office", DeviceKind.LAPTOP, "windows", "1", "XPS", null)))
        val pc = state.device(PC)!!
        assertEquals("Office", pc.name)
        assertEquals(DeviceKind.LAPTOP, pc.kind)
        assertEquals("XPS", pc.model)
        assertEquals("no accent keeps the last one", 0xFF336699u, pc.accent)

        state = state.reduce(Event.PeerPowerChanged(PHONE, PowerLevel.ELEVATED))
        assertEquals(PowerLevel.ELEVATED, state.device(PHONE)!!.power)

        val battery = Battery(77u, true, "usb", 30u)
        state = state.reduce(Event.Battery(PHONE, battery))
        assertEquals(battery, state.device(PHONE)!!.battery)

        val features = listOf(Feature("files.send", FeatureStatus.Available))
        state = state.reduce(Event.Capabilities(PC, features))
        assertEquals(features, state.device(PC)!!.features)
        assertTrue(state.device(PC)!!.has("files.send"))
        assertFalse(state.device(PHONE)!!.has("files.send"))

        assertSame("an unknown device", state, state.reduce(Event.PeerPowerChanged("zz", PowerLevel.ASSIST)))
    }

    @Test
    fun wakeReconnectAndDeckAreKeptPerPc() {
        var state = twoDevices().reduce(Event.LinkChanged(PC, Link.Offline(null)))
        state = state.reduce(Event.WakeInfoChanged(PC, true)).withWakeState(PC, WakeState.Waking)
        assertTrue(state.device(PC)!!.canWake)
        assertEquals(WakeState.Waking, state.device(PC)!!.wakeState)
        state = state.reduce(Event.WakeInfoChanged(PC, false))
        assertFalse(state.device(PC)!!.canWake)
        assertEquals("can't wake, so not waking", WakeState.Idle, state.device(PC)!!.wakeState)

        state = state.reduce(Event.ReconnectChanged(PC, false))
        assertFalse(state.device(PC)!!.reconnect)

        state = state.reduce(Event.BluetoothOnlyChanged(PC, on = true, there = false, possible = true))
        assertTrue(state.device(PC)!!.let { it.bluetoothOnly && !it.bluetoothOnlyThere && it.bluetoothOnlyPossible })
        assertFalse(state.device(PHONE)!!.bluetoothOnly)

        val layout = DeckLayout(emptyList())
        state = state.reduce(Event.DeckLayout(PC, layout)).reduce(Event.DeckState(PC, deckState))
        assertEquals(layout, state.device(PC)!!.deckLayout)
        assertEquals(deckState, state.device(PC)!!.deckState)
    }

    @Test
    fun ringingAndProximityFollowTheirPc() {
        var state = twoDevices().reduce(Event.Ring(PC, true))
        assertEquals(PC, state.ringingPeer)
        assertEquals(PC, state.reduce(Event.Ring(PHONE, false)).ringingPeer)
        assertNull(state.reduce(Event.Ring(PC, false)).ringingPeer)

        state = state.reduce(Event.RemoteRing(PC, true)).reduce(Event.RemoteRing(PHONE, true))
        assertEquals(setOf(PC, PHONE), state.ringingDevices)
        assertEquals(setOf(PHONE), state.reduce(Event.RemoteRing(PC, false)).ringingDevices)

        state = state.reduce(Event.Proximity(PC, proximityView))
        assertEquals(proximityView, state.proximity[PC])
        assertNull(state.reduce(Event.Proximity(PC, null)).proximity[PC])
    }

    @Test
    fun discoveryAndPairing() {
        var state = CoreState()
            .reduce(Event.Discovered(DiscoveredDevice("n", null)))
            .reduce(Event.Discovered(DiscoveredDevice("n", "Nearby")))
        assertEquals(listOf(DiscoveredDevice("n", "Nearby")), state.discovered)
        assertTrue(state.reduce(Event.DiscoveryExpired("n")).discovered.isEmpty())

        assertSame("not shown when nobody's pairing", state, state.reduce(Event.PairingFailed(PairingFailure.Rejected)))
        state = state.copy(pairing = PairingState.Connecting("n")).reduce(Event.PairingCode("n", "123456", DeviceInfo("Nearby", DeviceKind.DESKTOP, "windows", "1", null, null), false))
        assertEquals(PairingState.Comparing("n", "123456", "Nearby", DeviceKind.DESKTOP), state.pairing)
        assertEquals(PairingState.Failed(PairingFailure.Declined), state.reduce(Event.PairingFailed(PairingFailure.Declined)).pairing)
        assertEquals(PairingState.Failed(PairingFailure.Cancelled), state.reduce(Event.PairingFailed(PairingFailure.Cancelled)).pairing)
        state = state.reduce(Event.Paired(paired("n", "Nearby", DeviceKind.DESKTOP, 40)))
        assertEquals(PairingState.Paired("Nearby", DeviceKind.DESKTOP), state.pairing)
    }

    @Test
    fun thisPhonesOwnCodeExpiringLeavesThePairingOnScreen() {
        val expired = Event.PairingFailed(PairingFailure.Expired)
        val shown = listOf(
            PairingState.Joining,
            PairingState.Connecting("n"),
            PairingState.Comparing("n", "123456"),
            PairingState.Failed(PairingFailure.Unreachable),
            PairingState.Paired("Nearby", DeviceKind.DESKTOP),
        )
        for (pairing in shown) assertEquals(pairing, CoreState(pairing = pairing).reduce(expired).pairing)
    }

    @Test
    fun aDeviceThatAsksToPairDoesntReplaceWhatTheScreenShows() {
        val tablet = DeviceInfo("Tab", DeviceKind.TABLET, "android", "16", null, null)
        val asked = CoreState().reduce(Event.PairingCode("t", "654321", tablet, true))
        assertEquals("the scanner stays", PairingState.Idle, asked.pairing)
        assertEquals(PairingAsk("t", "654321", "Tab", DeviceKind.TABLET), asked.pairingAsk)

        // Its end goes unseen; an expired QR code isn't its end.
        val over = asked.reduce(Event.PairingFailed(PairingFailure.Declined))
        assertEquals(PairingState.Idle, over.pairing)
        assertNull(over.pairingAsk)
        assertEquals(asked, asked.reduce(Event.PairingFailed(PairingFailure.Expired)))
        // Pairing with another device in the meantime ends it too.
        assertNull(asked.reduce(Event.Paired(paired("n", "Nearby", DeviceKind.DESKTOP, 40))).pairingAsk)
    }

    @Test
    fun transfersShowNewestFirstAndKeepOnlyTheLatestFinished() {
        var state = twoDevices().reduce(Event.Transfer(transfer("r", TransferStatus.Running)))
        for (n in 1..7) {
            state = state.reduce(Event.Transfer(transfer("t$n", TransferStatus.Done(emptyList()))))
        }
        assertEquals(listOf("t7", "t6", "t5", "t4", "t3", "r"), state.transfers.map { it.id })
        assertEquals(MAX_FINISHED_TRANSFERS, state.transfers.count { it.isFinished() })

        // A transfer that moves on is updated where it is.
        state = state.reduce(Event.Transfer(transfer("r", TransferStatus.Paused)))
        assertEquals("r", state.transfers.last().id)
        assertEquals(TransferStatus.Paused, state.transfers.last().status)
    }

    @Test
    fun storageAndRemoteInputRequests() {
        val state = twoDevices()
        assertEquals(PC, state.reduce(Event.StorageRequested(PC)).storageRequestedFrom)
        // A PC asks for the phone's control access; another phone never does.
        assertTrue(state.reduce(Event.RemoteInputRequested(PC)).remoteInputRequested)
        assertSame(state, state.reduce(Event.RemoteInputRequested(PHONE)))
    }

    private companion object {
        const val PC = "pc"
        const val PHONE = "phone"
    }
}
