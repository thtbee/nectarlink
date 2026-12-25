// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.services.client

object NectarlinkServiceContract {
    const val SERVICE_PACKAGE = "sn.nectarlink.services"
    const val SERVICE_CLASS = "app.nectarlink.services.service.NectarlinkPrivilegedService"
    const val ACTION_BIND = "sn.nectarlink.services.ACTION_BIND"
    const val ACTION_SETTINGS = "sn.nectarlink.services.ACTION_SETTINGS"

    const val API_VERSION = 1
    const val MIN_SUPPORTED_API_VERSION = 1

    /** Package prefix reserved for NectarLink app variants; never eligible for remote uninstall. */
    const val OWN_PACKAGE_PREFIX = "app.nectarlink"

    /** Only activity that may be launched from the background on behalf of NectarLink. */
    const val ALLOWED_BACKGROUND_ACTIVITY = "app.nectarlink.android.service.PcStartActivity"

    const val MIN_DISPLAY_DIMENSION = 16
    const val MAX_DISPLAY_DIMENSION = 4096
    const val MIN_DISPLAY_DPI = 72
    const val MAX_DISPLAY_DPI = 1000
    const val MIN_BRIGHTNESS = 0
    const val MAX_BRIGHTNESS = 255
    const val MAX_PROTOCOL_LINE_CHARS = 256 * 1024

    val ALLOWED_DISPLAY_CODECS: Set<String> = setOf("h264", "h265", "av1")
    val ALLOWED_POINTER_EDGES: Set<String> = setOf("left", "right")

    private val PACKAGE_NAME_REGEX = Regex("[A-Za-z][A-Za-z0-9_]*(\\.[A-Za-z][A-Za-z0-9_]*)+")

    private const val BRIGHTNESS_PREFIX = "settings put system screen_brightness "
    private const val UNINSTALL_PREFIX = "pm uninstall "
    private const val AM_START_PREFIX = "am start -n "
    private val FIXED_SHELL_COMMANDS: Set<String> = setOf(
        "cmd statusbar expand-notifications",
        "svc wifi enable",
        "svc wifi disable",
        "svc bluetooth enable",
        "svc bluetooth disable",
        "hotspot on",
        "hotspot off",
        "cmd wifi start-softap",
        "cmd wifi stop-softap",
    )

    fun isSupportedApiVersion(version: Int): Boolean =
        version in MIN_SUPPORTED_API_VERSION..API_VERSION

    fun isValidPackageName(pkg: String): Boolean = PACKAGE_NAME_REGEX.matches(pkg)

    fun isNectarlinkPackage(pkg: String): Boolean =
        pkg == OWN_PACKAGE_PREFIX || pkg.startsWith("$OWN_PACKAGE_PREFIX.")

    fun isAllowedUninstallPackage(pkg: String, extraForbiddenPackage: String? = null): Boolean {
        if (!isValidPackageName(pkg)) return false
        if (isProtectedApp(pkg)) return false
        if (extraForbiddenPackage != null && pkg == extraForbiddenPackage) return false
        return true
    }

    // Standalone code generators need not register an Android account.
    internal val AUTHENTICATOR_PACKAGES = setOf(
        "com.google.android.apps.authenticator2",
        "com.azure.authenticator",
        "com.beemdevelopment.aegis",
        "com.authy.authy",
        "com.duosecurity.duomobile",
        "io.ente.auth",
    )

    /** What a PC may ask the Elevated helper to do to one of the phone's apps (`mirror.apps.manage`, #762). */
    const val APP_INFO = "info"
    const val APP_FORCE_STOP = "force_stop"
    const val APP_CLEAR_DATA = "clear_data"
    const val APP_OFF = "off"
    const val APP_ON = "on"
    /** Removes the app for the phone's user, data and all; a preinstalled one stays on the phone to restore. */
    const val APP_REMOVE = "remove"
    /** Uninstalls the app for the phone's user and keeps its data, for when it's installed again. */
    const val APP_REMOVE_KEEP_DATA = "remove_keep_data"
    /** Puts back a preinstalled app removed for the phone's user. */
    const val APP_RESTORE = "restore"
    val APP_ACTIONS: Set<String> = setOf(
        APP_INFO, APP_FORCE_STOP, APP_CLEAR_DATA, APP_OFF, APP_ON, APP_REMOVE, APP_REMOVE_KEEP_DATA, APP_RESTORE,
    )

    /**
     * Whether [action] may act on a protected app ([isProtectedApp]): opening
     * App info changes nothing, and restoring only puts back what Android
     * shipped.
     */
    fun appActionAllowsProtected(action: String, pkg: String): Boolean =
        (action == APP_INFO || action == APP_RESTORE) && pkg !in AUTHENTICATOR_PACKAGES

    /**
     * Apps a PC may never stop, clear or turn off (#762): Android's own core,
     * whatever NectarLink and Elevated run on (the shell is what the helper
     * runs as), and the installer a PC's .apk goes through. The phone adds the
     * ones it reads when asked: its home screen, keyboard, texts and phone apps.
     */
    val PROTECTED_APP_PACKAGES: Set<String> = setOf(
        "android",
        "com.android.systemui",
        "com.android.settings",
        "com.android.shell",
        "com.android.phone",
        "com.android.providers.settings",
        "com.android.permissioncontroller",
        "com.google.android.permissioncontroller",
        "com.android.webview",
        "com.google.android.webview",
        "com.android.packageinstaller",
        "com.google.android.packageinstaller",
    )

    /** Whether [action] needs the phone's Manage apps from this PC switch: all but App info and Force stop, which lose nothing. */
    fun appActionNeedsSwitch(action: String): Boolean = action != APP_INFO && action != APP_FORCE_STOP

    /** Whether the phone refuses to stop, clear, turn off or remove [pkg]. */
    fun isProtectedApp(pkg: String, extraProtected: Set<String> = emptySet()): Boolean =
        isNectarlinkPackage(pkg) ||
            // Play has no add-on, but its uninstall dialog must still protect the vendor namespace.
            (if (app.nectarlink.android.BuildConfig.PLAY) pkg.startsWith("sn.nectarlink.")
             else pkg == SERVICE_PACKAGE || pkg.startsWith("$SERVICE_PACKAGE.")) ||
            pkg in PROTECTED_APP_PACKAGES ||
            pkg in AUTHENTICATOR_PACKAGES ||
            pkg in extraProtected

    /**
     * The command for [action] on [pkg], the main user's app, as arguments
     * (never one shell line), or null when it may not run: not a package, an
     * action this version doesn't know, or a protected app ([isProtectedApp];
     * only [appActionAllowsProtected] makes exceptions).
     */
    fun appManageCommand(action: String, pkg: String, extraProtected: Set<String> = emptySet()): List<String>? {
        if (!isValidPackageName(pkg)) return null
        if (!appActionAllowsProtected(action, pkg) && isProtectedApp(pkg, extraProtected)) return null
        return when (action) {
            APP_INFO -> listOf(
                "am", "start", "--user", "0",
                "-a", "android.settings.APPLICATION_DETAILS_SETTINGS",
                "-d", "package:$pkg",
            )
            APP_FORCE_STOP -> listOf("am", "force-stop", "--user", "0", pkg)
            APP_CLEAR_DATA -> listOf("pm", "clear", "--user", "0", pkg)
            APP_OFF -> listOf("pm", "disable-user", "--user", "0", pkg)
            APP_ON -> listOf("pm", "enable", "--user", "0", pkg)
            APP_REMOVE -> listOf("pm", "uninstall", "--user", "0", pkg)
            APP_REMOVE_KEEP_DATA -> listOf("pm", "uninstall", "-k", "--user", "0", pkg)
            APP_RESTORE -> listOf("cmd", "package", "install-existing", "--user", "0", pkg)
            else -> null
        }
    }

    /**
     * Whether the [appManageCommand] for [action] worked, from its exit code
     * and what it printed: `pm` says so in words, and on some Androids exits
     * 0 even when it didn't.
     */
    fun appManageSucceeded(action: String, exitCode: Int, output: String): Boolean {
        val lines = output.lines().map { it.trim() }
        val failed = output.contains("Exception occurred") ||
            lines.any { line -> APP_MANAGE_FAILURES.any { line.startsWith(it) } }
        if (exitCode != 0 || failed) return false
        return when (action) {
            APP_INFO, APP_FORCE_STOP -> true
            APP_CLEAR_DATA -> lines.any { it == "Success" }
            APP_OFF -> lines.any { it.endsWith("new state: disabled-user") }
            APP_ON -> lines.any { it.endsWith("new state: enabled") }
            APP_REMOVE, APP_REMOVE_KEEP_DATA -> lines.any { it == "Success" }
            // "Package <pkg> installed for user: 0".
            APP_RESTORE -> lines.any { it.contains(" installed for user") }
            else -> false
        }
    }

    /** How `am` and `pm` start a line that says it didn't work. */
    private val APP_MANAGE_FAILURES = listOf("Error", "Failure", "Failed", "Security exception")

    fun isAllowedProvisionPackage(
        pkg: String,
        allowedClientPackages: Set<String> = emptySet(),
    ): Boolean {
        if (!isValidPackageName(pkg)) return false
        return allowedClientPackages.isEmpty() || pkg in allowedClientPackages
    }

    fun isAllowedBackgroundLaunch(
        pkg: String,
        activityClass: String,
        allowedClientPackages: Set<String> = emptySet(),
    ): Boolean {
        if (!isValidPackageName(pkg)) return false
        if (allowedClientPackages.isNotEmpty() && pkg !in allowedClientPackages) return false
        return activityClass == ALLOWED_BACKGROUND_ACTIVITY
    }

    fun isAllowedBrightness(brightness: Int): Boolean = brightness in MIN_BRIGHTNESS..MAX_BRIGHTNESS

    fun isAllowedDisplayRequest(
        width: Int,
        height: Int,
        dpi: Int,
        bitrate: Int,
        fps: Int,
        codec: String,
    ): Boolean = width in MIN_DISPLAY_DIMENSION..MAX_DISPLAY_DIMENSION &&
        height in MIN_DISPLAY_DIMENSION..MAX_DISPLAY_DIMENSION &&
        dpi in MIN_DISPLAY_DPI..MAX_DISPLAY_DPI &&
        bitrate > 0 &&
        fps > 0 &&
        codec in ALLOWED_DISPLAY_CODECS

    fun isAllowedPointerStart(edge: String, y: Float): Boolean =
        edge in ALLOWED_POINTER_EDGES && y.isFinite()

    fun isAllowedTouch(displayId: Int, action: Int, x: Float, y: Float): Boolean =
        displayId >= -1 && action in TOUCH_DOWN..TOUCH_UP && x.isFinite() && y.isFinite()

    fun isAllowedScroll(displayId: Int, x: Float, y: Float, dx: Float, dy: Float): Boolean =
        displayId >= -1 && x.isFinite() && y.isFinite() && dx.isFinite() && dy.isFinite()

    fun isAllowedKey(displayId: Int, keyCode: Int): Boolean =
        displayId >= -1 && keyCode > 0

    fun isAllowedText(displayId: Int, text: String): Boolean =
        displayId >= -1 &&
            text.isNotEmpty() &&
            text.length <= MAX_PROTOCOL_LINE_CHARS &&
            '\r' !in text &&
            '\n' !in text

    fun isAllowedGamepad(
        displayId: Int,
        lx: Int,
        ly: Int,
        rx: Int,
        ry: Int,
        lt: Int,
        rt: Int,
    ): Boolean = displayId >= -1 &&
        lx in -32768..32767 &&
        ly in -32768..32767 &&
        rx in -32768..32767 &&
        ry in -32768..32767 &&
        lt in 0..255 &&
        rt in 0..255

    fun isAllowedShellCommand(
        cmd: String,
        allowedClientPackages: Set<String>,
        extraForbiddenUninstallPackage: String? = null,
    ): Boolean {
        if (cmd in FIXED_SHELL_COMMANDS) return true
        for (pkg in allowedClientPackages) {
            if (!isValidPackageName(pkg)) continue
            if (cmd == "appops set $pkg GET_USAGE_STATS allow") return true
            if (cmd == "cmd package compile -m speed-profile $pkg") return true
            if (cmd == "$AM_START_PREFIX$pkg/$ALLOWED_BACKGROUND_ACTIVITY") return true
        }
        if (cmd.startsWith(BRIGHTNESS_PREFIX)) {
            val v = cmd.removePrefix(BRIGHTNESS_PREFIX).toIntOrNull()
            return v != null && isAllowedBrightness(v)
        }
        if (cmd.startsWith(UNINSTALL_PREFIX)) {
            val pkg = cmd.removePrefix(UNINSTALL_PREFIX)
            return isAllowedUninstallPackage(pkg, extraForbiddenUninstallPackage)
        }
        return false
    }

    /**
     * Pinned SHA-256 signing certificate digests accepted for [SERVICE_PACKAGE] when verifying
     * the system service with [android.content.pm.PackageManager.CERT_INPUT_SHA256].
     */
    val TRUSTED_SERVICE_CERT_SHA256: Set<String> = setOf(
        "e055b7e6a622168da36e7b9f730369c8f140e5ba87df1e16f31fd754434eea0d",
        "c7c09a125ca5320b1670e710e798486de08b318127243b2790f3ff13511924f1",
    )

    const val TOUCH_DOWN = 0
    const val TOUCH_MOVE = 1
    const val TOUCH_UP = 2

    const val PACKET_KIND_CONFIG = 0
    const val PACKET_KIND_FRAME = 1
    const val PACKET_KIND_KEYFRAME = 2
    const val CODEC_ID_H264 = 1
    const val CODEC_ID_H265 = 2
    const val CODEC_ID_AV1 = 3

    const val CAP_INPUT_INJECTION = 1L shl 0
    const val CAP_SCREEN_MIRROR = 1L shl 1
    const val CAP_APP_VIRTUAL_DISPLAY = 1L shl 2
    const val CAP_DEVICE_AUDIO = 1L shl 3
    const val CAP_CALL_AUDIO = 1L shl 4
    const val CAP_CLIPBOARD_SYNC = 1L shl 5
    const val CAP_DISPLAY_POWER = 1L shl 6
    const val CAP_SYSTEM_TOGGLES = 1L shl 7
    const val CAP_UNINSTALL_PACKAGES = 1L shl 8
    const val CAP_POINTER_FLOW = 1L shl 9
    const val CAP_BACKGROUND_LAUNCH = 1L shl 10

    /**
     * Core Elevated capabilities expected from a fully functional system service.
     * Note [CAP_APP_VIRTUAL_DISPLAY] requires Android 11+ (API 30) and [CAP_CALL_AUDIO] depends
     * on telephony audio HAL support on the device.
     */
    const val CORE_ELEVATED_CAPABILITIES =
        CAP_INPUT_INJECTION or
            CAP_SCREEN_MIRROR or
            CAP_DEVICE_AUDIO or
            CAP_CLIPBOARD_SYNC or
            CAP_DISPLAY_POWER or
            CAP_SYSTEM_TOGGLES or
            CAP_UNINSTALL_PACKAGES or
            CAP_POINTER_FLOW or
            CAP_BACKGROUND_LAUNCH

    fun requiredElevatedCapabilities(sdkInt: Int): Long =
        if (sdkInt == 0 || sdkInt >= 30) {
            CORE_ELEVATED_CAPABILITIES or CAP_APP_VIRTUAL_DISPLAY
        } else {
            CORE_ELEVATED_CAPABILITIES
        }

    fun hasAllRequiredCapabilities(capabilities: Long, sdkInt: Int): Boolean {
        val required = requiredElevatedCapabilities(sdkInt)
        return (capabilities and required) == required
    }
}
