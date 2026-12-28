// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import android.Manifest
import android.app.WallpaperColors
import android.app.WallpaperManager
import android.content.BroadcastReceiver
import android.content.ComponentCallbacks
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.graphics.Path
import android.graphics.PathMeasure
import android.hardware.display.DisplayManager
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.wifi.WifiInfo
import android.net.wifi.WifiManager
import android.os.BatteryManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.UserManager
import android.provider.Settings
import android.telephony.CellSignalStrengthCdma
import android.telephony.CellSignalStrengthGsm
import android.telephony.CellSignalStrengthLte
import android.telephony.CellSignalStrengthNr
import android.telephony.CellSignalStrengthTdscdma
import android.telephony.CellSignalStrengthWcdma
import android.telephony.PhoneStateListener
import android.telephony.SignalStrength
import android.telephony.TelephonyCallback
import android.telephony.TelephonyDisplayInfo
import android.telephony.TelephonyManager
import android.util.DisplayMetrics
import android.view.Display
import android.view.RoundedCorner
import android.view.Surface
import android.view.WindowManager
import androidx.core.content.ContextCompat
import app.nectarlink.android.R
import app.nectarlink.core.Battery
import app.nectarlink.core.DeviceInfo
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.ScreenCorners
import app.nectarlink.core.ScreenRect
import app.nectarlink.core.ScreenShape
import java.net.Inet4Address
import java.net.NetworkInterface
import java.util.Locale
import java.util.concurrent.Executor
import kotlin.math.abs

/**
 * Where the monitors below hear Android's changes when they're given no other handler. Core gives
 * them a thread of its own: each change makes them ask the system several things, and on some
 * phones one such call takes long enough for the app to stop responding (#1528).
 */
private fun mainThread() = Handler(Looper.getMainLooper())

internal fun normalizeArgbSeed(argb: Int): UInt = (argb.toUInt() or 0xFF00_0000u)

private val PRESET_SEEDS = mapOf(
    "black" to 0xFF18_181Cu,
    "honey" to 0xFFB7_791Fu,
    "lavender" to 0xFF7E_6AA8u,
    "ocean" to 0xFF3D_7DA8u,
    "sage" to 0xFF5B_8C5Au,
)

private fun parseSecureOverlaySeed(context: Context): UInt? = runCatching {
    val json = Settings.Secure.getString(context.contentResolver, "theme_customization_overlay_packages")
        ?.takeIf { it.isNotBlank() } ?: return null
    val obj = org.json.JSONObject(json)
    val hex = obj.optString("android.theme.customization.accent_color").ifBlank {
        obj.optString("android.theme.customization.system_palette")
    }.trim().removePrefix("#").removePrefix("0x").removePrefix("0X")
    if (hex.length >= 6) {
        val rgb = hex.takeLast(6).toUInt(16)
        (rgb or 0xFF00_0000u)
    } else {
        null
    }
}.getOrNull()

/**
 * Reads the phone's active theme seed color (`0xFFRRGGBB` ARGB):
 * 1. If the user selected "Media artwork color" or a preset seed ("honey",
 *    "lavender", "ocean", "sage") in the NectarLink Android app's Appearance
 *    settings, uses that seed so "My phone's colors" on the PC matches the
 *    phone app's chosen theme.
 * 2. When Dynamic Color is enabled on Android 12+ (`API 31+`), reads the
 *    live Material You seed from `Settings.Secure`, fresh configuration
 *    resources (`system_accent1_500`), and `WallpaperManager.getWallpaperColors`.
 */
fun materialYouAccent(
    context: Context,
    wallpaperColors: WallpaperColors? = null,
    activeMediaColor: UInt? = null,
): UInt? {
    val prefs = runCatching {
        context.applicationContext.getSharedPreferences("appearance", Context.MODE_PRIVATE)
    }.getOrNull()
    if (prefs != null) {
        val seed = prefs.getString("seed", "honey") ?: "honey"
        val dynamicColor = prefs.getBoolean("dynamic_color", true)
        if (seed == "artwork" && activeMediaColor != null) {
            return normalizeArgbSeed(activeMediaColor.toInt())
        }
        if (!dynamicColor || Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
            return PRESET_SEEDS[seed] ?: PRESET_SEEDS["honey"]
        }
    }
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return PRESET_SEEDS["honey"]

    // Kept as is so the stock check below can see it (a neighboring shade of a stock
    // palette is also stock, and would pass for a real choice).
    val sys = runCatching {
        normalizeArgbSeed(context.getColor(android.R.color.system_accent1_500))
    }.getOrNull()
    val secure = parseSecureOverlaySeed(context)
    // Only looked up when it decides: Android may have to work the colours out from the picture first.
    val wp by lazy(LazyThreadSafetyMode.NONE) {
        (wallpaperColors?.primaryColor?.toArgb()
            ?: runCatching {
                val wm = context.getSystemService(WallpaperManager::class.java)
                (wm?.getWallpaperColors(WallpaperManager.FLAG_SYSTEM)
                    ?: wm?.getWallpaperColors(WallpaperManager.FLAG_LOCK))
                    ?.primaryColor
                    ?.toArgb()
            }.getOrNull())?.let(::normalizeArgbSeed)
    }

    // On Samsung One UI, when the user hasn't enabled One UI's optional Color Palette
    // toggle, system_accent1_500 is a static stock slate-blue (0xFF697E9B). Prefer the
    // live system_accent1_500 or secure accent_color when configured, otherwise wallpaper.
    val isStockUnconfiguredSys = sys == null || sys == 0xFF69_7E9Bu || sys == 0xFF00_6782u
    return when {
        sys != null && !isStockUnconfiguredSys -> sys
        secure != null && secure != 0xFF69_7E9Bu && secure != 0xFF00_6782u -> secure
        wp != null -> wp
        secure != null -> secure
        else -> sys
    }
}

/**
 * The profile NectarLink runs in when it isn't the phone's main one: "Work" for a work
 * profile, "Second profile" for another user or profile (a cloned app, Samsung's Dual
 * Messenger). Null in the main profile. Each profile is a device of its own to the PC,
 * with the same phone name, so this tells them apart.
 */
internal fun profileLabel(context: Context): String? {
    val users = context.getSystemService(UserManager::class.java) ?: return null
    if (users.isSystemUser) return null
    val work = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && users.isManagedProfile
    return context.getString(if (work) R.string.profile_work else R.string.profile_other)
}

/** "Maker Model", without repeating the maker when the model already starts with it. */
internal fun modelName(manufacturer: String, model: String): String {
    val maker = manufacturer.trim().replaceFirstChar(Char::uppercase)
    val name = model.trim()
    return if (maker.isEmpty() || name.startsWith(maker, ignoreCase = true)) name else "$maker $name"
}

/** The phone's name in Android's settings (its model when it has none). */
fun systemDeviceName(context: Context): String =
    Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME)
        ?.takeIf { it.isNotBlank() } ?: Build.MODEL

/** How this phone presents itself to PCs. */
fun deviceInfo(context: Context, activeMediaColor: UInt? = null): DeviceInfo {
    // The name the user gave it in NectarLink, else Android's (#648).
    val phoneName = app.nectarlink.android.ui.Preferences.ownName(context).trim().takeIf { it.isNotEmpty() }
        ?: "${systemDeviceName(context)} Test"
    val name = profileLabel(context)?.let { context.getString(R.string.device_name_in_profile, phoneName, it) }
        ?: phoneName
    val tablet = context.resources.configuration.smallestScreenWidthDp >= 600
    return DeviceInfo(
        name = name,
        kind = if (tablet) DeviceKind.TABLET else DeviceKind.PHONE,
        os = "android",
        osVersion = Build.VERSION.RELEASE,
        model = modelName(Build.MANUFACTURER, Build.MODEL),
        accent = materialYouAccent(context, activeMediaColor = activeMediaColor),
        screen = measureScreenShape(context),
        installId = installId(context),
    )
}

/**
 * Identifies this phone across app reinstalls, so a PC replaces the old pairing instead of
 * listing the phone twice. ANDROID_ID is stable for this app's signing key on this phone.
 * This salted hash of it is a secret the core keeps: each PC gets its own install ID made
 * from it, and only once a pairing is confirmed (see `install_id_from` in the core).
 */
private fun installId(context: Context): String? = runCatching {
    Settings.Secure.getString(context.contentResolver, Settings.Secure.ANDROID_ID)
        ?.let { app.nectarlink.core.installIdFrom(it) }
}.getOrNull()

/**
 * Measures the phone's physical front screen shape in its natural (`ROTATION_0`)
 * orientation, normalized to fractions of the display so the PC can draw the
 * exact aspect ratio, corner radii and camera cutout without model tables.
 */
fun measureScreenShape(context: Context): ScreenShape? = runCatching {
    val display = context.getSystemService(DisplayManager::class.java)
        ?.getDisplay(Display.DEFAULT_DISPLAY)
    val rotation = display?.rotation ?: Surface.ROTATION_0

    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
        val metrics = PhoneDisplay.metrics(context)
        val bounds = metrics.bounds
        val rawW = bounds.width()
        val rawH = bounds.height()
        val (w0, h0) = unrotateDimensions(rawW, rawH, rotation)
        if (w0 <= 0 || h0 <= 0) return null

        val insets = metrics.windowInsets
        val cutout = insets.displayCutout
        val cutouts = cutout?.boundingRects.orEmpty()
            .take(4)
            .mapNotNull { r ->
                normalizeCutoutRect(r.left, r.top, r.right, r.bottom, rawW, rawH, rotation)
            }

        val corners = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            fun cornerRadius(pos: Int): Int =
                insets.getRoundedCorner(pos)?.radius
                    ?: display?.getRoundedCorner(pos)?.radius
                    ?: 0
            normalizeCorners(
                topLeftPx = cornerRadius(RoundedCorner.POSITION_TOP_LEFT),
                topRightPx = cornerRadius(RoundedCorner.POSITION_TOP_RIGHT),
                bottomRightPx = cornerRadius(RoundedCorner.POSITION_BOTTOM_RIGHT),
                bottomLeftPx = cornerRadius(RoundedCorner.POSITION_BOTTOM_LEFT),
                rawW = rawW,
                rawH = rawH,
                rotation = rotation,
            )
        } else {
            null
        }

        val cutoutPath = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            cutout?.cutoutPath?.let { sampleCutoutPath(it, rawW, rawH, rotation) }
        } else {
            null
        }

        ScreenShape(
            aspect = (w0.toFloat() / h0.toFloat()).coerceIn(0.25f, 2.5f),
            corners = corners,
            cutouts = cutouts,
            cutoutPath = cutoutPath,
        )
    } else {
        @Suppress("DEPRECATION")
        val legacyDisplay = display ?: context.getSystemService(WindowManager::class.java)?.defaultDisplay ?: return null
        val dm = DisplayMetrics()
        @Suppress("DEPRECATION")
        legacyDisplay.getRealMetrics(dm)
        val rawW = dm.widthPixels
        val rawH = dm.heightPixels
        val (w0, h0) = unrotateDimensions(rawW, rawH, rotation)
        if (w0 <= 0 || h0 <= 0) return null

        val cutouts = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            legacyDisplay.cutout?.boundingRects.orEmpty()
                .take(4)
                .mapNotNull { r ->
                    normalizeCutoutRect(r.left, r.top, r.right, r.bottom, rawW, rawH, rotation)
                }
        } else {
            emptyList()
        }

        ScreenShape(
            aspect = (w0.toFloat() / h0.toFloat()).coerceIn(0.25f, 2.5f),
            corners = null,
            cutouts = cutouts,
            cutoutPath = null,
        )
    }
}.getOrNull()

/**
 * Whether two measurements are of one screen, so nothing needs telling again. The shape and
 * what's cut out of it count, not the last digits: those differ as the phone is turned.
 */
internal fun sameScreen(a: ScreenShape, b: ScreenShape): Boolean =
    abs(a.aspect - b.aspect) <= 0.01f * b.aspect &&
        a.cutouts.size == b.cutouts.size &&
        (a.corners == null) == (b.corners == null)

internal fun unrotateDimensions(rawW: Int, rawH: Int, rotation: Int): Pair<Int, Int> = when (rotation) {
    Surface.ROTATION_90, Surface.ROTATION_270 -> rawH to rawW
    else -> rawW to rawH
}

internal fun unrotatePoint(x: Float, y: Float, rawW: Float, rawH: Float, rotation: Int): Pair<Float, Float> =
    when (rotation) {
        Surface.ROTATION_90 -> (rawH - y) to x
        Surface.ROTATION_180 -> (rawW - x) to (rawH - y)
        Surface.ROTATION_270 -> y to (rawW - x)
        else -> x to y
    }

internal fun normalizeCutoutRect(
    left: Int,
    top: Int,
    right: Int,
    bottom: Int,
    rawW: Int,
    rawH: Int,
    rotation: Int,
): ScreenRect? {
    if (rawW <= 0 || rawH <= 0 || right <= left || bottom <= top) return null
    val (w0, h0) = unrotateDimensions(rawW, rawH, rotation)
    if (w0 <= 0 || h0 <= 0) return null
    val (x1, y1) = unrotatePoint(left.toFloat(), top.toFloat(), rawW.toFloat(), rawH.toFloat(), rotation)
    val (x2, y2) = unrotatePoint(right.toFloat(), bottom.toFloat(), rawW.toFloat(), rawH.toFloat(), rotation)
    val minX = minOf(x1, x2)
    val maxX = maxOf(x1, x2)
    val minY = minOf(y1, y2)
    val maxY = maxOf(y1, y2)
    val nx = (minX / w0.toFloat()).coerceIn(0f, 1f)
    val ny = (minY / h0.toFloat()).coerceIn(0f, 1f)
    val nw = ((maxX - minX) / w0.toFloat()).coerceIn(0f, 1f - nx)
    val nh = ((maxY - minY) / h0.toFloat()).coerceIn(0f, 1f - ny)
    if (nw <= 0f || nh <= 0f) return null
    return ScreenRect(x = nx, y = ny, w = nw, h = nh)
}

internal fun normalizeCorners(
    topLeftPx: Int,
    topRightPx: Int,
    bottomRightPx: Int,
    bottomLeftPx: Int,
    rawW: Int,
    rawH: Int,
    rotation: Int,
): ScreenCorners? {
    val (w0, _) = unrotateDimensions(rawW, rawH, rotation)
    if (w0 <= 0) return null
    val (tl, tr, br, bl) = when (rotation) {
        Surface.ROTATION_90 -> listOf(bottomLeftPx, topLeftPx, topRightPx, bottomRightPx)
        Surface.ROTATION_180 -> listOf(bottomRightPx, bottomLeftPx, topLeftPx, topRightPx)
        Surface.ROTATION_270 -> listOf(topRightPx, bottomRightPx, bottomLeftPx, topLeftPx)
        else -> listOf(topLeftPx, topRightPx, bottomRightPx, bottomLeftPx)
    }
    if (tl <= 0 && tr <= 0 && br <= 0 && bl <= 0) return null
    val w = w0.toFloat()
    return ScreenCorners(
        tl = (tl.coerceAtLeast(0) / w).coerceIn(0f, 0.5f),
        tr = (tr.coerceAtLeast(0) / w).coerceIn(0f, 0.5f),
        br = (br.coerceAtLeast(0) / w).coerceIn(0f, 0.5f),
        bl = (bl.coerceAtLeast(0) / w).coerceIn(0f, 0.5f),
    )
}

private fun sampleCutoutPath(path: Path, rawW: Int, rawH: Int, rotation: Int): String? {
    val pm = PathMeasure(path, false)
    val contours = mutableListOf<List<Pair<Float, Float>>>()
    val pos = FloatArray(2)
    do {
        val len = pm.length
        if (len > 0f && contours.size < 4) {
            val steps = 20
            val pts = ArrayList<Pair<Float, Float>>(steps)
            for (i in 0 until steps) {
                if (pm.getPosTan(len * i / steps.toFloat(), pos, null)) {
                    pts.add(pos[0] to pos[1])
                }
            }
            if (pts.size >= 3) contours.add(pts)
        }
    } while (pm.nextContour() && contours.size < 4)
    return buildNormalizedSvgPath(contours, rawW, rawH, rotation)
}

internal fun buildNormalizedSvgPath(
    contours: List<List<Pair<Float, Float>>>,
    rawW: Int,
    rawH: Int,
    rotation: Int,
): String? {
    val (w0, h0) = unrotateDimensions(rawW, rawH, rotation)
    if (w0 <= 0 || h0 <= 0 || contours.isEmpty()) return null
    val sb = StringBuilder()
    fun fmt(v: Float): String =
        String.format(Locale.US, "%.4f", v.coerceIn(0f, 1f))
            .trimEnd('0')
            .trimEnd('.')
            .ifEmpty { "0" }

    for (pts in contours) {
        if (pts.size < 3) continue
        pts.forEachIndexed { idx, (px, py) ->
            val (ux, uy) = unrotatePoint(px, py, rawW.toFloat(), rawH.toFloat(), rotation)
            val nx = fmt(ux / w0.toFloat())
            val ny = fmt(uy / h0.toFloat())
            if (idx == 0) {
                if (sb.isNotEmpty()) sb.append(' ')
                sb.append("M ").append(nx).append(' ').append(ny)
            } else {
                sb.append(" L ").append(nx).append(' ').append(ny)
            }
        }
        sb.append(" Z")
    }
    val out = sb.toString()
    return out.takeIf { it.isNotEmpty() && it.length <= 512 }
}

/**
 * The battery as an [Intent.ACTION_BATTERY_CHANGED] broadcast tells it, with
 * Android's estimate of the time to full while charging; null if it's unreadable.
 */
fun batteryFrom(context: Context, intent: Intent): Battery? {
    val level = intent.getIntExtra(BatteryManager.EXTRA_LEVEL, -1)
    val scale = intent.getIntExtra(BatteryManager.EXTRA_SCALE, 100)
    if (level < 0 || scale <= 0) return null
    val plugged = when (intent.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0)) {
        BatteryManager.BATTERY_PLUGGED_AC -> "ac"
        BatteryManager.BATTERY_PLUGGED_USB -> "usb"
        BatteryManager.BATTERY_PLUGGED_WIRELESS -> "wireless"
        else -> null
    }
    val status = intent.getIntExtra(BatteryManager.EXTRA_STATUS, -1)
    val charging = status == BatteryManager.BATTERY_STATUS_CHARGING ||
        status == BatteryManager.BATTERY_STATUS_FULL
    val fullIn: UShort? = if (charging && Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
        val bm = context.getSystemService(BatteryManager::class.java)
        val remainingMs = runCatching { bm?.computeChargeTimeRemaining() ?: -1L }.getOrDefault(-1L)
        if (remainingMs > 0L) {
            ((remainingMs + 59_999L) / 60_000L).coerceIn(1L, 1440L).toUShort()
        } else {
            null
        }
    } else {
        null
    }
    return Battery(
        level = (level * 100 / scale).coerceIn(0, 100).toUByte(),
        charging = charging,
        plugged = plugged,
        fullIn = fullIn,
        cellBars = null,
        cellType = null,
        wifiBars = null,
        saver = batterySaverOn(context),
    )
}

private fun batterySaverOn(context: Context): Boolean =
    context.getSystemService(PowerManager::class.java)?.isPowerSaveMode == true

/**
 * Reports the battery, and its saver going on or off, whenever it changes meaningfully.
 * Everything but the constructor runs on [handler]'s thread.
 */
class BatteryMonitor(
    private val context: Context,
    private val handler: Handler = mainThread(),
    private val onChange: (Battery) -> Unit,
) {
    private var last: Battery? = null

    private val receiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            // The saver's own broadcast says nothing about the level: that stays as it was.
            val battery = if (intent.action == PowerManager.ACTION_POWER_SAVE_MODE_CHANGED) {
                last?.copy(saver = batterySaverOn(context))
            } else {
                batteryFrom(context, intent)
            } ?: return
            if (battery != last) {
                last = battery
                onChange(battery)
            } else {
                app.nectarlink.android.notifications.PhoneBatteryAlerts.checkReminder(context)
            }
        }
    }

    fun start() {
        // ACTION_BATTERY_CHANGED is sticky: the current state arrives at once.
        ContextCompat.registerReceiver(
            context,
            receiver,
            IntentFilter(Intent.ACTION_BATTERY_CHANGED).apply { addAction(PowerManager.ACTION_POWER_SAVE_MODE_CHANGED) },
            null,
            handler,
            ContextCompat.RECEIVER_NOT_EXPORTED,
        )
    }

    fun stop() {
        runCatching { context.unregisterReceiver(receiver) }
        last = null
    }
}

/** Cellular and Wi-Fi signal snapshot reported alongside battery state. */
data class SignalSnapshot(
    val cellBars: UByte? = null,
    val cellType: String? = null,
    val wifiBars: UByte? = null,
)

/**
 * Maps a Wi-Fi RSSI in dBm to `0..4` signal bars, or `null` if the RSSI is
 * invalid (`<= -127` or `>= 0`).
 */
internal fun rssiToWifiBars(rssiDbm: Int): UByte? {
    if (rssiDbm <= -127 || rssiDbm >= 0) return null
    return when {
        rssiDbm >= -55 -> 4u
        rssiDbm >= -67 -> 3u
        rssiDbm >= -78 -> 2u
        rssiDbm >= -88 -> 1u
        else -> 0u
    }
}

/**
 * Maps Android's [TelephonyManager] network type and [TelephonyDisplayInfo]
 * override network type to a short generation label (`"5G"`, `"LTE"`, `"3G"`, `"2G"`).
 */
@Suppress("DEPRECATION")
internal fun networkTypeLabel(networkType: Int, overrideNetworkType: Int = 0): String? {
    when (overrideNetworkType) {
        TelephonyDisplayInfo.OVERRIDE_NETWORK_TYPE_NR_NSA,
        4, // OVERRIDE_NETWORK_TYPE_NR_NSA_MMWAVE
        TelephonyDisplayInfo.OVERRIDE_NETWORK_TYPE_NR_ADVANCED,
        -> return "5G"
        TelephonyDisplayInfo.OVERRIDE_NETWORK_TYPE_LTE_CA,
        TelephonyDisplayInfo.OVERRIDE_NETWORK_TYPE_LTE_ADVANCED_PRO,
        -> return "LTE"
    }
    return when (networkType) {
        TelephonyManager.NETWORK_TYPE_NR -> "5G"
        TelephonyManager.NETWORK_TYPE_LTE,
        TelephonyManager.NETWORK_TYPE_IWLAN,
        19, // NETWORK_TYPE_LTE_CA
        -> "LTE"
        TelephonyManager.NETWORK_TYPE_HSPAP,
        TelephonyManager.NETWORK_TYPE_HSPA,
        TelephonyManager.NETWORK_TYPE_HSDPA,
        TelephonyManager.NETWORK_TYPE_HSUPA,
        TelephonyManager.NETWORK_TYPE_UMTS,
        TelephonyManager.NETWORK_TYPE_EVDO_0,
        TelephonyManager.NETWORK_TYPE_EVDO_A,
        TelephonyManager.NETWORK_TYPE_EVDO_B,
        TelephonyManager.NETWORK_TYPE_EHRPD,
        TelephonyManager.NETWORK_TYPE_TD_SCDMA,
        -> "3G"
        TelephonyManager.NETWORK_TYPE_EDGE,
        TelephonyManager.NETWORK_TYPE_GPRS,
        TelephonyManager.NETWORK_TYPE_CDMA,
        TelephonyManager.NETWORK_TYPE_1xRTT,
        TelephonyManager.NETWORK_TYPE_IDEN,
        TelephonyManager.NETWORK_TYPE_GSM,
        -> "2G"
        else -> null
    }
}

/**
 * Event-driven cellular and Wi-Fi signal monitor. Uses Android system callbacks
 * without polling and without requiring any new permissions.
 */
class SignalMonitor(
    private val context: Context,
    private val handler: Handler = mainThread(),
    private val onChange: (SignalSnapshot) -> Unit,
) {
    private val connectivity = context.getSystemService(ConnectivityManager::class.java)
    private val wifiManager = context.applicationContext.getSystemService(WifiManager::class.java)
    private val telephony = context.getSystemService(TelephonyManager::class.java)
    private val executor = Executor { command -> handler.post(command) }
    private val stateLock = Any()

    private var current = SignalSnapshot()
    private var cellBars: UByte? = null
    private var signalCellType: String? = null
    private var overrideNetworkType: Int = 0
    /**
     * Cached data network type from [TelephonyCallback.DisplayInfoListener]
     * (Android 12+) or [PhoneStateListener.onDataConnectionStateChanged]
     * (Android 8-11), so we never call blocking `telephony.dataNetworkType`
     * Binder IPC on the main thread (#1528).
     */
    private var displayNetworkType: Int? = null
    private var wifiBars: UByte? = null

    private var signalCallback: Any? = null
    private var displayInfoCallback: Any? = null
    private var phoneStateListener: Any? = null

    private val wifiNetworkCallback = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) {
            val caps = runCatching { connectivity?.getNetworkCapabilities(network) }.getOrNull()
            updateWifiBars(extractWifiBars(capabilities = caps))
        }

        override fun onCapabilitiesChanged(network: Network, networkCapabilities: NetworkCapabilities) {
            updateWifiBars(extractWifiBars(capabilities = networkCapabilities))
        }

        override fun onLost(network: Network) {
            updateWifiBars(null)
        }
    }

    private val wifiReceiver = object : BroadcastReceiver() {
        @Suppress("DEPRECATION")
        override fun onReceive(context: Context, intent: Intent) {
            when (intent.action) {
                WifiManager.RSSI_CHANGED_ACTION -> {
                    val rssi = intent.getIntExtra(WifiManager.EXTRA_NEW_RSSI, -127)
                    updateWifiBars(rssiToWifiBars(rssi) ?: extractWifiBars())
                }
                WifiManager.NETWORK_STATE_CHANGED_ACTION -> {
                    updateWifiBars(extractWifiBars())
                }
            }
        }
    }

    private fun extractWifiBars(capabilities: NetworkCapabilities? = null): UByte? {
        val caps = capabilities ?: runCatching {
            connectivity?.activeNetwork?.let { connectivity.getNetworkCapabilities(it) }
        }.getOrNull()
        if (caps != null) {
            if (!caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) return null
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                val transportRssi = (caps.transportInfo as? WifiInfo)?.rssi
                if (transportRssi != null) {
                    rssiToWifiBars(transportRssi)?.let { return it }
                }
                rssiToWifiBars(caps.signalStrength)?.let { return it }
            }
            @Suppress("DEPRECATION")
            val info = runCatching { wifiManager?.connectionInfo }.getOrNull()
            if (info != null && info.networkId != -1) {
                rssiToWifiBars(info.rssi)?.let { return it }
            }
            return 3u
        }
        return null
    }

    internal fun updateWifiBars(bars: UByte?) {
        val next = synchronized(stateLock) {
            if (!running) return
            wifiBars = bars
            snapshotIfChangedLocked()
        } ?: return
        onChange(next)
    }

    internal fun onDisplayInfoUpdate(networkType: Int, overrideType: Int) {
        val next = synchronized(stateLock) {
            if (!running) return
            overrideNetworkType = overrideType
            displayNetworkType = networkType
            snapshotIfChangedLocked()
        } ?: return
        onChange(next)
    }

    internal fun onDataConnectionNetworkType(networkType: Int) {
        val next = synchronized(stateLock) {
            if (!running) return
            displayNetworkType = networkType
            snapshotIfChangedLocked()
        } ?: return
        onChange(next)
    }

    internal fun isDisplayInfoRegisteredForTest(): Boolean =
        synchronized(stateLock) { displayInfoCallback != null }

    private fun updateFromSignalStrength(signalStrength: SignalStrength?) {
        if (signalStrength == null) return
        val level = runCatching { signalStrength.level }.getOrNull()
        val inferred = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            val strengths = runCatching { signalStrength.cellSignalStrengths }.getOrNull().orEmpty()
            when {
                strengths.any { it is CellSignalStrengthNr } -> "5G"
                strengths.any { it is CellSignalStrengthLte } -> "LTE"
                strengths.any { it is CellSignalStrengthWcdma || it is CellSignalStrengthTdscdma } -> "3G"
                strengths.any { it is CellSignalStrengthGsm || it is CellSignalStrengthCdma } -> "2G"
                else -> null
            }
        } else {
            null
        }
        synchronized(stateLock) {
            if (!running) return
            cellBars = level?.coerceIn(0, 4)?.toUByte()
            if (inferred != null) {
                signalCellType = inferred
            }
        }
    }

    private fun resolveCellTypeLocked(): String? {
        val dataNetType = displayNetworkType ?: TelephonyManager.NETWORK_TYPE_UNKNOWN
        val fromManager = networkTypeLabel(dataNetType, overrideNetworkType)
        return when {
            fromManager == "5G" || signalCellType == "5G" -> "5G"
            fromManager != null -> fromManager
            else -> signalCellType
        }
    }

    private var running = false

    private fun snapshotIfChangedLocked(): SignalSnapshot? {
        if (!running) return null
        val next = SignalSnapshot(
            cellBars = cellBars,
            cellType = resolveCellTypeLocked(),
            wifiBars = wifiBars,
        )
        if (next == current) return null
        current = next
        return next
    }

    private fun emitIfChanged() {
        val next = synchronized(stateLock) { snapshotIfChangedLocked() } ?: return
        onChange(next)
    }

    private fun hasPhoneStatePermission(): Boolean =
        ContextCompat.checkSelfPermission(context, Manifest.permission.READ_PHONE_STATE) ==
            PackageManager.PERMISSION_GRANTED

    fun start() {
        synchronized(stateLock) {
            if (running) return
            running = true
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            runCatching { updateFromSignalStrength(telephony?.signalStrength) }
        }
        val initialWifi = extractWifiBars()
        synchronized(stateLock) {
            if (!running) return
            wifiBars = initialWifi
        }

        runCatching {
            val request = NetworkRequest.Builder()
                .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
                .build()
            connectivity?.registerNetworkCallback(request, wifiNetworkCallback, handler)
        }
        @Suppress("DEPRECATION")
        runCatching {
            val filter = IntentFilter().apply {
                addAction(WifiManager.RSSI_CHANGED_ACTION)
                addAction(WifiManager.NETWORK_STATE_CHANGED_ACTION)
            }
            ContextCompat.registerReceiver(context, wifiReceiver, filter, null, handler, ContextCompat.RECEIVER_NOT_EXPORTED)
        }

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            val tm = telephony
            if (tm != null) {
                val sigCb = object : TelephonyCallback(), TelephonyCallback.SignalStrengthsListener {
                    override fun onSignalStrengthsChanged(signalStrength: SignalStrength) {
                        updateFromSignalStrength(signalStrength)
                        emitIfChanged()
                    }
                }
                if (runCatching { tm.registerTelephonyCallback(executor, sigCb) }.isSuccess) {
                    val stillRunning = synchronized(stateLock) {
                        if (running) {
                            signalCallback = sigCb
                            true
                        } else {
                            false
                        }
                    }
                    if (!stillRunning) {
                        runCatching { tm.unregisterTelephonyCallback(sigCb) }
                    }
                }

                val dispCb = object : TelephonyCallback(), TelephonyCallback.DisplayInfoListener {
                    override fun onDisplayInfoChanged(telephonyDisplayInfo: TelephonyDisplayInfo) {
                        onDisplayInfoUpdate(
                            networkType = telephonyDisplayInfo.networkType,
                            overrideType = telephonyDisplayInfo.overrideNetworkType,
                        )
                    }
                }
                if (runCatching { tm.registerTelephonyCallback(executor, dispCb) }.isSuccess) {
                    val stillRunning = synchronized(stateLock) {
                        if (running) {
                            displayInfoCallback = dispCb
                            true
                        } else {
                            false
                        }
                    }
                    if (!stillRunning) {
                        runCatching { tm.unregisterTelephonyCallback(dispCb) }
                    }
                }
            }
        } else {
            val tm = telephony
            if (tm != null) {
                @Suppress("DEPRECATION")
                val listener = object : PhoneStateListener() {
                    @Deprecated("Deprecated in Java")
                    override fun onSignalStrengthsChanged(signalStrength: SignalStrength?) {
                        updateFromSignalStrength(signalStrength)
                        emitIfChanged()
                    }

                    @Deprecated("Deprecated in Java")
                    override fun onDataConnectionStateChanged(state: Int, networkType: Int) {
                        onDataConnectionNetworkType(networkType)
                    }
                }
                @Suppress("DEPRECATION")
                val registered = run {
                    val events = if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R || hasPhoneStatePermission()) {
                        PhoneStateListener.LISTEN_SIGNAL_STRENGTHS or PhoneStateListener.LISTEN_DATA_CONNECTION_STATE
                    } else {
                        PhoneStateListener.LISTEN_SIGNAL_STRENGTHS
                    }
                    runCatching { tm.listen(listener, events) }.isSuccess ||
                        (
                            events != PhoneStateListener.LISTEN_SIGNAL_STRENGTHS &&
                                runCatching { tm.listen(listener, PhoneStateListener.LISTEN_SIGNAL_STRENGTHS) }.isSuccess
                            )
                }
                if (registered) {
                    val stillRunning = synchronized(stateLock) {
                        if (running) {
                            phoneStateListener = listener
                            true
                        } else {
                            false
                        }
                    }
                    if (!stillRunning) {
                        @Suppress("DEPRECATION")
                        runCatching { tm.listen(listener, PhoneStateListener.LISTEN_NONE) }
                    }
                }
            }
        }

        emitIfChanged()
    }

    fun stop() {
        val sigCb: Any?
        val dispCb: Any?
        val legacyListener: Any?
        synchronized(stateLock) {
            if (!running) return
            running = false
            sigCb = signalCallback
            dispCb = displayInfoCallback
            legacyListener = phoneStateListener
            signalCallback = null
            displayInfoCallback = null
            phoneStateListener = null
            cellBars = null
            signalCellType = null
            overrideNetworkType = 0
            displayNetworkType = null
            wifiBars = null
        }
        runCatching { connectivity?.unregisterNetworkCallback(wifiNetworkCallback) }
        runCatching { context.unregisterReceiver(wifiReceiver) }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            (sigCb as? TelephonyCallback)?.let { cb ->
                runCatching { telephony?.unregisterTelephonyCallback(cb) }
            }
            (dispCb as? TelephonyCallback)?.let { cb ->
                runCatching { telephony?.unregisterTelephonyCallback(cb) }
            }
        } else {
            @Suppress("DEPRECATION")
            (legacyListener as? PhoneStateListener)?.let { listener ->
                runCatching { telephony?.listen(listener, PhoneStateListener.LISTEN_NONE) }
            }
        }
    }
}

/**
 * The parts of a network's link properties that matter to reaching a PC:
 * which network and interface, its addresses (without the lifetimes Android
 * renews on every IPv6 router advertisement), its DNS servers and whether it
 * has a default route. Order doesn't matter.
 */
internal data class LinkShape(
    val network: String,
    val iface: String?,
    val addresses: Set<String>,
    val dns: Set<String>,
    val defaultRoute: Boolean,
) {
    companion object {
        fun of(network: String, iface: String?, addresses: List<String>, dns: List<String>, defaultRoute: Boolean) =
            LinkShape(network, iface, addresses.toSet(), dns.toSet(), defaultRoute)

        fun of(network: Network, link: LinkProperties) = of(
            network = network.toString(),
            iface = link.interfaceName,
            addresses = link.linkAddresses.map { "${it.address.hostAddress}/${it.prefixLength}" },
            dns = link.dnsServers.map { it.hostAddress.orEmpty() },
            defaultRoute = link.routes.any { it.isDefaultRoute },
        )
    }
}

/**
 * Tells the core when connectivity changes. Android doesn't let native code
 * watch the network, so iroh needs this to re-check paths quickly.
 *
 * Also watches the phone's own hotspot and tethering, which serve other
 * devices rather than acting as the phone's default network: turning them
 * on or off changes no default network, only a system broadcast says so.
 */
class NetworkMonitor(private val context: Context, private val onChange: (defaultNetwork: Boolean) -> Unit) {
    private val connectivity = context.getSystemService(ConnectivityManager::class.java)
    private val main = Handler(Looper.getMainLooper())

    /** The interfaces the system last reported as tethered. */
    @Volatile private var tethered: Set<String> = emptySet()

    private val recheck = Runnable { onChange(false) }

    private val callback = object : ConnectivityManager.NetworkCallback() {
        /** Whether the default network was confirmed working, last we heard. */
        private var validated = false

        /** The default network's link properties as last reported, in the parts that matter. */
        private var shape: LinkShape? = null

        override fun onAvailable(network: Network) = onChange(true)
        override fun onLost(network: Network) {
            validated = false
            shape = null
            onChange(true)
        }

        // Right after boot a network is "available" before it has its
        // addresses and routes, and before it's known to work: both come
        // later, and the core has to hear of them too. Android also calls this
        // each time an IPv6 router renews an address's lifetime, every few
        // minutes on many home networks, and each call re-checked every path
        // and woke Elevated all night: only a change that matters counts.
        override fun onLinkPropertiesChanged(network: Network, linkProperties: LinkProperties) {
            val now = LinkShape.of(network, linkProperties)
            if (now == shape) return
            shape = now
            onChange(true)
        }
        override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) {
            val now = capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)
            if (now != validated) {
                validated = now
                onChange(true)
            }
        }
    }

    private val tetherReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.action == ACTION_TETHER_STATE_CHANGED) {
                tethered = buildSet {
                    for (extra in TETHERED_EXTRAS) intent.getStringArrayListExtra(extra)?.let(::addAll)
                }
            }
            onChange(false)
            // A tethering interface can get its address a moment after the broadcast.
            main.removeCallbacks(recheck)
            main.postDelayed(recheck, RECHECK_MS)
        }
    }

    fun start() {
        connectivity?.registerDefaultNetworkCallback(callback)
        // Only the system sends these (protected broadcasts), and it sends
        // them from the network stack rather than as the system itself, so the
        // receiver has to be exported to hear them. Both are sticky: the
        // current state arrives right away.
        runCatching {
            val filter = IntentFilter().apply {
                addAction(ACTION_TETHER_STATE_CHANGED)
                addAction(ACTION_WIFI_AP_STATE_CHANGED)
            }
            ContextCompat.registerReceiver(context, tetherReceiver, filter, ContextCompat.RECEIVER_EXPORTED)
        }
    }

    fun stop() {
        runCatching { connectivity?.unregisterNetworkCallback(callback) }
        runCatching { context.unregisterReceiver(tetherReceiver) }
        main.removeCallbacks(recheck)
    }

    /**
     * The links a PC could share with the phone: Wi-Fi, Ethernet, a USB link,
     * a VPN such as Tailscale (#397), or the phone's own hotspot or
     * tethering. Mobile data alone isn't one, unless Connect over mobile
     * data is on.
     */
    @Suppress("DEPRECATION")
    internal fun links(): LocalLinks {
        val manager = connectivity ?: return LocalLinks.UNKNOWN
        return runCatching {
            val networks = manager.allNetworks.map { network ->
                val link = manager.getLinkProperties(network)
                val caps = manager.getNetworkCapabilities(network)
                LocalLinks.SystemNetwork(
                    iface = link?.interfaceName,
                    localOnly = caps != null && isLocalNetwork(caps),
                    wifi = caps?.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) == true,
                    local = caps != null && LOCAL_TRANSPORTS.any(caps::hasTransport),
                    lan = caps != null && LAN_TRANSPORTS.any(caps::hasTransport),
                    ipv4 = link?.linkAddresses.orEmpty().mapNotNull {
                        (it.address as? Inet4Address)?.hostAddress
                    },
                )
            }
            LocalLinks.classify(networks, interfaces(), tethered)
        }.getOrDefault(LocalLinks.UNKNOWN)
    }

    private fun isLocalNetwork(caps: NetworkCapabilities): Boolean =
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.VANILLA_ICE_CREAM &&
            caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_LOCAL_NETWORK)

    private fun interfaces(): List<LocalLinks.Interface> = runCatching {
        NetworkInterface.getNetworkInterfaces()?.toList().orEmpty().map { nic ->
            LocalLinks.Interface(
                name = nic.name,
                up = runCatching { nic.isUp }.getOrDefault(false),
                loopback = runCatching { nic.isLoopback }.getOrDefault(false),
                ipv4 = nic.inetAddresses.toList().filterIsInstance<Inet4Address>().mapNotNull { it.hostAddress },
            )
        }
    }.getOrDefault(emptyList())

    private companion object {
        // Not in the SDK, but sent by every Android version since tethering came in.
        const val ACTION_TETHER_STATE_CHANGED = "android.net.conn.TETHER_STATE_CHANGED"
        const val ACTION_WIFI_AP_STATE_CHANGED = "android.net.wifi.WIFI_AP_STATE_CHANGED"

        /** Tethered interfaces, and those of a hotspot an app started for itself (two names over the years). */
        val TETHERED_EXTRAS = listOf("tetherArray", "android.net.extra.ACTIVE_LOCAL_ONLY", "localOnlyArray")

        const val RECHECK_MS = 3_000L

        val LAN_TRANSPORTS = buildList {
            add(NetworkCapabilities.TRANSPORT_WIFI)
            add(NetworkCapabilities.TRANSPORT_ETHERNET)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) add(NetworkCapabilities.TRANSPORT_USB)
        }
        val LOCAL_TRANSPORTS = LAN_TRANSPORTS + NetworkCapabilities.TRANSPORT_VPN
    }
}

/**
 * Listens for NectarLink appearance preference changes, media artwork color
 * changes, and Material You wallpaper/configuration color changes without polling.
 */
class AccentMonitor(
    private val context: Context,
    private val handler: Handler = mainThread(),
    private val onChange: (UInt?) -> Unit,
) {
    private var lastReported: UInt? = null
    @Volatile private var activeMediaColor: UInt? = null
    private val prefs = runCatching {
        context.applicationContext.getSharedPreferences("appearance", Context.MODE_PRIVATE)
    }.getOrNull()

    private val prefsListener = android.content.SharedPreferences.OnSharedPreferenceChangeListener { _, _ ->
        emitSoon()
    }

    private val emit = Runnable { emitIfChanged() }

    /** Android tells of a setting and of a new configuration on the main thread: looked at on [handler]'s. */
    private fun emitSoon() {
        handler.removeCallbacks(emit)
        handler.post(emit)
    }

    private val secureObserver = object : android.database.ContentObserver(handler) {
        override fun onChange(selfChange: Boolean) {
            emitIfChanged()
        }
    }

    private val colorsListener = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        WallpaperManager.OnColorsChangedListener { colors, which ->
            if ((which and (WallpaperManager.FLAG_SYSTEM or WallpaperManager.FLAG_LOCK)) == 0) {
                return@OnColorsChangedListener
            }
            emitIfChanged(colors)
        }
    } else {
        null
    }

    private val componentCallbacks = object : ComponentCallbacks {
        override fun onConfigurationChanged(newConfig: Configuration) {
            emitSoon()
        }

        @Deprecated("Deprecated in Java")
        override fun onLowMemory() = Unit
    }

    @Synchronized
    private fun emitIfChanged(wallpaperColors: WallpaperColors? = null, force: Boolean = false) {
        val next = materialYouAccent(
            context = context,
            wallpaperColors = wallpaperColors,
            activeMediaColor = activeMediaColor,
        )
        if (next != null && (force || next != lastReported)) {
            lastReported = next
            onChange(next)
        }
    }

    /** The colour of what plays now. From any thread, without waiting for a look at the colours. */
    fun updateMediaColor(color: UInt?) {
        if (activeMediaColor == color) return
        activeMediaColor = color
        emitSoon()
    }

    @Synchronized
    fun syncNow() {
        emitIfChanged(force = true)
    }

    fun start() {
        prefs?.registerOnSharedPreferenceChangeListener(prefsListener)
        runCatching {
            val uri = Settings.Secure.getUriFor("theme_customization_overlay_packages")
            if (uri != null) {
                context.contentResolver.registerContentObserver(uri, false, secureObserver)
            }
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            colorsListener?.let { listener ->
                runCatching {
                    context.getSystemService(WallpaperManager::class.java)
                        ?.addOnColorsChangedListener(listener, handler)
                }
            }
        }
        runCatching { context.registerComponentCallbacks(componentCallbacks) }
        emitIfChanged(force = true)
    }

    fun stop() {
        prefs?.unregisterOnSharedPreferenceChangeListener(prefsListener)
        runCatching { context.contentResolver.unregisterContentObserver(secureObserver) }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            colorsListener?.let { listener ->
                runCatching {
                    context.getSystemService(WallpaperManager::class.java)
                        ?.removeOnColorsChangedListener(listener)
                }
            }
        }
        runCatching { context.unregisterComponentCallbacks(componentCallbacks) }
    }
}

