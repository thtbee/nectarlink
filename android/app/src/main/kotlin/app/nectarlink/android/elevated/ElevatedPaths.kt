// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import app.nectarlink.android.core.Device
import app.nectarlink.core.Link

/**
 * Which way Elevated starts its helper, and how soon it starts it again (#1272).
 *
 * A phone plugged into a PC with USB debugging on keeps to the cable: the PC
 * is asked to start the helper before Wireless debugging is turned on or
 * tried, and for a short while after a helper the PC started ends with the
 * cable still in, only the PC is asked (its tunnel comes back a moment after
 * a blip). Before, a phone also set up for Wireless debugging went there
 * first each time the helper had to start again, so Wi-Fi coming on while it
 * was plugged in moved it off the cable.
 */
internal object ElevatedPaths {
    enum class Path { Root, Shizuku, Usb, WirelessDebugging }

    /** How long after a helper started over USB ended, with the cable still in, only the PC is asked. */
    const val USB_GRACE_MS = 30_000L

    /**
     * The ways [Elevated.start] tries, in order. Root and Shizuku are the user's
     * own choice and come first. A cable to a PC ([usbCable]) comes before
     * Wireless debugging, which is left out during [usbGrace]. Without a cable
     * Android reported, the PC is still asked last, as before.
     */
    fun order(root: Boolean, shizuku: Boolean, paired: Boolean, usbCable: Boolean, usbGrace: Boolean): List<Path> =
        buildList {
            if (root) add(Path.Root)
            if (shizuku) add(Path.Shizuku)
            if (usbCable) add(Path.Usb)
            if (paired && !(usbCable && usbGrace)) add(Path.WirelessDebugging)
            if (!usbCable) add(Path.Usb)
        }

    /**
     * The devices asked to start the helper over USB, in order: connected PCs
     * that offer it ([offers]), the ones on a cable first. A PC may also reach
     * this phone's adb over Wi-Fi, so the others are asked too.
     */
    fun usbStarters(devices: List<Device>, offers: (Device) -> Boolean): List<Device> =
        devices.filter { it.online && !it.isAndroid && offers(it) }
            .sortedByDescending { pc -> (pc.link as? Link.Online)?.let { it.usb || it.usbNetwork } == true }

    /** Whether a helper that ended at [endedAt] (over USB, or null) still holds Wireless debugging back at [now]. */
    fun inUsbGrace(endedAt: Long?, now: Long): Boolean = endedAt != null && now - endedAt in 0 until USB_GRACE_MS

    /**
     * Whether a network change (Wi-Fi coming or going, Wireless debugging turned on)
     * starts Elevated: never while a helper runs, however it was started, and not
     * while it's held or a helper that kept ending is waited out ([HelperRestarts.holdsOff]).
     */
    fun startsOnNetworkChange(running: Boolean, held: Boolean, holdingOff: Boolean): Boolean =
        !running && !held && !holdingOff
}

/**
 * How long Elevated waits before it starts its helper again (#1272). Failed
 * tries wait longer each time ([delays]), as before. A helper that started but
 * ended within [steadyMs] doesn't count as working either: the next start
 * waits longer for each one in a row, until one runs steadily. Before, each
 * start reset the wait, so a helper that kept ending was started every two
 * seconds for as long as the cause lasted. Times are [android.os.SystemClock.uptimeMillis].
 */
internal class HelperRestarts(private val delays: LongArray, private val steadyMs: Long = STEADY_MS) {
    /** Tries in a row that didn't start a helper. */
    private var failures = 0
    /** Helpers in a row that ended within [steadyMs]. */
    private var shortRuns = 0
    private var upSince: Long? = null
    private var downAt: Long? = null

    /** A helper came up at [now]. */
    @Synchronized fun up(now: Long) {
        failures = 0
        upSince = now
    }

    /** The helper ended by itself at [now]. Once per helper: a second call is ignored. */
    @Synchronized fun down(now: Long) {
        val since = upSince ?: return
        upSince = null
        downAt = now
        shortRuns = if (now - since < steadyMs) shortRuns + 1 else 0
    }

    /** Elevated stopped the helper itself: that isn't a helper ending early. */
    @Synchronized fun stopped() {
        upSince = null
    }

    /** The wait before the next try, which counts as one more. */
    @Synchronized fun nextWait(): Long {
        val wait = delays[(failures + shortRuns).coerceAtMost(delays.lastIndex)]
        failures++
        return wait
    }

    /** A start that worked, or nothing left to retry: failed tries start over. */
    @Synchronized fun retriesDone() {
        failures = 0
    }

    /** The network changed: failed tries start over, a helper that keeps ending is still waited out. */
    @Synchronized fun networkChanged() {
        failures = 0
    }

    /**
     * How long a start nobody asked for (a network change, a PC's link coming up)
     * still waits at [now]: only after a helper ended early, for as long as the
     * next retry would wait. 0 when it may start.
     */
    @Synchronized fun holdOffLeft(now: Long): Long {
        val at = downAt ?: return 0
        if (shortRuns == 0 || upSince != null) return 0
        return (at + delays[shortRuns.coerceAtMost(delays.lastIndex)] - now).coerceAtLeast(0)
    }

    /** Whether a start nobody asked for waits at [now] ([holdOffLeft]). */
    fun holdsOff(now: Long): Boolean = holdOffLeft(now) > 0

    /** Stopped, set up again or asked by the user: everything starts over. */
    @Synchronized fun reset() {
        failures = 0
        shortRuns = 0
        upSince = null
        downAt = null
    }

    companion object {
        /** A helper that ran this long worked. */
        const val STEADY_MS = 30_000L
    }
}
