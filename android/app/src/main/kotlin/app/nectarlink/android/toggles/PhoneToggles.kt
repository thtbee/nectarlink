// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.toggles

import android.app.NotificationManager
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.database.ContentObserver
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraManager
import android.location.LocationManager
import android.media.AudioManager
import android.net.Uri
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.util.Log
import androidx.core.content.ContextCompat
import app.nectarlink.android.core.CapabilityIds
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.media.ACTION_VOLUME_CHANGED
import app.nectarlink.android.webcam.WebcamService
import app.nectarlink.core.PhoneToggleValue
import app.nectarlink.core.PhoneToggles as CorePhoneToggles
import app.nectarlink.services.client.NectarlinkServiceContract
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/**
 * Reads, watches, and changes the phone's quick settings for paired PCs
 * (`docs/protocol/toggles.md`).
 *
 * [start], [stop] and what they watch run on [handler]'s thread, which Core keeps off the
 * main one: each volume or brightness step reads a dozen settings from the system.
 */
class PhoneToggles(
    context: Context,
    private val handler: Handler = Handler(Looper.getMainLooper()),
    private val onChanged: (CorePhoneToggles) -> Unit,
    private val onCapabilitiesChanged: () -> Unit,
) {
    private val context = context.applicationContext
    private val audio = this.context.getSystemService(AudioManager::class.java)
    private val notifications = this.context.getSystemService(NotificationManager::class.java)
    private val camera = this.context.getSystemService(CameraManager::class.java)
    private val wifi = this.context.getSystemService(WifiManager::class.java)
    private val bluetooth = this.context.getSystemService(BluetoothManager::class.java)
    private val location = this.context.getSystemService(LocationManager::class.java)

    private val torchCameraId: String? by lazy { findTorchCamera() }
    @Volatile private var torchOn: Boolean = false
    private var started = false
    private var lastSent: CorePhoneToggles? = null
    private var webcamWatch: Job? = null

    private val emitRunnable = Runnable { pushIfChanged() }
    private val followUpRunnable = Runnable { pushIfChanged() }

    private val torchCallback = object : CameraManager.TorchCallback() {
        override fun onTorchModeChanged(cameraId: String, enabled: Boolean) {
            if (cameraId == torchCameraId && torchOn != enabled) {
                torchOn = enabled
                schedulePush()
            }
        }
    }

    private val settingsObserver = object : ContentObserver(handler) {
        override fun onChange(selfChange: Boolean) {
            schedulePush()
        }
    }

    private val receiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.action == NotificationManager.ACTION_NOTIFICATION_POLICY_ACCESS_GRANTED_CHANGED) {
                onCapabilitiesChanged()
            }
            schedulePush()
        }
    }

    fun start() {
        if (started) return
        started = true
        if (torchCameraId != null) {
            runCatching { camera?.registerTorchCallback(torchCallback, handler) }
                .onFailure { Log.w(TAG, "torch callback failed", it) }
        }
        runCatching {
            context.contentResolver.registerContentObserver(
                Settings.System.getUriFor(Settings.System.SCREEN_BRIGHTNESS),
                false,
                settingsObserver,
            )
            context.contentResolver.registerContentObserver(
                Settings.System.getUriFor(Settings.System.SCREEN_BRIGHTNESS_MODE),
                false,
                settingsObserver,
            )
            context.contentResolver.registerContentObserver(
                Settings.Global.getUriFor(Settings.Global.BLUETOOTH_ON),
                false,
                settingsObserver,
            )
        }.onFailure { Log.w(TAG, "settings observer failed", it) }

        val filter = IntentFilter().apply {
            addAction(NotificationManager.ACTION_INTERRUPTION_FILTER_CHANGED)
            addAction(NotificationManager.ACTION_NOTIFICATION_POLICY_ACCESS_GRANTED_CHANGED)
            addAction(AudioManager.RINGER_MODE_CHANGED_ACTION)
            addAction(ACTION_VOLUME_CHANGED)
            addAction(WifiManager.WIFI_STATE_CHANGED_ACTION)
            addAction(BluetoothAdapter.ACTION_STATE_CHANGED)
            addAction(LocationManager.MODE_CHANGED_ACTION)
        }
        ContextCompat.registerReceiver(context, receiver, filter, null, handler, ContextCompat.RECEIVER_NOT_EXPORTED)
        // The flashlight follows the webcam while it streams, so the PC hears when
        // the webcam starts, stops or switches its torch. Without this the PC kept
        // showing a torch from the last webcam session as on (#353).
        webcamWatch = CoroutineScope(Dispatchers.Main).launch {
            WebcamService.session
                .map { Triple(it.active, it.hasFlash, it.torchOn) }
                .distinctUntilChanged()
                .drop(1)
                .collect { schedulePush() }
        }
        pushNow()
    }

    fun stop() {
        if (!started) return
        started = false
        handler.removeCallbacks(emitRunnable)
        handler.removeCallbacks(followUpRunnable)
        webcamWatch?.cancel()
        webcamWatch = null
        if (torchCameraId != null) {
            runCatching { camera?.unregisterTorchCallback(torchCallback) }
        }
        runCatching { context.contentResolver.unregisterContentObserver(settingsObserver) }
        runCatching { context.unregisterReceiver(receiver) }
    }

    /** What `toggles.*` capabilities this phone currently offers. */
    fun capabilities(): List<String> = buildList {
        add(CapabilityIds.TOGGLES_READ)
        add(CapabilityIds.TOGGLES_RINGER)
        add(CapabilityIds.TOGGLES_VOLUME)
        add(CapabilityIds.TOGGLES_VOLUMES)
        if (torchCameraId != null) add(CapabilityIds.TOGGLES_FLASHLIGHT)
        if (canChangeDnd(context)) add(CapabilityIds.TOGGLES_DND)
        if (canChangeBrightness(context)) add(CapabilityIds.TOGGLES_BRIGHTNESS)
        // Through the helper's shell otherwise: a ROM's service has no such call (#1447).
        if (hasWriteSettings(context) || Elevated.helperRunning) add(CapabilityIds.TOGGLES_AUTO_BRIGHTNESS)
        if (Elevated.hasCapability(NectarlinkServiceContract.CAP_SYSTEM_TOGGLES)) {
            add(CapabilityIds.TOGGLES_WIFI)
            add(CapabilityIds.TOGGLES_BLUETOOTH)
        }
        // Through the helper's shell only: a ROM's service has no location call (#746).
        if (Elevated.helperRunning) add(CapabilityIds.TOGGLES_LOCATION)
        addAll(pcActiveCapabilities(app.nectarlink.android.ui.Preferences.isQuietWhileUsingPc(context)))
    }

    /** Reads the current state of all phone quick settings. */
    fun snapshot(): CorePhoneToggles = CorePhoneToggles(
        dnd = readDnd(),
        ringer = readRinger(),
        flashlight = readFlashlight(),
        volume = readVolume(AudioManager.STREAM_MUSIC).toUByte(),
        brightness = readBrightness().toUByte(),
        wifi = readWifi(),
        bluetooth = readBluetooth(),
        location = readLocation(),
        ringVolume = readVolume(AudioManager.STREAM_RING).toUByte(),
        notificationVolume = readVolume(AudioManager.STREAM_NOTIFICATION).toUByte(),
        alarmVolume = readVolume(AudioManager.STREAM_ALARM).toUByte(),
        autoBrightness = readAutoBrightness(),
    )

    /** Forces an immediate snapshot push to `nectarlink-core`. */
    @Synchronized
    fun pushNow() {
        val current = snapshot()
        lastSent = current
        onChanged(current)
    }

    /** Changes one quick setting on the phone (`phone.toggle.set`). */
    fun set(id: String, value: PhoneToggleValue): Boolean {
        val ok = runCatching {
            when (id) {
                "dnd" -> {
                    val on = (value as? PhoneToggleValue.Bool)?.on ?: return false
                    setDnd(on)
                }
                "ringer" -> {
                    val mode = (value as? PhoneToggleValue.Mode)?.mode ?: return false
                    setRinger(mode)
                }
                "flashlight" -> {
                    val on = (value as? PhoneToggleValue.Bool)?.on ?: return false
                    setFlashlight(on)
                }
                "volume" -> {
                    val level = (value as? PhoneToggleValue.Level)?.level?.toInt() ?: return false
                    setVolume(level)
                }
                "ring_volume", "notification_volume", "alarm_volume" -> {
                    val level = (value as? PhoneToggleValue.Level)?.level?.toInt() ?: return false
                    setOtherVolume(
                        when (id) {
                            "ring_volume" -> AudioManager.STREAM_RING
                            "notification_volume" -> AudioManager.STREAM_NOTIFICATION
                            else -> AudioManager.STREAM_ALARM
                        },
                        level,
                    )
                }
                "auto_brightness" -> {
                    val on = (value as? PhoneToggleValue.Bool)?.on ?: return false
                    setAutoBrightness(on)
                }
                "brightness" -> {
                    val level = (value as? PhoneToggleValue.Level)?.level?.toInt() ?: return false
                    setBrightness(level)
                }
                "wifi" -> {
                    val on = (value as? PhoneToggleValue.Bool)?.on ?: return false
                    Elevated.runCommand(if (on) "svc wifi enable" else "svc wifi disable")
                }
                "bluetooth" -> {
                    val on = (value as? PhoneToggleValue.Bool)?.on ?: return false
                    Elevated.runCommand(if (on) "svc bluetooth enable" else "svc bluetooth disable")
                }
                "location" -> {
                    val on = (value as? PhoneToggleValue.Bool)?.on ?: return false
                    if (!Elevated.helperRunning) return false
                    setLocation(on)
                }
                "hotspot" -> {
                    val on = (value as? PhoneToggleValue.Bool)?.on ?: return false
                    Elevated.runCommand(if (on) "hotspot on" else "hotspot off")
                }
                "pc_active" -> {
                    val on = (value as? PhoneToggleValue.Bool)?.on ?: return false
                    app.nectarlink.android.notifications.NotificationListener.setPcActive(on)
                    true
                }
                else -> false
            }
        }.onFailure { Log.w(TAG, "toggle $id failed", it) }.getOrDefault(false)
        if (ok && id != "pc_active") {
            pushIfChanged()
            schedulePush()
            handler.removeCallbacks(followUpRunnable)
            handler.postDelayed(followUpRunnable, FOLLOW_UP_MS)
        }
        return ok
    }

    private fun schedulePush() {
        handler.removeCallbacks(emitRunnable)
        handler.postDelayed(emitRunnable, DEBOUNCE_MS)
    }

    @Synchronized
    private fun pushIfChanged() {
        val current = snapshot()
        if (current != lastSent) {
            lastSent = current
            onChanged(current)
        }
    }

    private fun readDnd(): Boolean {
        val filter = notifications?.currentInterruptionFilter ?: return false
        return filter != NotificationManager.INTERRUPTION_FILTER_ALL &&
            filter != NotificationManager.INTERRUPTION_FILTER_UNKNOWN
    }

    private fun setDnd(on: Boolean): Boolean {
        val nm = notifications ?: return false
        if (!nm.isNotificationPolicyAccessGranted) return false
        nm.setInterruptionFilter(
            if (on) NotificationManager.INTERRUPTION_FILTER_PRIORITY
            else NotificationManager.INTERRUPTION_FILTER_ALL,
        )
        return true
    }

    private fun readRinger(): String = when (audio?.ringerMode) {
        AudioManager.RINGER_MODE_SILENT -> "silent"
        AudioManager.RINGER_MODE_VIBRATE -> "vibrate"
        else -> "ring"
    }

    private fun setRinger(mode: String): Boolean {
        val am = audio ?: return false
        val target = when (mode) {
            "ring" -> AudioManager.RINGER_MODE_NORMAL
            "vibrate" -> AudioManager.RINGER_MODE_VIBRATE
            "silent" -> {
                if (notifications?.isNotificationPolicyAccessGranted != true) return false
                AudioManager.RINGER_MODE_SILENT
            }
            else -> return false
        }
        // Leaving silent mode when DND was turned on by silent ringer requires policy access too.
        if (am.ringerMode == AudioManager.RINGER_MODE_SILENT &&
            notifications?.isNotificationPolicyAccessGranted == false
        ) {
            return false
        }
        am.ringerMode = target
        return true
    }

    // While the phone is a webcam it holds the camera, and Android refuses
    // the torch to anyone else: the webcam's own torch then (#353).
    private fun setFlashlight(on: Boolean): Boolean {
        val webcam = WebcamService.session.value
        if (webcam.active) {
            if (!webcam.hasFlash) return false
            WebcamService.setTorch(on)
            return true
        }
        val camId = torchCameraId ?: return false
        val cm = camera ?: return false
        return runCatching { cm.setTorchMode(camId, on) }
            .onSuccess { torchOn = on }
            .onFailure { Log.i(TAG, "can't switch the flashlight", it) }
            .isSuccess
    }

    /** The flashlight: the webcam's torch while it streams, else the phone's. */
    private fun readFlashlight(): Boolean? {
        val webcam = WebcamService.session.value
        return when {
            webcam.active && webcam.hasFlash -> webcam.torchOn
            torchCameraId != null -> torchOn
            else -> null
        }
    }

    /** The lowest step [stream] takes: an alarm never goes to 0. */
    private fun minIndex(am: AudioManager, stream: Int): Int =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) am.getStreamMinVolume(stream) else 0

    private fun readVolume(stream: Int): Int {
        val am = audio ?: return 0
        return levelOf(am.getStreamVolume(stream), minIndex(am, stream), am.getStreamMaxVolume(stream))
    }

    private fun setVolume(level: Int): Boolean {
        val am = audio ?: return false
        val stream = AudioManager.STREAM_MUSIC
        val wanted = indexFor(level, minIndex(am, stream), am.getStreamMaxVolume(stream))
        am.setStreamVolume(stream, wanted, 0)
        // Some phones ignore this without a word (FuntouchOS, #266). Elevated's
        // helper can still get there with the volume keys.
        if (am.getStreamVolume(stream) != wanted &&
            Elevated.hasCapability(NectarlinkServiceContract.CAP_SYSTEM_TOGGLES)
        ) {
            Elevated.setMusicVolume(wanted)
        }
        return true
    }

    /**
     * The ring, notification or alarm volume (#1447). A phone that ignores the
     * app's request takes the helper's, where it runs. False when neither did.
     */
    private fun setOtherVolume(stream: Int, level: Int): Boolean {
        val am = audio ?: return false
        val wanted = indexFor(level, minIndex(am, stream), am.getStreamMaxVolume(stream))
        // Refused while silent without Do Not Disturb access: thrown, and caught by [set].
        am.setStreamVolume(stream, wanted, 0)
        if (am.getStreamVolume(stream) == wanted) return true
        // A volume Do Not Disturb holds quiet reads 0 whatever it's set to.
        if (readDnd()) return true
        return Elevated.helperRunning &&
            Elevated.runCommand(app.nectarlink.android.elevated.HelperAllowedCommands.volumeCommand(stream, wanted))
    }

    /** Whether brightness follows the light around the phone; null on a phone that can't. */
    private fun readAutoBrightness(): Boolean? {
        if (!hasAutoBrightness) return null
        return runCatching {
            Settings.System.getInt(context.contentResolver, Settings.System.SCREEN_BRIGHTNESS_MODE) ==
                Settings.System.SCREEN_BRIGHTNESS_MODE_AUTOMATIC
        }.getOrNull()
    }

    private fun setAutoBrightness(on: Boolean): Boolean {
        if (!hasAutoBrightness) return false
        if (Settings.System.canWrite(context)) {
            return Settings.System.putInt(
                context.contentResolver,
                Settings.System.SCREEN_BRIGHTNESS_MODE,
                if (on) Settings.System.SCREEN_BRIGHTNESS_MODE_AUTOMATIC else Settings.System.SCREEN_BRIGHTNESS_MODE_MANUAL,
            )
        }
        return Elevated.helperRunning &&
            Elevated.runCommand(app.nectarlink.android.elevated.HelperAllowedCommands.autoBrightnessCommand(on))
    }

    /** What Android's own settings go by, or a light sensor where a phone maker doesn't say. */
    private val hasAutoBrightness: Boolean by lazy {
        val system = android.content.res.Resources.getSystem()
        val said = runCatching {
            system.getIdentifier("config_automatic_brightness_available", "bool", "android")
                .takeIf { it != 0 }?.let(system::getBoolean)
        }.getOrNull()
        said == true || context.packageManager.hasSystemFeature(PackageManager.FEATURE_SENSOR_LIGHT)
    }

    private fun readBrightness(): Int {
        val raw = runCatching {
            Settings.System.getInt(context.contentResolver, Settings.System.SCREEN_BRIGHTNESS, 128)
        }.getOrDefault(128)
        return ((raw.coerceIn(0, 255) * 100f) / 255f).roundToInt().coerceIn(0, 100)
    }

    private fun setBrightness(level: Int): Boolean {
        val raw = ((level.coerceIn(0, 100) * 255f) / 100f).roundToInt().coerceIn(0, 255)
        if (Settings.System.canWrite(context)) {
            return Settings.System.putInt(
                context.contentResolver,
                Settings.System.SCREEN_BRIGHTNESS,
                raw,
            )
        }
        if (Elevated.hasCapability(NectarlinkServiceContract.CAP_SYSTEM_TOGGLES)) {
            return Elevated.runCommand("settings put system screen_brightness $raw")
        }
        return false
    }

    private fun readWifi(): Boolean = runCatching { wifi?.isWifiEnabled == true }.getOrDefault(false)

    /** Whether location is on; null when it can't be read. */
    private fun readLocation(): Boolean? = runCatching {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            location?.isLocationEnabled
        } else {
            @Suppress("DEPRECATION")
            Settings.Secure.getInt(context.contentResolver, Settings.Secure.LOCATION_MODE) !=
                Settings.Secure.LOCATION_MODE_OFF
        }
    }.getOrNull()

    /** Location on or off through the helper: the location service's command where there is one (Android 11+). */
    private fun setLocation(on: Boolean): Boolean {
        val (service, setting) = app.nectarlink.android.elevated.HelperAllowedCommands.locationCommands(on)
        return Elevated.runCommand(if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) service else setting)
    }

    private fun readBluetooth(): Boolean =
        runCatching { bluetooth?.adapter?.isEnabled }.getOrNull()
            ?: runCatching {
                Settings.Global.getInt(context.contentResolver, Settings.Global.BLUETOOTH_ON, 0) != 0
            }.getOrDefault(false)

    private fun findTorchCamera(): String? = runCatching {
        if (Build.HARDWARE == "ranchu" || Build.HARDWARE == "goldfish" || Build.MODEL.contains("sdk_gphone")) {
            return null
        }
        val cm = camera ?: return null
        var fallback: String? = null
        for (id in cm.cameraIdList) {
            val chars = cm.getCameraCharacteristics(id)
            if (chars.get(CameraCharacteristics.FLASH_INFO_AVAILABLE) == true) {
                if (chars.get(CameraCharacteristics.LENS_FACING) == CameraCharacteristics.LENS_FACING_BACK) {
                    return id
                }
                if (fallback == null) fallback = id
            }
        }
        fallback
    }.getOrNull()

    companion object {
        private const val TAG = "PhoneToggles"
        private const val DEBOUNCE_MS = 120L
        private const val FOLLOW_UP_MS = 450L
        internal const val CAP_PC_ACTIVE_OPT_IN = CapabilityIds.TOGGLES_PC_ACTIVE_OPT_IN
        internal const val CAP_PC_ACTIVE_WANT = CapabilityIds.TOGGLES_PC_ACTIVE_WANT

        /** A volume's step [index] as 0 to 100, from its lowest step to its highest. */
        internal fun levelOf(index: Int, min: Int, max: Int): Int {
            val top = max.coerceAtLeast(min + 1)
            return (((index.coerceIn(min, top) - min) * 100f) / (top - min)).roundToInt().coerceIn(0, 100)
        }

        /** The step nearest to [level] (0 to 100) for a volume that goes from [min] to [max]. */
        internal fun indexFor(level: Int, min: Int, max: Int): Int {
            val top = max.coerceAtLeast(min + 1)
            return (min + ((level.coerceIn(0, 100) / 100f) * (top - min)).roundToInt()).coerceIn(min, top)
        }

        internal fun pcActiveCapabilities(quietWhileUsingPc: Boolean): List<String> =
            if (quietWhileUsingPc) {
                listOf(CAP_PC_ACTIVE_OPT_IN, CAP_PC_ACTIVE_WANT)
            } else {
                listOf(CAP_PC_ACTIVE_OPT_IN)
            }

        fun hasDndAccess(context: Context): Boolean =
            context.getSystemService(NotificationManager::class.java)?.isNotificationPolicyAccessGranted == true

        fun hasWriteSettings(context: Context): Boolean = Settings.System.canWrite(context)

        fun canChangeDnd(context: Context): Boolean = hasDndAccess(context)

        fun canChangeBrightness(context: Context): Boolean =
            hasWriteSettings(context) || Elevated.hasCapability(NectarlinkServiceContract.CAP_SYSTEM_TOGGLES)

        fun dndSettingsIntent(): Intent =
            Intent(Settings.ACTION_NOTIFICATION_POLICY_ACCESS_SETTINGS)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)

        fun writeSettingsIntent(context: Context): Intent =
            Intent(
                Settings.ACTION_MANAGE_WRITE_SETTINGS,
                Uri.fromParts("package", context.packageName, null),
            ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    }
}
