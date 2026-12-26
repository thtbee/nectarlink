// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.services.client

import android.content.Context
import android.os.ParcelFileDescriptor
import app.nectarlink.services.IDisplaySession
import app.nectarlink.services.PointerScreenInfo
import app.nectarlink.services.ServiceStatus
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.emptyFlow

/** No Services binding or IPC in the Play build. */
@Suppress("UNUSED_PARAMETER")
class NectarlinkServiceClient(context: Context, requireSystemApp: Boolean = true) {
    sealed interface ConnectionState {
        data object Unavailable : ConnectionState
        data object Disconnected : ConnectionState
        data object Connecting : ConnectionState
        data class Connected(val status: ServiceStatus) : ConnectionState
        data class Rejected(val reason: String) : ConnectionState
    }

    data class ClipboardEvent(
        val text: String,
        val html: String?,
        val isSensitive: Boolean,
    )

    val state = MutableStateFlow<ConnectionState>(ConnectionState.Unavailable)
    val clipboardEvents = emptyFlow<ClipboardEvent>()
    val inputBlockedEvents = emptyFlow<Unit>()
    val isConnected = false

    suspend fun connect(timeoutMs: Long = 5_000L): Boolean = false
    fun disconnect() = Unit
    fun status(): ServiceStatus? = null
    fun provisionAppPermissions(targetPackage: String): Boolean = false
    fun injectTouch(displayId: Int = -1, action: Int, x: Float, y: Float): Boolean = false
    fun injectScroll(displayId: Int = -1, x: Float, y: Float, dx: Float, dy: Float): Boolean = false
    fun injectKey(displayId: Int = -1, keyCode: Int, metaState: Int = 0): Boolean = false
    fun injectText(displayId: Int = -1, text: String): Boolean = false
    fun injectGamepad(
        displayId: Int = -1,
        buttons: Int,
        lx: Int,
        ly: Int,
        rx: Int,
        ry: Int,
        lt: Int,
        rt: Int,
    ): Boolean = false
    fun pointerStart(edge: String, y: Float): PointerScreenInfo? = null
    fun pointerMove(dx: Int, dy: Int, buttons: Int, wheel: Int): Boolean = false
    fun pointerWhere(): Pair<Float, Float>? = null
    fun pointerStop() = Unit
    fun openScreenMirror(
        width: Int,
        height: Int,
        dpi: Int,
        bitrate: Int,
        fps: Int,
        codec: String = "h264",
    ): IDisplaySession? = null
    fun openAppDisplay(
        pkg: String,
        width: Int,
        height: Int,
        dpi: Int,
        bitrate: Int,
        fps: Int,
        codec: String = "h264",
    ): IDisplaySession? = null
    fun openDeviceAudio(): ParcelFileDescriptor? = null
    fun isCallAudioSupported(): Boolean = false
    fun openCallAudio(): ParcelFileDescriptor? = null
    fun setScreenOff(off: Boolean): Boolean = false
    fun wakeScreen(): Boolean = false
    fun setClipboard(text: String, html: String? = null, sensitive: Boolean = false): Boolean = false
    fun clearClipboard(text: String): Boolean = false
    fun expandNotifications(): Boolean = false
    fun setWifiEnabled(enabled: Boolean): Boolean = false
    fun setBluetoothEnabled(enabled: Boolean): Boolean = false
    fun setHotspotEnabled(enabled: Boolean): Boolean = false
    fun setScreenBrightness(brightness: Int): Boolean = false
    fun setMusicVolume(index: Int): Boolean = false
    fun uninstallPackage(pkg: String): Boolean = false
    fun launchActivityFromBackground(pkg: String, activityClass: String): Boolean = false
    fun openInputServerChannel(): ParcelFileDescriptor? = null

    companion object {
        fun isAvailable(context: Context, requireSystemApp: Boolean): Boolean = false
    }
}
