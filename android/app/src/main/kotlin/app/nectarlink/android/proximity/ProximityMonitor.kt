// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.proximity

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothManager
import android.bluetooth.le.ScanCallback
import android.bluetooth.le.ScanFilter
import android.bluetooth.le.ScanResult
import android.bluetooth.le.ScanSettings
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.os.Build
import android.os.ParcelUuid
import android.util.Log
import androidx.core.content.ContextCompat
import app.nectarlink.core.NectarlinkNode
import app.nectarlink.core.ProximityRadio
import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Listens for the PCs' Bluetooth beacons while the core wants to judge
 * nearness (#862), for as long as the node runs. It asks the core what to
 * listen for after each proximity change, link change and Bluetooth change,
 * and at each 15-minute beacon window; it tells the core whether it can
 * listen at all; and it passes on what it hears. The core decides the rest
 * (nothing to listen for off the local network or on the USB cable).
 */
internal class ProximityMonitor(
    context: Context,
    private val node: NectarlinkNode,
    private val scanner: BleScanner = AndroidBleScanner(context),
) {
    private val context = context.applicationContext
    private val pokes = Channel<Unit>(Channel.CONFLATED)
    private var job: Job? = null
    private var receiver: BroadcastReceiver? = null
    @Volatile private var running = false
    @Volatile private var fast = false
    private var reportedRadio: ProximityRadio? = null

    private val planner: ProximityScanPlanner = ProximityScanPlanner(
        scanner,
        object : BleScanner.Listener {
            override fun heard(data: ByteArray, rssi: Int) {
                if (!running) return
                planner.works()
                runCatching { node.proximityHeard(data, rssi.coerceIn(Short.MIN_VALUE.toInt(), Short.MAX_VALUE.toInt()).toShort()) }
            }

            override fun failed() {
                planner.failed()
                poke()
            }
        },
    )

    fun start(scope: CoroutineScope) {
        if (running) return
        running = true
        val stateReceiver = object : BroadcastReceiver() {
            override fun onReceive(c: Context, intent: Intent) {
                planner.works()
                poke()
            }
        }
        ContextCompat.registerReceiver(
            context,
            stateReceiver,
            IntentFilter(BluetoothAdapter.ACTION_STATE_CHANGED),
            ContextCompat.RECEIVER_NOT_EXPORTED,
        )
        receiver = stateReceiver
        job = scope.launch(Dispatchers.Default) {
            var dueAtMs: Long? = null
            while (true) {
                val waitMs = dueAtMs?.let { (it - System.currentTimeMillis()).coerceAtLeast(0) }
                if (waitMs == null) pokes.receive() else withTimeoutOrNull(waitMs) { pokes.receive() }
                dueAtMs = refresh()
            }
        }
        poke()
    }

    /** Stops listening; before the node closes. */
    fun stop() {
        running = false
        receiver?.let { runCatching { context.unregisterReceiver(it) } }
        receiver = null
        job?.cancel()
        job = null
        planner.apply(null, System.currentTimeMillis())
    }

    /** Something changed: ask the core again what to listen for. */
    fun poke() {
        pokes.trySend(Unit)
    }

    /** Listens hard while "Measure where I sit" runs. */
    fun setFast(on: Boolean) {
        fast = on
        poke()
    }

    private fun refresh(): Long? {
        if (!running) return null
        val radio = ProximityScanPlanner.radio(Build.VERSION.SDK_INT, bluetoothOn(context), hasScanPermission(context))
        if (radio != reportedRadio) {
            reportedRadio = radio
            runCatching { node.setProximityRadio(radio) }.onFailure { Log.w(TAG, "radio state not reported", it) }
        }
        val targets = runCatching { node.proximityScanTargets() }.getOrDefault(emptyList())
        return planner.apply(ProximityScanPlanner.scanSpec(targets, radio, fast), System.currentTimeMillis())
    }

    companion object {
        private const val TAG = "Proximity"

        /** Whether Nearby devices lets this app scan (Android 12+; older ones can't without location). */
        fun hasScanPermission(context: Context): Boolean =
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
                ContextCompat.checkSelfPermission(context, Manifest.permission.BLUETOOTH_SCAN) ==
                PackageManager.PERMISSION_GRANTED

        fun bluetoothOn(context: Context): Boolean =
            runCatching { context.getSystemService(BluetoothManager::class.java)?.adapter?.isEnabled == true }
                .getOrDefault(false)
    }
}

/** Android's Bluetooth LE scanner, filtered in hardware to the beacons asked for. */
internal class AndroidBleScanner(context: Context) : BleScanner {
    private val context = context.applicationContext
    private var callback: ScanCallback? = null

    // Both check the permission first (hasScanPermission).
    @SuppressLint("MissingPermission")
    @Synchronized
    override fun start(spec: ScanSpec, listener: BleScanner.Listener): Boolean {
        stopLocked()
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S || !ProximityMonitor.hasScanPermission(context)) return false
        val scanner = context.getSystemService(BluetoothManager::class.java)?.adapter?.bluetoothLeScanner ?: return false
        val mask = ByteArray(ProximityScanPlanner.FRAME_LEN) { 0xFF.toByte() }
        val filters = spec.frameBytes().map { frame ->
            ScanFilter.Builder().setManufacturerData(MANUFACTURER_ID, frame, mask).build()
        } + spec.uuids.map { uuid ->
            ScanFilter.Builder().setServiceUuid(ParcelUuid.fromString(uuid)).build()
        }
        // Results come one by one, not batched: the core times each reading as it
        // arrives, and a batch held back for seconds would make "near" come late.
        // Low power listens about a tenth of the time, which the away delay allows.
        val settings = ScanSettings.Builder()
            .setScanMode(if (spec.fast) ScanSettings.SCAN_MODE_LOW_LATENCY else ScanSettings.SCAN_MODE_LOW_POWER)
            .setCallbackType(ScanSettings.CALLBACK_TYPE_ALL_MATCHES)
            .setReportDelay(0)
            .build()
        val uuids = spec.uuids.map(UUID::fromString).toSet()
        val scanCallback = object : ScanCallback() {
            override fun onScanResult(callbackType: Int, result: ScanResult) = deliver(result)

            override fun onBatchScanResults(results: MutableList<ScanResult>) = results.forEach(::deliver)

            override fun onScanFailed(errorCode: Int) {
                Log.w(TAG, "scan failed: $errorCode")
                synchronized(this@AndroidBleScanner) { if (callback === this) callback = null }
                listener.failed()
            }

            private fun deliver(result: ScanResult) {
                val record = result.scanRecord ?: return
                record.getManufacturerSpecificData(MANUFACTURER_ID)?.let { listener.heard(it, result.rssi) }
                record.serviceUuids?.forEach { parcel ->
                    if (parcel.uuid in uuids) listener.heard(ProximityScanPlanner.uuidBytes(parcel.uuid), result.rssi)
                }
            }
        }
        return try {
            scanner.startScan(filters, settings, scanCallback)
            callback = scanCallback
            true
        } catch (e: SecurityException) {
            Log.w(TAG, "no permission to scan", e)
            false
        } catch (e: IllegalStateException) {
            // Bluetooth went off just now.
            Log.i(TAG, "can't scan now", e)
            false
        }
    }

    @Synchronized
    override fun stop() = stopLocked()

    @SuppressLint("MissingPermission")
    private fun stopLocked() {
        val running = callback ?: return
        callback = null
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S || !ProximityMonitor.hasScanPermission(context)) return
        runCatching { context.getSystemService(BluetoothManager::class.java)?.adapter?.bluetoothLeScanner?.stopScan(running) }
    }

    private companion object {
        const val TAG = "Proximity"

        /** The company the beacon's manufacturer data is under (`nectarlink_core::beacon`). */
        const val MANUFACTURER_ID = 0xFFFF
    }
}
