// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.database.ContentObserver
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import androidx.core.content.ContextCompat
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.elevated.LoopbackAdb
import app.nectarlink.android.usb.AdbState
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Whether one paired PC has USB debugging access to this phone right now (#1699), over its
 * cable or Wireless debugging. Such a PC can already tap, type and change anything here
 * (`adb shell`), NectarLink's own screens included, so [PcInput] doesn't hold it back there.
 *
 * How it's known (`docs/protocol/elevated-usb.md` §4): the core sends that PC a one-time code
 * over the PC's own session, and the PC has to hand it back through this phone's shell, to
 * [app.nectarlink.android.usb.AdbProbeProvider], which reads the caller's UID. Android lets in
 * only computers whose debugging key it accepted. Nobody has to tap anything here for it. A PC
 * that was let in before but can't reach this phone's debugging now shows nothing, and gets
 * nothing: the phone can't tell whether it would still be let in.
 *
 * With Wireless debugging the PC's adb can lose this phone while both are on one network: it
 * finds phones by what they announce, which doesn't always get from Wi-Fi to a PC on a network
 * cable (#1857). So when the PC doesn't show it, the phone asks once more and says where its
 * debugging listens. That decides nothing: the code still has to come back through the shell.
 */
internal object PcAdbAccess {
    private const val TAG = "PcAdbAccess"

    private val proofs = AdbProofs(SystemClock::elapsedRealtime)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var watching = false

    /** The ports tried at most: another app here can answer as Wireless debugging does. */
    private const val MAX_PORTS = 2

    /** What a PC that may not tap on NectarLink's screens is missing, and what the phone says then. */
    internal enum class Missing(val message: Int) {
        DEBUGGING(R.string.pc_input_debugging_off),
        /** It's being asked. */
        ANSWER(R.string.pc_input_checking),
        PC_SETTING(R.string.pc_input_pc_setting),
        PC_UPDATE(R.string.pc_input_own_screen),
        /** Its adb doesn't reach this phone. */
        CONNECTION(R.string.pc_input_not_reached),
    }

    /** [debugging]: on here. [shows] and [usesAdb]: what the PC offers, null when not known. */
    internal fun missing(debugging: Boolean, asking: Boolean, shows: Boolean?, usesAdb: Boolean?): Missing = when {
        !debugging -> Missing.DEBUGGING
        asking -> Missing.ANSWER
        shows == false && usesAdb == false -> Missing.PC_SETTING
        shows == false -> Missing.PC_UPDATE
        else -> Missing.CONNECTION
    }

    /** What [pcId], which was just held back, is missing now. */
    fun missing(context: Context, pcId: String): Missing {
        val core = (context.applicationContext as? NectarlinkApplication)?.coreIfInitialized()
        return missing(
            debugging = AdbState.debugging(context),
            asking = proofs.askingFor(pcId) != null,
            shows = core?.pcShowsAdbAccess(pcId),
            usesAdb = core?.pcUsesAdb(pcId),
        )
    }

    /** Whether [pcId] has shown it. Cheap: asked for every tap. */
    fun holds(pcId: String): Boolean = proofs.holds(pcId)

    /** Whether [pcId] was asked within the last [ms] and its answer isn't here yet. */
    fun justAsked(pcId: String, ms: Long): Boolean = proofs.askingFor(pcId)?.let { it < ms } == true

    /**
     * Asks [pcId] in the background, when there's something to ask ([AdbProofs.ask]). [blocked]:
     * the PC was just held back for want of it. [onRefused] runs when it doesn't show it.
     */
    fun refresh(context: Context, pcId: String, blocked: Boolean = false, onRefused: () -> Unit = {}) {
        val app = context.applicationContext as? NectarlinkApplication ?: return
        watch(app)
        val ticket = proofs.ask(pcId, blocked) ?: return
        scope.launch {
            val before = proofs.holds(pcId)
            val proved = try {
                app.core.pcHasAdbAccess(pcId) ||
                    ((blocked || PcInput.usesOwnScreen(pcId)) && showsWithPort(app, pcId))
            } catch (e: Throwable) {
                proofs.answered(pcId, ticket, proved = false)
                throw e
            }
            // The cable or debugging changed meanwhile: the answer is about before.
            if (!proofs.answered(pcId, ticket, proved)) return@launch refresh(app, pcId, blocked, onRefused)
            val now = proofs.holds(pcId)
            if (now != before) Log.i(TAG, if (now) "a PC showed its USB debugging access" else "a PC no longer has USB debugging access")
            if (!now) return@launch onRefused()
            // Still on one of NectarLink's screens by then: asked again before the proof runs out.
            delay(AdbProofs.RENEW_MS)
            if (PcInput.usesOwnScreen(pcId)) refresh(app, pcId)
        }
    }

    /** Asks [pcId] once more, with the port this phone's Wireless debugging listens on. */
    private suspend fun showsWithPort(app: NectarlinkApplication, pcId: String): Boolean {
        if (!AdbState.wirelessDebugging(app) || app.core.pcShowsAdbAccess(pcId) != true) return false
        val ports = LoopbackAdb.connectPorts(LoopbackAdb.openPorts())
        return ports.take(MAX_PORTS).any { app.core.pcHasAdbAccess(pcId, it) }
    }

    /** Forgets every proof as soon as the cable comes out or debugging is turned on or off. */
    @Synchronized
    private fun watch(app: Context) {
        if (watching) return
        watching = true
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                if (!isInitialStickyBroadcast && !intent.getBooleanExtra("connected", false)) proofs.changed()
            }
        }
        val observer = object : ContentObserver(Handler(Looper.getMainLooper())) {
            override fun onChange(selfChange: Boolean) = proofs.changed()
        }
        runCatching {
            ContextCompat.registerReceiver(app, receiver, IntentFilter(AdbState.USB_STATE), ContextCompat.RECEIVER_NOT_EXPORTED)
            for (uri in AdbState.settings()) app.contentResolver.registerContentObserver(uri, false, observer)
        }.onFailure { Log.i(TAG, "can't watch the cable and debugging", it) }
    }
}
