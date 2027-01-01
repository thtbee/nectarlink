// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.usb

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.database.ContentObserver
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import androidx.core.content.ContextCompat
import app.nectarlink.android.R
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.distinctUntilChanged

/**
 * Whether a computer could be reaching this phone through adb right now:
 * USB debugging on with a cable in, or wireless debugging on. A PC's USB
 * tunnel only ever arrives that way, while any app on the phone can reach
 * the tunnel's port, so the core takes pairing through the tunnel (without
 * pairing mode) only while this says yes. It never asks the user anything.
 */
internal object AdbState {
    private const val ADB_WIFI = "adb_wifi_enabled"
    /** Android's broadcast about the USB port: `connected` says whether a computer is on it. */
    const val USB_STATE = "android.hardware.usb.action.USB_STATE"

    /** The settings that say whether debugging is on, over the cable and over Wi-Fi. */
    fun settings(): List<android.net.Uri> =
        listOf(Settings.Global.getUriFor(Settings.Global.ADB_ENABLED), Settings.Global.getUriFor(ADB_WIFI))

    enum class Wait(val message: Int) {
        CABLE(R.string.notification_usb_only),
        DEBUGGING(R.string.usb_turn_on_debugging),
        PC(R.string.usb_waiting_pc),
    }

    fun waitingFor(cableIn: Boolean?, debugging: Boolean?): Wait = when {
        cableIn != true -> Wait.CABLE
        debugging == false -> Wait.DEBUGGING
        else -> Wait.PC
    }

    fun waitingFor(context: Context): Wait = waitingFor(cableIn(context), runCatching {
        Settings.Global.getInt(context.contentResolver, Settings.Global.ADB_ENABLED) == 1
    }.getOrNull())

    // A cable or setting can change without any change to the core's link state.
    fun waitChanges(context: Context): Flow<Wait> = callbackFlow {
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                trySend(waitingFor(context))
            }
        }
        val observer = object : ContentObserver(Handler(Looper.getMainLooper())) {
            override fun onChange(selfChange: Boolean) {
                trySend(waitingFor(context))
            }
        }
        val resolver = context.contentResolver
        runCatching {
            ContextCompat.registerReceiver(context, receiver, IntentFilter(USB_STATE), ContextCompat.RECEIVER_NOT_EXPORTED)
        }
        runCatching {
            resolver.registerContentObserver(Settings.Global.getUriFor(Settings.Global.ADB_ENABLED), false, observer)
        }
        trySend(waitingFor(context))
        awaitClose {
            runCatching { context.unregisterReceiver(receiver) }
            runCatching { resolver.unregisterContentObserver(observer) }
        }
    }.distinctUntilChanged()

    /** Whether USB debugging is on; false when it can't be read. */
    fun usbDebugging(context: Context): Boolean = runCatching {
        Settings.Global.getInt(context.contentResolver, Settings.Global.ADB_ENABLED, 0) == 1
    }.getOrDefault(false)

    /** [usbDebugging], now and each time it changes. */
    fun usbDebuggingChanges(context: Context): Flow<Boolean> = callbackFlow {
        val observer = object : ContentObserver(Handler(Looper.getMainLooper())) {
            override fun onChange(selfChange: Boolean) {
                trySend(usbDebugging(context))
            }
        }
        val resolver = context.contentResolver
        runCatching {
            resolver.registerContentObserver(Settings.Global.getUriFor(Settings.Global.ADB_ENABLED), false, observer)
        }
        trySend(usbDebugging(context))
        awaitClose { runCatching { resolver.unregisterContentObserver(observer) } }
    }.distinctUntilChanged()

    /** Whether Wireless debugging is on; false when it can't be read. */
    fun wirelessDebugging(context: Context): Boolean = runCatching {
        Settings.Global.getInt(context.contentResolver, ADB_WIFI, 0) == 1
    }.getOrDefault(false)

    /** Whether USB or wireless debugging is on, with or without a computer there; true when it can't be read. */
    fun debugging(context: Context): Boolean = listOf(Settings.Global.ADB_ENABLED, ADB_WIFI).any { name ->
        runCatching { Settings.Global.getInt(context.contentResolver, name, 0) == 1 }.getOrDefault(true)
    }

    /** [debugging], now and each time it changes. */
    fun debuggingChanges(context: Context): Flow<Boolean> = callbackFlow {
        val observer = object : ContentObserver(Handler(Looper.getMainLooper())) {
            override fun onChange(selfChange: Boolean) {
                trySend(debugging(context))
            }
        }
        val resolver = context.contentResolver
        settings().forEach { runCatching { resolver.registerContentObserver(it, false, observer) } }
        trySend(debugging(context))
        awaitClose { runCatching { resolver.unregisterContentObserver(observer) } }
    }.distinctUntilChanged()

    fun mayBeConnected(context: Context): Boolean {
        val resolver = context.contentResolver
        val usbDebugging = runCatching { Settings.Global.getInt(resolver, Settings.Global.ADB_ENABLED, 0) == 1 }
            .getOrDefault(true)
        val wirelessDebugging = runCatching { Settings.Global.getInt(resolver, ADB_WIFI, 0) == 1 }
            .getOrDefault(true)
        return decide(usbDebugging, wirelessDebugging, cableIn(context))
    }

    /**
     * USB debugging needs a cable in; wireless debugging doesn't. When the
     * cable's state is unknown ([cableIn] null) it counts as in, so nothing a
     * phone fails to report ever stops a real PC.
     */
    internal fun decide(usbDebugging: Boolean, wirelessDebugging: Boolean, cableIn: Boolean?): Boolean =
        wirelessDebugging || usbCable(usbDebugging, cableIn)

    /**
     * Whether a PC could be reaching this phone over a USB cable: USB debugging on
     * with a cable in. Elevated asks such a PC before Wireless debugging (#1272).
     */
    fun usbCableToPc(context: Context): Boolean = usbCable(usbDebugging(context), cableIn(context))

    /** USB debugging with a cable in; an unknown cable counts as in, as in [decide]. */
    internal fun usbCable(usbDebugging: Boolean, cableIn: Boolean?): Boolean = usbDebugging && cableIn != false

    /** Whether a USB cable to a computer is in, from the last USB state Android sent; null when it never said. */
    private fun cableIn(context: Context): Boolean? = runCatching {
        val state: Intent? = ContextCompat.registerReceiver(
            context,
            null,
            IntentFilter(USB_STATE),
            ContextCompat.RECEIVER_NOT_EXPORTED,
        )
        state?.takeIf { it.hasExtra("connected") }?.getBooleanExtra("connected", true)
    }.getOrNull()
}
