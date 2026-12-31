// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.core.DeviceInfo
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Event
import app.nectarlink.core.EventListener
import app.nectarlink.core.Feature
import app.nectarlink.core.FeatureStatus
import app.nectarlink.core.Link
import app.nectarlink.core.PairedDevice
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * What a start, a stop and a restart do to the state (W0-AND-PIN).
 *
 * Core itself can't be built in a unit test: its constructor reaches a dozen
 * Android services and start() loads the native node. So these tests drive the
 * fold in onEvent() the way Core does ([affectsCoreState] then [CoreState.reduce]).
 * The starts and stops themselves are in [CoreRunTest].
 */
class CoreLifecyclePinTest {

    // ---- A fake listener: what Core.onEvent does with each event ----

    /** Folds events as Core.onEvent does: only the ones that change what the UI shows. */
    private class FakeListener : EventListener {
        var state = CoreState()
        val seen = mutableListOf<Event>()
        var folds = 0

        override fun onEvent(event: Event) {
            seen += event
            if (event.affectsCoreState()) {
                folds++
                state = state.reduce(event)
            }
        }
    }

    private fun paired(id: String, name: String, kind: DeviceKind, pairedAt: Long) = PairedDevice(
        id = id,
        info = DeviceInfo(name, kind, if (kind == DeviceKind.PHONE) "android" else "windows", "1", "Model", 0xFF336699u),
        pairedAt = pairedAt,
        link = Link.Offline(null),
        canWake = false,
        reconnect = true,
    )

    private fun online() = Link.Online(relayed = false, usb = false, rttMs = 5u)

    /** What a starting node sends: its devices, who is online, and what each one offers. */
    private val startLog: List<Event> = listOf(
        Event.DeviceAdded(paired(PC, "Desk", DeviceKind.DESKTOP, 10)),
        Event.DeviceAdded(paired(LAPTOP, "Laptop", DeviceKind.LAPTOP, 20)),
        Event.LinkChanged(PC, online()),
        Event.Capabilities(PC, listOf(Feature("files.send", FeatureStatus.Available))),
        Event.LinkChanged(LAPTOP, online()),
        // Events the UI doesn't show: delivered, never folded.
        Event.ClipboardHistoryChanged,
        Event.ContactsChanged(PC),
    )

    private fun replay(listener: FakeListener, log: List<Event>) = log.forEach(listener::onEvent)

    @Test
    fun aDuplicateStartDeliveringTheSameDevicesTwiceKeepsOneOfEach() {
        // Two starts at once used to start two nodes with one identity; if a node
        // ever replays its devices, each must still show once.
        val listener = FakeListener()
        replay(listener, startLog)
        val once = listener.state
        // Only the five that change what the UI shows are folded.
        assertEquals(5, listener.folds)
        assertEquals(startLog, listener.seen)
        assertTrue(once.devices.all { it.online } && once.device(PC)!!.has("files.send"))
        replay(listener, startLog)

        assertEquals(listOf(PC, LAPTOP), listener.state.devices.map { it.id })
        assertEquals(once.devices, listener.state.devices)
    }

    @Test
    fun stopThenRestartReplayComesBackToTheSameDevices() {
        val listener = FakeListener()
        replay(listener, startLog)
        val before = listener.state

        // What stop() does to the state: every device offline, nothing ringing.
        listener.state = listener.state.withDevicesOffline().copy(status = CoreStatus.Starting)
        assertTrue(listener.state.devices.none { it.online })

        replay(listener, startLog)
        assertEquals(before.devices, listener.state.devices)
    }

    @Test
    fun aRestartedNodesDeviceAddedDropsWhatThePeerOfferedUntilItSaysAgain() {
        val listener = FakeListener()
        replay(listener, startLog)
        assertTrue(listener.state.device(PC)!!.has("files.send"))

        // The device comes again (a new node run): its features come only with Capabilities.
        listener.onEvent(Event.DeviceAdded(paired(PC, "Desk", DeviceKind.DESKTOP, 10)))
        assertEquals(emptyList<Feature>(), listener.state.device(PC)!!.features)
        assertFalse(listener.state.device(PC)!!.has("files.send"))
        assertFalse(listener.state.device(PC)!!.usable("files.send"))
    }

    @Test
    fun eventsForADeviceThatIsGoneChangeNothing() {
        val listener = FakeListener()
        replay(listener, startLog)
        listener.onEvent(Event.DeviceRemoved(LAPTOP))
        val after = listener.state

        // A late event from the removed device's old session.
        listener.onEvent(Event.LinkChanged(LAPTOP, online()))
        listener.onEvent(Event.Capabilities(LAPTOP, listOf(Feature("files.send", FeatureStatus.Available))))

        assertSame(after, listener.state)
        assertNull(listener.state.device(LAPTOP))
    }

    private companion object {
        const val PC = "pc"
        const val LAPTOP = "laptop"
    }
}
