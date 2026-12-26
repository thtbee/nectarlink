// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.bluetooth

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothClass
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothServerSocket
import android.bluetooth.BluetoothSocket
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Log
import androidx.core.content.ContextCompat
import app.nectarlink.android.elevated.Loopback
import app.nectarlink.core.bluetoothServiceUuid
import java.io.Closeable
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.net.Socket
import java.util.UUID

/**
 * Carries the session over Bluetooth when a PC reaches this phone no other
 * way (#313): listens for RFCOMM links from PCs this phone is bonded with and
 * pipes each one into the core's loopback port, which does the rest (the
 * same encrypted session, only light messages over it).
 *
 * Secure RFCOMM only: the PC has to be paired in Android's Bluetooth
 * settings, and NectarLink's own pairing still decides who's let in.
 *
 * When Bluetooth refuses to listen (it was only just turned on, or the
 * listener ended by itself), it tries again after a few seconds, then longer
 * ([BluetoothLinkRetry]). [onChange] hears whenever Bluetooth turns on or off,
 * a device pairs or unpairs, or a PC's link opens or closes, so the status
 * Settings shows can follow.
 */
class BluetoothLink(context: Context, private val onChange: () -> Unit = {}) {
    private val context = context.applicationContext
    private val lock = Any()
    private var port = 0
    private var server: BluetoothServerSocket? = null
    private var acceptThread: Thread? = null
    private val links = mutableSetOf<Closeable>()
    private var receiver: BroadcastReceiver? = null
    private val handler by lazy { Handler(Looper.getMainLooper()) }
    private var failures = 0
    private val retry = Runnable { synchronized(lock) { if (port != 0) listenLocked() } }

    /** Starts listening, piping links into `127.0.0.1:[corePort]`. */
    fun start(corePort: Int) {
        synchronized(lock) {
            if (port == corePort && receiver != null) return
            stopLocked()
            port = corePort
            Log.i(TAG, "Bluetooth link on")
            val stateReceiver = object : BroadcastReceiver() {
                override fun onReceive(c: Context, intent: Intent) {
                    if (intent.action == BluetoothAdapter.ACTION_STATE_CHANGED) {
                        when (intent.getIntExtra(BluetoothAdapter.EXTRA_STATE, BluetoothAdapter.ERROR)) {
                            BluetoothAdapter.STATE_ON -> synchronized(lock) {
                                Log.i(TAG, "Bluetooth turned on")
                                failures = 0
                                if (port != 0) listenLocked()
                            }
                            BluetoothAdapter.STATE_TURNING_OFF, BluetoothAdapter.STATE_OFF -> synchronized(lock) {
                                if (server != null) Log.i(TAG, "Bluetooth turned off: not listening")
                                handler.removeCallbacks(retry)
                                closeServerLocked()
                            }
                        }
                    }
                    onChange()
                }
            }
            ContextCompat.registerReceiver(
                context,
                stateReceiver,
                IntentFilter().apply {
                    addAction(BluetoothAdapter.ACTION_STATE_CHANGED)
                    addAction(BluetoothDevice.ACTION_BOND_STATE_CHANGED)
                },
                ContextCompat.RECEIVER_NOT_EXPORTED,
            )
            receiver = stateReceiver
            failures = 0
            listenLocked()
        }
    }

    fun stop() {
        synchronized(lock) { stopLocked() }
    }

    private fun stopLocked() {
        if (receiver != null) Log.i(TAG, "Bluetooth link off")
        receiver?.let { runCatching { context.unregisterReceiver(it) } }
        receiver = null
        handler.removeCallbacks(retry)
        port = 0
        closeServerLocked()
        links.toList().forEach { runCatching { it.close() } }
        links.clear()
    }

    private fun closeServerLocked() {
        runCatching { server?.close() }
        server = null
        acceptThread = null
    }

    @SuppressLint("MissingPermission")
    private fun listenLocked() {
        if (server != null) return
        if (!hasPermission(context)) {
            Log.i(TAG, "not listening: Nearby devices isn't allowed")
            return
        }
        val adapter = context.getSystemService(BluetoothManager::class.java)?.adapter
        if (adapter == null) {
            Log.i(TAG, "not listening: this phone has no Bluetooth")
            return
        }
        if (!adapter.isEnabled) {
            Log.i(TAG, "not listening: Bluetooth is off")
            return
        }
        val listening = try {
            adapter.listenUsingRfcommWithServiceRecord(SERVICE_NAME, serviceUuid)
        } catch (e: IOException) {
            Log.w(TAG, "can't listen for Bluetooth links", e)
            retryLaterLocked()
            return
        } catch (e: SecurityException) {
            Log.w(TAG, "no Bluetooth permission", e)
            return
        }
        handler.removeCallbacks(retry)
        failures = 0
        server = listening
        val corePort = port
        acceptThread = Thread({ acceptLoop(listening, corePort) }, "bt-link-accept").apply {
            isDaemon = true
            start()
        }
        Log.i(TAG, "listening for Bluetooth links")
    }

    /** Listens again after [BluetoothLinkRetry]'s wait, unless Bluetooth turned off or the link stopped. */
    private fun retryLaterLocked() {
        failures += 1
        val wait = BluetoothLinkRetry.waitMs(failures)
        Log.i(TAG, "trying to listen again in ${wait / 1000} s")
        handler.removeCallbacks(retry)
        handler.postDelayed(retry, wait)
    }

    private fun acceptLoop(listening: BluetoothServerSocket, corePort: Int) {
        while (true) {
            val socket = try {
                listening.accept()
            } catch (_: IOException) {
                // Closed on purpose (off, Bluetooth off), or ended by itself: then listen again.
                synchronized(lock) {
                    if (server === listening && port == corePort) {
                        Log.i(TAG, "the Bluetooth listener ended")
                        closeServerLocked()
                        retryLaterLocked()
                    }
                }
                return
            }
            Thread({ pipe(socket, corePort) }, "bt-link").apply {
                isDaemon = true
                start()
            }
        }
    }

    /** Copies bytes both ways between [bt] and the core until either side ends. */
    private fun pipe(bt: BluetoothSocket, corePort: Int) {
        val core = try {
            // The core listens on 127.0.0.1 only; Android's getLoopbackAddress() is ::1.
            Socket(Loopback.V4, corePort).apply { tcpNoDelay = true }
        } catch (e: IOException) {
            Log.w(TAG, "the core isn't listening for Bluetooth links", e)
            runCatching { bt.close() }
            return
        }
        synchronized(lock) {
            if (port != corePort) {
                runCatching { bt.close() }
                runCatching { core.close() }
                return
            }
            links += bt
            links += core
        }
        Log.i(TAG, "a PC opened a Bluetooth link")
        onChange()
        var closed = false
        val closeBoth = {
            runCatching { bt.close() }
            runCatching { core.close() }
            val first = synchronized(lock) {
                links -= bt
                links -= core
                (!closed).also { closed = true }
            }
            if (first) {
                Log.i(TAG, "a Bluetooth link closed")
                onChange()
            }
        }
        // Taken here, not on the thread: a socket the other side already closed
        // throws on getOutputStream(), and uncaught on the thread that closed the app (#1498).
        val streams = runCatching {
            Streams(bt.inputStream, bt.outputStream, core.getInputStream(), core.getOutputStream())
        }.getOrNull()
        if (streams == null) {
            closeBoth()
            return
        }
        val up = Thread({
            try {
                copy(streams.btIn, streams.coreOut)
            } finally {
                closeBoth()
            }
        }, "bt-link-up")
        up.isDaemon = true
        up.start()
        try {
            copy(streams.coreIn, streams.btOut)
        } finally {
            closeBoth()
        }
    }

    private class Streams(
        val btIn: InputStream,
        val btOut: OutputStream,
        val coreIn: InputStream,
        val coreOut: OutputStream,
    )

    private fun copy(from: InputStream, to: OutputStream) {
        val buf = ByteArray(BUFFER_BYTES)
        try {
            while (true) {
                val n = from.read(buf)
                if (n < 0) return
                to.write(buf, 0, n)
                to.flush()
            }
        } catch (_: IOException) {
        }
    }

    companion object {
        private const val TAG = "BluetoothLink"
        private const val SERVICE_NAME = "NectarLink"
        private const val BUFFER_BYTES = 16 * 1024

        private val serviceUuid: UUID by lazy { UUID.fromString(bluetoothServiceUuid()) }

        /** The permission a Bluetooth link needs, if this Android asks for one at run time. */
        val permission: String? =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) Manifest.permission.BLUETOOTH_CONNECT else null

        fun hasPermission(context: Context): Boolean = permission?.let {
            ContextCompat.checkSelfPermission(context, it) == PackageManager.PERMISSION_GRANTED
        } ?: true

        /** Asks Android to turn Bluetooth on (a system prompt). Needs [permission] first. */
        @SuppressLint("MissingPermission")
        fun enableIntent(): Intent = Intent(BluetoothAdapter.ACTION_REQUEST_ENABLE)

        /**
         * Opens Android's Bluetooth settings to pair with a PC: the phone shows up to
         * nearby devices while that screen is open, so the PC can add it from its own
         * Bluetooth settings. Apps can't start pairing with a PC that isn't visible yet.
         */
        fun openBluetoothSettings(context: Context) {
            val intent = Intent(android.provider.Settings.ACTION_BLUETOOTH_SETTINGS)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            try {
                context.startActivity(intent)
            } catch (e: android.content.ActivityNotFoundException) {
                Log.w(TAG, "no Bluetooth settings screen", e)
            }
        }

        /** Whether this phone has Bluetooth at all. */
        fun hasAdapter(context: Context): Boolean =
            context.getSystemService(BluetoothManager::class.java)?.adapter != null

        /** Whether Bluetooth is on. */
        fun isOn(context: Context): Boolean =
            context.getSystemService(BluetoothManager::class.java)?.adapter?.isEnabled == true

        /**
         * Whether a computer is paired in Android's Bluetooth settings. False without the
         * permission, which Android needs to list paired devices. A device that doesn't say
         * what it is counts too: some PCs leave their class out.
         */
        @SuppressLint("MissingPermission")
        fun hasPairedPc(context: Context): Boolean {
            if (!hasPermission(context)) return false
            val adapter = context.getSystemService(BluetoothManager::class.java)?.adapter ?: return false
            val bonded: Set<BluetoothDevice> = try {
                adapter.bondedDevices ?: emptySet()
            } catch (_: SecurityException) {
                return false
            }
            return bonded.any { device ->
                when (device.bluetoothClass?.majorDeviceClass) {
                    BluetoothClass.Device.Major.COMPUTER, BluetoothClass.Device.Major.UNCATEGORIZED, null -> true
                    else -> false
                }
            }
        }
    }
}
