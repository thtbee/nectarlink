// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.content.Context
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.CoreRun
import app.nectarlink.android.core.CoreRuns
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.Device
import app.nectarlink.android.core.InputBacklog
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Feature
import app.nectarlink.core.FeatureStatus
import app.nectarlink.core.Link
import app.nectarlink.core.NectarlinkException
import app.nectarlink.core.NectarlinkNode
import app.nectarlink.core.NoHandle
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineExceptionHandler
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking

/** Control PC with a PC that isn't there: the real screen and the real [Core], over a node that sends nothing. */
internal class ControlPcScene(context: Context) {
    /** A PC that allows control, and writes down what it gets. */
    private class Allowing : NectarlinkNode(NoHandle) {
        val got = mutableListOf<String>()
        var refuses = false
        override suspend fun remoteCheck(id: String) { if (refuses) throw NectarlinkException.Denied() }
        override suspend fun remoteButton(id: String, button: String, action: String) { got += "$button $action" }
        override suspend fun remoteKey(id: String, key: String, mods: List<String>) { got += "key ${(mods + key).joinToString("+")}" }
        override suspend fun remoteText(id: String, text: String) { got += "text $text" }
        override suspend fun remoteGesture(id: String, gesture: String) { got += "gesture $gesture" }
        override suspend fun remoteSlide(id: String, action: String) { got += "slide $action" }
        override suspend fun remoteMove(id: String, dx: Float, dy: Float) { got += "move" }
        override suspend fun remoteScroll(id: String, dx: Float, dy: Float, fast: Boolean) { got += "scroll" }
        override suspend fun remoteLaser(id: String, on: Boolean, x: Float, y: Float) { got += "laser $on" }
        override suspend fun remoteHold(id: String, keys: List<String>, buttons: List<String>) {
            if (refuses) throw NectarlinkException.Denied()
            got += "hold ${keys.joinToString("+")}|${buttons.joinToString("+")}"
        }
        var screenAsks = 0
        var screenAnswer: NectarlinkException? = null
        override suspend fun startPcMirror(
            pcId: String, maxSize: UInt, fps: UInt, bitrate: UInt, watch: String?, display: UInt?, sound: Boolean, window: String?, camera: Boolean,
        ) {
            screenAsks++
            screenAnswer?.let { throw it }
        }
        override suspend fun pcDisplays(pcId: String, wantPreviews: Boolean) = emptyList<app.nectarlink.core.PcDisplay>()
        val monitors = mutableListOf<String>()
        override suspend fun startPcMonitor(
            pcId: String, maxSize: UInt, fps: UInt, bitrate: UInt, sound: Boolean, width: UInt, height: UInt,
        ) {
            monitors += "${width}x$height"
            screenAnswer?.let { throw it }
        }
        val pads = mutableListOf<Pair<PadSnapshot, Boolean>>()
        var unplugged = 0
        var padAnswer: NectarlinkException? = null
        override suspend fun remotePad(
            id: String, buttons: UShort, lt: UByte, rt: UByte, lx: Short, ly: Short, rx: Short, ry: Short, reliable: Boolean,
        ) {
            if (reliable) padAnswer?.let { throw it }
            pads += PadSnapshot(buttons.toInt(), lt.toInt(), rt.toInt(), lx.toInt(), ly.toInt(), rx.toInt(), ry.toInt()) to reliable
        }
        override suspend fun remotePadOff(id: String) { unplugged++ }
        override suspend fun mirrorStop(pcId: String, session: UInt) = Unit
        override suspend fun stopPcMirror(pcId: String) = Unit
        override suspend fun deckPress(id: String, tile: String) { got += "deck $tile" }
    }

    private val node = Allowing()

    /** Control is turned off at the PC, or on again. */
    var refuses by node::refuses

    /** What the PC got of the controller, each with whether the phone waited for the answer, and how often it was unplugged. */
    val pads: MutableList<Pair<PadSnapshot, Boolean>> by node::pads
    val unplugged by node::unplugged

    /** What the PC answers instead of a yes when a controller is plugged in. */
    var padAnswer by node::padAnswer

    /** How often the PC was asked for its screen, and what it answers instead of a yes. */
    val screenAsks by node::screenAsks
    var screenAnswer by node::screenAnswer

    /** The monitors the PC was asked to make of this phone, as "720x1600". */
    val monitors: List<String> by node::monitors

    val core = Core(context, CoroutineScope(SupervisorJob() + Dispatchers.Unconfined + CoroutineExceptionHandler { _, _ -> }))

    init {
        // What's launched on the run waits for good; what's queued for the node is there for [sent].
        run(object : CoroutineDispatcher() {
            override fun dispatch(context: CoroutineContext, block: Runnable) = Unit
        })
    }

    /** The core runs, so asking for the PC's screen reaches the PC, and at once. */
    fun running() = run(Dispatchers.Unconfined)

    /** A run that's up, with [node]. */
    private fun run(on: CoroutineDispatcher) {
        val run = CoreRun(Any(), CoroutineScope(on), InputBacklog(), stopAsked = { false }, closeNode = {})
        runBlocking { run.open { node } }
        CoreRuns::class.java.getDeclaredField("current").apply { isAccessible = true }.set(field("runs").get(core), run)
    }

    /** Shows [devices] as paired. */
    fun paired(vararg devices: Device) {
        @Suppress("UNCHECKED_CAST")
        (field("_state").get(core) as MutableStateFlow<CoreState>).value = CoreState(devices = devices.toList())
    }

    /** What the PC got since the last time, in order; the same several times in a row once. */
    fun sent(): List<String> {
        @Suppress("UNCHECKED_CAST")
        val waiting = CoreRun::class.java.getDeclaredField("remoteOps").apply { isAccessible = true }
            .get((field("runs").get(core) as CoreRuns).current) as Channel<suspend (NectarlinkNode) -> Unit>
        while (true) {
            val op = waiting.tryReceive().getOrNull() ?: break
            runBlocking { op(node) }
        }
        val got = node.got.toList()
        node.got.clear()
        return got.filterIndexed { i, it -> i == 0 || got[i - 1] != it || listOf("move", "scroll", "hold").none(it::startsWith) }
    }

    private fun field(name: String) = Core::class.java.getDeclaredField(name).apply { isAccessible = true }

    companion object {
        /** A Windows PC where keys can stay down too. */
        fun holding(): Device = pc().let { it.copy(features = it.features + Feature("input.hold", FeatureStatus.Available)) }

        /** A Windows PC with everything 0.1.8 has. */
        fun pc(
            features: List<String> = listOf("input.remote", "input.gamepad", "input.gestures", "input.magnifier", "mirror.windows", "mirror.displays"),
            kind: DeviceKind = DeviceKind.DESKTOP,
            os: String = "windows",
        ) = Device(
            id = "pc",
            name = "Studio PC",
            kind = kind,
            os = os,
            model = null,
            pairedAt = 1,
            link = Link.Online(relayed = false, usb = false, rttMs = 5u),
            features = features.map { Feature(it, FeatureStatus.Available) },
        )
    }
}
