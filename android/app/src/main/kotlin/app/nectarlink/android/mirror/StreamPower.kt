// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.content.Context
import android.os.Build
import android.os.PowerManager
import android.os.SystemClock
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.service.AwakeRenewal
import app.nectarlink.android.service.NetworkAwake

/**
 * Whether app windows hold the phone awake. From Android 14 they keep running
 * while the phone sleeps, so staying awake does nothing for them there. With
 * its screen off the phone is kept awake on every release, as for mirroring:
 * a panel turned off on a phone that then sleeps can stay dark when it wakes,
 * or light up while it sleeps when it's turned back on.
 */
internal fun appWindowNeedsScreenWakeLock(sdk: Int, stayAwake: Boolean, screenOff: Boolean): Boolean =
    screenOff || (stayAwake && sdk < Build.VERSION_CODES.UPSIDE_DOWN_CAKE)

/**
 * The phone's power while it streams to a PC: its screen ([SCREEN]) or apps
 * in windows of their own ([APPS]). Each says what it wants with [set], and
 * the phone does the most any of them asks for, so neither undoes the other.
 *
 * - While anything streams, [NetworkAwake] keeps the phone on the network
 *   with its screen off (a CPU wake lock and Wi-Fi locks, shared with file
 *   transfers). Without them it dozes, misses the PC's keep-alives, and the
 *   PC drops the connection after 8 s; the stream then restarts every few
 *   seconds.
 * - Stay awake keeps the screen on. Screen off keeps it on too (each source
 *   asks for both), with the panel turned off through Elevated, so apps on
 *   the PC keep running. A screen-capture mirror needs the panel on
 *   ([set]'s needsPanelOn), so then it stays on.
 */
object StreamPower {
    const val SCREEN = "screen"
    const val APPS = "apps"

    private data class Want(val stayAwake: Boolean, val screenOff: Boolean, val needsPanelOn: Boolean, val mayLock: Boolean)

    private val wants = HashMap<String, Want>()
    private var screen: PowerManager.WakeLock? = null
    /** Whether taking [screen] lights the phone. */
    private var screenWakes = true
    /** [screen]'s stand-in for a stream in use for long ([used]). */
    private var screenRenewed: PowerManager.WakeLock? = null
    private val renewal = AwakeRenewal()
    /** What Elevated was last told; the panel is on until something turns it off. */
    private var panelOff = false

    /** Whether a stream has the phone's screen turned off now. */
    val dark: Boolean @Synchronized get() = panelOff

    /**
     * [source] streams ([streaming]), and wants the phone kept awake or its
     * screen off, or needs the panel on ([needsPanelOn]) whatever the others want. With
     * [mayLock] the screen goes off by itself as usual, whoever wants it kept awake.
     */
    @Synchronized
    fun set(
        context: Context,
        source: String,
        streaming: Boolean,
        stayAwake: Boolean = false,
        screenOff: Boolean = false,
        needsPanelOn: Boolean = false,
        mayLock: Boolean = false,
    ) {
        val before = if (streaming) wants.put(source, Want(stayAwake, screenOff, needsPanelOn, mayLock)) else wants.remove(source)
        // What the others hold comes back after it. The phone may have been locked meanwhile, which ended it.
        apply(context.applicationContext, wake = streaming || before?.mayLock != true)
    }

    /**
     * Video or sound just went to a PC: what holds the phone awake is renewed now and then, so it
     * lasts as long as the stream is in use. Called for every packet.
     */
    fun used(context: Context) {
        if (renewal.due(SystemClock.elapsedRealtime())) renew(context.applicationContext)
    }

    @Suppress("DEPRECATION")
    @Synchronized
    private fun renew(context: Context) {
        if (wants.isEmpty()) return
        NetworkAwake.hold(context, HOLD, HOLD_MAX_MS)
        if (screen == null) return
        // Taking [screen] again would light a screen turned off with the power button: it wakes
        // the phone (ACQUIRE_CAUSES_WAKEUP). This one only keeps on what's on.
        screenRenewed = hold(screenRenewed, true) {
            context.getSystemService(PowerManager::class.java)
                ?.newWakeLock(PowerManager.SCREEN_BRIGHT_WAKE_LOCK, "nectarlink:mirror")
        }
    }

    @Suppress("DEPRECATION")
    private fun apply(context: Context, wake: Boolean) {
        val streaming = wants.isNotEmpty()
        app.nectarlink.android.banking.AssistOnDemand.streaming(context, streaming)
        val off = wants.values.any { it.screenOff } && wants.values.none { it.needsPanelOn }
        val awake = wants.values.any { it.stayAwake } && wants.values.none { it.mayLock }
        val power = context.getSystemService(PowerManager::class.java)

        // Renewed on every change and while packets go out ([used]); one that hangs lets go by itself.
        if (streaming) renewal.taken(SystemClock.elapsedRealtime())
        if (streaming) NetworkAwake.hold(context, HOLD, HOLD_MAX_MS) else NetworkAwake.release(context, HOLD)
        // One that was taken without waking the phone is made anew for a stream that starts.
        if (wake && !screenWakes) screen = hold(screen, false) { null }
        if (screen == null) screenWakes = wake
        screen = hold(screen, awake) {
            power?.newWakeLock(
                PowerManager.SCREEN_BRIGHT_WAKE_LOCK or (if (wake) PowerManager.ACQUIRE_CAUSES_WAKEUP else 0),
                "nectarlink:mirror",
            )
        }
        if (!awake) screenRenewed = hold(screenRenewed, false) { null }
        if (panelOff != off) {
            panelOff = off
            Elevated.setScreenOff(off)
        }
    }

    /** Holds [lock] (made with [make] the first time) while [on], releases it otherwise. */
    private fun hold(lock: PowerManager.WakeLock?, on: Boolean, make: () -> PowerManager.WakeLock?): PowerManager.WakeLock? {
        if (!on) {
            lock?.let { if (it.isHeld) runCatching { it.release() } }
            return null
        }
        val held = (lock ?: make()?.apply { setReferenceCounted(false) }) ?: return null
        runCatching { held.acquire(HOLD_MAX_MS) }
        return held
    }

    private const val HOLD = "stream"
    private const val HOLD_MAX_MS = 4 * 60 * 60 * 1000L
}
