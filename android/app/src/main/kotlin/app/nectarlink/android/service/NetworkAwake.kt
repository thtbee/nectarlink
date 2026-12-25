// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.service

import android.content.Context
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock

/**
 * Keeps the phone on the network at full speed while something needs it: a
 * stream to a PC ([app.nectarlink.android.mirror.StreamPower]) or a file
 * transfer ([app.nectarlink.android.files.TransferPower]). Each holds by a key
 * of its own for a while and renews; the locks stay while any hold is left,
 * go when the last one lets go or runs out ([AwakeHolds]), and the CPU lock
 * carries the latest end time too, so the system drops it even if this
 * process never looks again.
 *
 * Two kinds of lock:
 * - A partial wake lock keeps the CPU running with the screen off, so the
 *   core reads packets and answers keep-alives as they come instead of after
 *   the phone wakes from suspend.
 * - Wi-Fi locks keep the radio out of power save. In power save the access
 *   point holds the phone's packets until the next beacon, about every 100 ms,
 *   so round trips on a LAN grow from a few ms to 100-300 ms and a transfer
 *   crawls (a 34 MB send ran at 1-4 MB/s with 104-274 ms round trips).
 *
 * Which Wi-Fi lock works where, so both are held:
 * - WIFI_MODE_FULL_HIGH_PERF keeps Wi-Fi out of power save "even when the
 *   device screen is off or the acquiring application is running in the
 *   background", but it's deprecated in API 34 and "automatically replaced
 *   with WIFI_MODE_FULL_LOW_LATENCY with all the restrictions documented on
 *   that lock" (developer.android.com/reference/android/net/wifi/WifiManager).
 *   In AOSP's WifiLockManager.acquireWifiLock the swap happens from Android 14
 *   when DeviceConfig wifi/high_perf_lock_deprecated is set, and it defaults
 *   to true (DeviceConfigFacade on android14-release, android15-release and
 *   main); a device whose maker turned it off still honours HIGH_PERF.
 * - WIFI_MODE_FULL_LOW_LATENCY (API 29) also turns power save off, but
 *   WifiLockManager only counts it while the screen is on and the app is
 *   IMPORTANCE_FOREGROUND, the app on screen: a foreground service doesn't
 *   count (canActivateLowLatencyLock, isAppForeground).
 *
 * So on Android 8 to 13 the radio stays awake with the screen on or off. On
 * Android 14 to 17 it does while NectarLink is on screen; with the screen
 * off or another app in front, no lock an app can hold keeps it out of power
 * save, and the CPU lock is what's left. A Wi-Fi lock does nothing while the
 * phone isn't on Wi-Fi (getStrongestLockMode needs a connected access point).
 */
object NetworkAwake {
    private const val TAG = "nectarlink:network"

    /** The CPU lock is taken again when the last hold's end moves this far past its own. */
    private const val RENEW_AFTER_MS = 60_000L

    private val holds = AwakeHolds()
    private var cpu: PowerManager.WakeLock? = null
    /** When the CPU lock lets go by itself (elapsedRealtime). */
    private var cpuUntil = 0L
    private var wifi: List<WifiManager.WifiLock> = emptyList()
    private var app: Context? = null
    private val handler by lazy { Handler(Looper.getMainLooper()) }
    private val recheck = Runnable { expire() }

    /** [key] keeps the phone on the network for [forMs] from now; holding again renews it. */
    @Synchronized
    fun hold(context: Context, key: String, forMs: Long) {
        holds.hold(key, SystemClock.elapsedRealtime(), forMs)
        apply(context.applicationContext)
    }

    /** Renews [key] for [forMs] if it holds; returns whether it did. */
    @Synchronized
    fun renew(context: Context, key: String, forMs: Long): Boolean {
        val now = SystemClock.elapsedRealtime()
        if (!holds.holds(key, now)) return false
        holds.hold(key, now, forMs)
        apply(context.applicationContext)
        return true
    }

    @Synchronized
    fun release(context: Context, key: String) {
        holds.release(key)
        apply(context.applicationContext)
    }

    /** Every hold whose key [matches] lets go. */
    @Synchronized
    fun releaseAll(context: Context, matches: (String) -> Boolean) {
        holds.releaseAll(matches)
        apply(context.applicationContext)
    }

    @Synchronized
    private fun expire() {
        app?.let(::apply)
    }

    private fun apply(context: Context) {
        app = context
        handler.removeCallbacks(recheck)
        val now = SystemClock.elapsedRealtime()
        if (!holds.prune(now)) {
            cpu?.let { if (it.isHeld) runCatching { it.release() } }
            cpu = null
            cpuUntil = 0L
            wifi.forEach { if (it.isHeld) runCatching { it.release() } }
            wifi = emptyList()
            return
        }
        val last = holds.lastExpiry() ?: now
        val lock = cpu ?: context.getSystemService(PowerManager::class.java)
            ?.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, TAG)
            ?.apply { setReferenceCounted(false) }
        cpu = lock
        // Taken again only when the end moved well past its own: a transfer
        // renews on every progress update, and each acquire is a system call.
        if (lock != null && (!lock.isHeld || last - cpuUntil > RENEW_AFTER_MS)) {
            runCatching { lock.acquire(last - now) }
            cpuUntil = last
        }
        if (wifi.isEmpty()) {
            wifi = context.getSystemService(WifiManager::class.java)?.let { wifiLocks(it) }.orEmpty()
        }
        wifi.forEach { if (!it.isHeld) runCatching { it.acquire() } }
        holds.nextExpiry()?.let { handler.postDelayed(recheck, (it - now).coerceAtLeast(0)) }
    }

    @Suppress("DEPRECATION")
    private fun wifiLocks(manager: WifiManager): List<WifiManager.WifiLock> {
        val modes = buildList {
            add(WifiManager.WIFI_MODE_FULL_HIGH_PERF)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) add(WifiManager.WIFI_MODE_FULL_LOW_LATENCY)
        }
        return modes.mapNotNull { mode ->
            runCatching { manager.createWifiLock(mode, TAG).apply { setReferenceCounted(false) } }.getOrNull()
        }
    }
}
