// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.proximity

import app.nectarlink.core.ProximityRadio
import app.nectarlink.core.ProximityScanTarget
import java.util.UUID

/*
 * Proximity awareness (#862): the phone listens for its PCs' Bluetooth
 * beacons and the core judges nearness from what it hears. What to listen
 * for, and when to start again, is decided here, with no Android types, so
 * it's tested without a radio (the emulator has none). ProximityMonitor runs
 * it against Android's scanner.
 */

/**
 * What one Bluetooth scan listens for: beacon frames (manufacturer data for
 * company `0xFFFF`, as lowercase hex) and service UUIDs (a macOS PC's beacon,
 * lowercase), and whether to listen hard ("Measure where I sit").
 */
data class ScanSpec(val frames: Set<String>, val uuids: Set<String>, val fast: Boolean = false) {
    fun frameBytes(): List<ByteArray> = frames.map(::hexBytes)
}

/** A Bluetooth LE scanner: Android's, or a fake in tests. */
interface BleScanner {
    interface Listener {
        /** A beacon was heard: manufacturer data, or a UUID's 16 bytes, at [rssi] dBm. */
        fun heard(data: ByteArray, rssi: Int)

        /** Android stopped the scan, or never started it. */
        fun failed()
    }

    /** Listens for [spec] in place of any scan running; false when it couldn't start. */
    fun start(spec: ScanSpec, listener: Listener): Boolean

    fun stop()
}

/**
 * Keeps at most one scan running, the one asked for last. A new one starts
 * only when what to listen for changes: a PC's frames roll over every
 * 15 minutes, or a PC is added or dropped. Android ignores a sixth start
 * within 30 s without a word, so this keeps to [MAX_STARTS] and says when to
 * try again instead.
 */
class ProximityScanPlanner(private val scanner: BleScanner, private val listener: BleScanner.Listener) {
    /** The scan running now, if any. */
    var running: ScanSpec? = null
        @Synchronized get
        private set

    /** When the recent starts were, oldest first. */
    private val starts = ArrayDeque<Long>()

    /** How many scans in a row stopped by themselves with nothing heard. */
    private var failures = 0

    /**
     * Brings the scan in line with [wanted] at [nowMs] (unix ms). Returns when
     * to call again: the next beacon window while listening, sooner when a
     * start was held back or failed; null when there's nothing to listen for.
     */
    @Synchronized
    fun apply(wanted: ScanSpec?, nowMs: Long): Long? {
        if (wanted == null) {
            if (running != null) {
                scanner.stop()
                running = null
            }
            return null
        }
        val nextWindow = nextWindowAtMs(nowMs)
        if (wanted == running) return nextWindow
        // One that keeps stopping by itself waits longer each time.
        val retryAt = (starts.lastOrNull() ?: 0L) + backoffMs(failures)
        if (failures > 0 && nowMs in (starts.lastOrNull() ?: 0L) until retryAt) return minOf(retryAt, nextWindow)
        // A clock set back counts as long ago.
        while (starts.isNotEmpty() && (nowMs - starts.first() >= START_PERIOD_MS || nowMs < starts.first())) {
            starts.removeFirst()
        }
        if (starts.size >= MAX_STARTS) return minOf(starts.first() + START_PERIOD_MS, nextWindow)
        starts.addLast(nowMs)
        return if (scanner.start(wanted, listener)) {
            running = wanted
            nextWindow
        } else {
            running = null
            minOf(nowMs + RETRY_MS, nextWindow)
        }
    }

    /** The scan stopped by itself: [apply] starts it again, later each time it happens in a row. */
    @Synchronized
    fun failed() {
        running = null
        failures++
    }

    /** A beacon was heard, or Bluetooth came back on: a scan works, or may again. */
    @Synchronized
    fun works() {
        failures = 0
    }

    companion object {
        /** Starts allowed per [START_PERIOD_MS]. Android allows five; one is kept spare. */
        const val MAX_STARTS = 4
        const val START_PERIOD_MS = 30_000L

        /** How long to wait before trying a failed scan again. */
        const val RETRY_MS = 30_000L

        /** How long after a start the next may come, once [failures] in a row stopped by themselves. */
        internal fun backoffMs(failures: Int): Long =
            if (failures <= 0) 0L else (RETRY_MS shl (failures - 1).coerceAtMost(5)).coerceAtMost(WINDOW_MS)

        /** A beacon window (`nectarlink_core::beacon::WINDOW_SECS`). */
        const val WINDOW_MS = 15 * 60 * 1000L

        /** Past the window's start, so the core has moved to it too. */
        const val WINDOW_SLACK_MS = 2_000L

        /** Bytes in a beacon frame: `NCTR\x02` and an 8-byte tag. */
        const val FRAME_LEN = 13

        /** When the next beacon window starts (a little after), for [nowMs] in unix ms. */
        fun nextWindowAtMs(nowMs: Long): Long = (Math.floorDiv(nowMs, WINDOW_MS) + 1) * WINDOW_MS + WINDOW_SLACK_MS

        /**
         * What to listen for: every frame and UUID of [targets], or null when
         * there's nothing to listen for or the phone can't ([radio]).
         */
        fun scanSpec(targets: List<ProximityScanTarget>, radio: ProximityRadio, fast: Boolean = false): ScanSpec? {
            if (radio != ProximityRadio.ON) return null
            val frames = targets.flatMap { it.frames }.filter { it.size == FRAME_LEN }.map(::hex).toSet()
            val uuids = targets.flatMap { it.uuids }.mapNotNull(::normalUuid).toSet()
            if (frames.isEmpty() && uuids.isEmpty()) return null
            return ScanSpec(frames, uuids, fast)
        }

        /**
         * Whether this phone can listen: Android 12 or newer (older ones need
         * location to scan, which NectarLink never asks for), Nearby devices
         * allowed, and Bluetooth on.
         */
        fun radio(sdk: Int, bluetoothOn: Boolean, scanAllowed: Boolean): ProximityRadio = when {
            sdk < ANDROID_12 || !scanAllowed -> ProximityRadio.NO_PERMISSION
            !bluetoothOn -> ProximityRadio.OFF
            else -> ProximityRadio.ON
        }

        /** Android 12, where Nearby devices lets an app scan without location. */
        const val ANDROID_12 = 31

        /** A service UUID's 16 bytes, most significant first, as the core matches them. */
        fun uuidBytes(uuid: UUID): ByteArray = java.nio.ByteBuffer.allocate(16)
            .putLong(uuid.mostSignificantBits)
            .putLong(uuid.leastSignificantBits)
            .array()

        private fun normalUuid(text: String): String? =
            runCatching { UUID.fromString(text.trim()).toString() }.getOrNull()
    }
}

private const val HEX_DIGITS = "0123456789abcdef"

internal fun hex(bytes: ByteArray): String = buildString(bytes.size * 2) {
    for (b in bytes) {
        val v = b.toInt() and 0xFF
        append(HEX_DIGITS[v shr 4])
        append(HEX_DIGITS[v and 0x0F])
    }
}

internal fun hexBytes(text: String): ByteArray = ByteArray(text.length / 2) { i ->
    text.substring(i * 2, i * 2 + 2).toInt(16).toByte()
}
