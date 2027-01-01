// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.os.SystemClock
import android.view.InputDevice
import android.view.InputEvent
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.MotionEvent
import app.nectarlink.android.mirror.GuardedScreens
import java.io.File
import java.lang.reflect.Method
import java.net.ServerSocket
import java.net.Socket
import kotlin.concurrent.thread

/**
 * Compiles NectarLink ahead of time from its startup profile, as Android does
 * on its own only during idle maintenance. Asked once per version by
 * [Elevated]; allowed by name in the helper.
 */
internal const val COMPILE_APP_COMMAND = "cmd package compile -m speed-profile ${app.nectarlink.android.BuildConfig.APPLICATION_ID}"

/**
 * Elevated input: runs as the shell user (started through the phone's own
 * wireless debugging with `app_process`, like scrcpy's server) and injects
 * real touch, scroll and key events for the app. It listens on loopback
 * (apps may not connect to the shell's Unix sockets) and serves only the app:
 * each connection starts with both sides showing they know the random token
 * the helper was started with ([HelperProof], [HelperDoor]). One started over
 * USB ends when the app's connection does; one started with [STAY] waits for
 * the app to come back, and ends when it's told to ([QUIT]), after an hour
 * without the app, or minutes when it never came ([AppAbsence]), or once
 * NectarLink's APK is gone.
 *
 * Lines from the app, positions in pixels:
 *   D x y / M x y / U x y   finger down, moved, up
 *   S x y dx dy             wheel, in notches
 *   SF x y dx dy w h density the same as a finger that follows it ([WheelFinger])
 *   PG x y w h density 1/-1 a page down or up, as one finger's swipe ([PageSwipe])
 *   K keycode               a key, pressed and released
 *   T text                  typed text (what the keyboard map can type)
 *   C command...            a shell command of a fixed set (see `allowed`)
 *   P 0 / P 1               physical screen power off (0) or normal (1)
 * Any of these after `@display ` goes to that display (an app window's).
 *
 * A connection whose first line is
 *   V width height dpi bitrate fps package [codec [userId [how...]]]
 * is an app window instead: the helper makes it a display of its own, runs
 * the app there and streams the display's video back on that connection
 * (see [AppDisplay]; how: [CONTINUE], [UNLESS_IN_FRONT]); a `K` line asks for a keyframe; closing the
 * connection closes the window.
 *
 * A first line of `A` streams the phone's sound instead, `CALL` carries the
 * call in progress both ways, `CALLCHECK` says whether this phone lets it
 * (see [CallAudio]), `APPS` lists launchable apps in secondary user profiles
 * (cloned/twin/work users), `MANAGE action package` does one thing a PC
 * asked to one of the main user's apps and answers how it went (see
 * [manageAnswer], #762), and `ALLAPPS` lists every app of the main user (see
 * [allAppLine]).
 */
object InputServer {
    private const val POWER_MODE_OFF = 0
    private const val POWER_MODE_NORMAL = 2
    private const val STREAM_MUSIC = 3
    private const val VOLUME_POLL_MS = 30L
    private const val VOLUME_SETTLE_MS = 600L
    private const val MAX_VOLUME_PRESSES = 200
    /**
     * The longest line the app sends: a PC's clip of 512 KiB (`CLIP_MAX_BYTES`), text and
     * HTML together, in base64, with some room for the words around it.
     */
    internal const val MAX_LINE_CHARS = 720 * 1024
    internal const val MAX_APP_USER = 100_000
    /** The helper's second argument when it outlives the app's connection ([staysForApp]). */
    internal const val STAY = "stay"
    /** The line on the app's connection that ends the helper, also one that [STAY]s. */
    internal const val QUIT = "QUIT"
    /** Control line `WD 1` / `WD 0`: arms or disarms the app watchdog ([AppWatchdog], #1165). */
    internal const val WATCHDOG = "WD"
    /** Control line `AW <pid>` / `AW 0`: keeps the app's process unfrozen, or no longer ([KeepUnfrozen], #1784). */
    private const val STAY_AWAKE = "AW"

    internal fun stayAwakeLine(pid: Int): String = "$STAY_AWAKE $pid"

    /** The process an `AW` line names, 0 for none. */
    internal fun parseStayAwake(rest: String): Int = rest.trim().toIntOrNull()?.takeIf { it > 0 } ?: 0

    /** Command on a dedicated loopback connection to fetch a pending clipboard image (#1499). */
    internal const val CLIP_IMAGE_CMD = "CLIPIMG"
    /** Control-line prefix when a copied image is ready to fetch (#1499). */
    internal const val CLIP_IMAGE_PREFIX = "CLIPIMG\t"
    /** Control-line prefix when a copied image exceeds [MAX_AUTO_CLIP_IMAGE_BYTES] (#1499). */
    internal const val CLIP_IMAGE_LARGE_PREFIX = "CLIPIMG_LARGE\t"
    /** Maximum raw image size read automatically from the clipboard (20 MiB, #1499). */
    internal const val MAX_AUTO_CLIP_IMAGE_BYTES = app.nectarlink.android.clipboard.AutoClipboardImage.MAX_BYTES
    private const val CONTENT_READ_TIMEOUT_MS = 15_000L
    private const val CONTENT_GETTYPE_TIMEOUT_MS = 3_000L
    private const val MAX_IMAGE_CLIP_PROBES = 4
    private const val CONTENT_STDERR_MAX_CHARS = 2 * 1024
    private const val PENDING_CLIP_IMAGE_TTL_MS = 30_000L
    /**
     * Picking the phone up lights its screen while it's dark for the PC
     * (#1424): never in the [play] build, where the phone's input devices
     * aren't opened, listed or read at all, as Play Protect takes reading
     * them for a keylogger; [read] lists them otherwise. Inline, so the Play
     * build's code has no trace of it (android/scripts/check-store-build.py).
     */
    internal inline fun <T> pickupDevicesFor(play: Boolean, read: () -> List<T>): List<T> = if (play) emptyList() else read()

    /**
     * `VW <line>`: [line] comes from a phone or tablet that sees this screen (#1775). It isn't
     * played on Android's [GuardedScreens], and meanwhile the helper tells the app of fingers on
     * the phone's own glass, which the viewer's touches aren't.
     */
    internal const val VIEWER = "VW"
    /** On a `V` line: go on with what the app has open on the phone. */
    internal const val CONTINUE = "continue"
    /** On a `V` line: not while the app is in front on the phone. */
    internal const val UNLESS_IN_FRONT = "unless-in-front"
    /** Nobody sees this screen any more. */
    internal const val VIEWER_GONE = "VX"
    /** Told to the app: someone touched the phone itself, at most once a second. Never where. */
    internal const val TOUCHED_HERE = "VT"
    /** Told to the app: the helper reads the phone's touchscreen now, and says [TOUCHED_HERE]. */
    internal const val WATCHING = "VO"
    /** Told to the app where the helper can't: a viewer's touch, key or text is played now. */
    internal const val VIEWER_PLAYS = "VP"
    /** Told to the app: a [VIEWER] line wasn't played. */
    internal const val VIEWER_REFUSED = "VR"
    private const val TOUCHED_EVERY_MS = 1_000L
    private const val FRONT_TASKS = 16
    private val VIEWER_LINES = setOf("D", "M", "U", "MT", "K", "T", "B")

    /** Told to the app: picking the phone up lights its screen, dark for the PC ([PhysicalInput]). */
    internal const val PICKUP = "PICKUP"
    /** Told to the app: the screen, dark for the PC, was picked up (lit) or went to sleep (lights when it wakes). */
    internal const val LIT = "LIT"
    /** Starts an info diagnostic line from the helper to the app's log (#1509). */
    internal const val DIAG = "IL\t"
    private const val MAX_DIAG_CHARS = 400
    /** Control-line prefix for what became of keeping the app unfrozen, a [KeepUnfrozen.State]'s word (#1784). */
    internal const val UNFROZEN = "KU\t"
    /** How often the helper checks whether it should still be there ([endWhenNotNeeded]). */
    private const val NEEDED_CHECK_MS = 30_000L
    /** How long one `MANAGE` command may take before the helper gives up on it. */
    private const val MANAGE_TIMEOUT_MS = 15_000L
    /** How long one grant may take as the helper starts, and all of them together. */
    private const val GRANT_MS = 5_000L
    private const val GRANTS_MS = 10_000L
    /** How long one command of the app's may take; uninstalling a large app takes a while. */
    private const val COMMAND_TIMEOUT_MS = 60_000L
    private const val COMPILE_TIMEOUT_MS = 4 * 60_000L
    /** What the helper reads of a `MANAGE` command's output, at most. */
    private const val MANAGE_OUTPUT_CHARS = 8 * 1024
    /** What the helper reads of `dumpsys package` output when checking for force-stop. */
    private const val WATCHDOG_DUMP_CHARS = 256 * 1024
    /** The answers to a `MANAGE` line: done and checked; refused (no command for it); tried and didn't work. */
    internal const val MANAGE_DONE = "OK"
    internal const val MANAGE_REFUSED = "NO"
    internal const val MANAGE_FAILED = "FAIL"
    // The installed package, so a build with an applicationIdSuffix (".dev")
    // grants itself and gets the attach broadcast, not the release app.
    private const val PKG = app.nectarlink.android.BuildConfig.APPLICATION_ID

    private val windows = java.util.Collections.synchronizedSet(LinkedHashSet<AppDisplay>())
    @Volatile private var serverSocket: ServerSocket? = null
    /**
     * Started with [STAY] (through Shizuku, #1246): the helper keeps running
     * when the app's connection ends, so an app Android ended and started again
     * finds it where it was. It ends on [QUIT], when Shizuku ends its service, or
     * after an hour without the app ([AppAbsence]).
     */
    @Volatile private var staysForApp = false
    @Volatile private var controlOut: java.io.Writer? = null
    /** The app connected at least once, so it may know this helper and come back to it. */
    @Volatile private var appCame = false
    private val watchdogLock = Any()
    private var watchdogArmed = false
    private val watchdogTracker = AppWatchdog.Tracker()
    private var watchdogThread: Thread? = null
    private var watchdogGeneration = 0L
    private val keepUnfrozen by lazy {
        KeepUnfrozen(
            ShellFreezer,
            HiberMode(
                uid = {
                    runForResult(HiberMode.UID_COMMAND, timeoutMs = HiberMode.COMMAND_MS)
                        ?.let { (_, output) -> HiberMode.parseUid(output, PKG) }
                },
                run = { command -> runForResult(command, timeoutMs = HiberMode.COMMAND_MS)?.second },
                note = HiberMode.NOTE,
            ),
            screenOn = { phoneInteractive?.invoke() },
            now = SystemClock::elapsedRealtime,
            tell = { state ->
                System.err.println("keeping NectarLink unfrozen: ${state.word}")
                tellApp(UNFROZEN + state.word)
            },
            log = ::diag,
        )
    }
    /** The last use of Android's Stop button the watchdog heeded: an older exit never counts twice. */
    @Volatile private var heededStop: String? = null
    @Volatile private var displayTurnedOff = false
    /** How the phone's screen went dark, while it is ([ScreenDark]); it comes back on the same way. */
    @Volatile private var darkWay: ScreenDark.Way? = null
    /** The screen went dark a way that's watched and darkened again ([keepScreenDark]). */
    @Volatile private var heldDark = false
    /**
     * The app asked for the screen dark (`P 0`), and it hasn't been picked up
     * since: picking it up lights it ([watchPickup], #1424). Not for a phone
     * woken dark for app windows alone, which looks asleep as it was.
     */
    @Volatile private var screenOffAsked = false
    /** Reading the phone's touchscreen and keys while it's dark for the PC; under [panelLock]. */
    private var pickupWatch: PhysicalInput.Watch? = null
    /**
     * The phone's own touchscreens and keys ([PhysicalInput]). None in the
     * Play build, whose helper never looks at the phone's input devices
     * ([pickupDevicesFor]).
     */
    private val pickupDevices by lazy {
        pickupDevicesFor(app.nectarlink.android.BuildConfig.PLAY) {
            runCatching { PhysicalInput.devices() }.onFailure { System.err.println("can't list the phone's input devices: $it") }
                .getOrDefault(emptyList())
        }
    }
    /**
     * Whether the helper may read the phone's touchscreen, so the app can say
     * touching the phone lights it. Its keys alone don't make that true.
     */
    private val pickupReadable by lazy {
        pickupDevices.any { it.kind == PhysicalInput.Kind.TOUCHSCREEN && File(it.node).canRead() }
    }
    /**
     * The phone went to sleep while dark for the PC, which then stopped
     * asking for it dark (#1424): input for its windows wakes it lit, as
     * Android would, not dark as a phone woken for windows alone is.
     */
    @Volatile private var wakeLitForWindows = false
    /** That the phone's input can't be read was logged, once. */
    private val pickupUnreadableLogged = java.util.concurrent.atomic.AtomicBoolean()
    /** Turning the screen dark or back on, and keeping it dark, one at a time. */
    private val panelLock = Any()
    /** The thread keeping the screen dark, while there is one; under [panelLock]. */
    private var panelWatch: Thread? = null
    /** Full-screen mirrors of the phone's screen open on the helper: its display keeps drawing for them. */
    private val screenMirrors = java.util.concurrent.atomic.AtomicInteger()
    private val backlight by lazy { Backlight() }
    /**
     * The helper may write the backlight's node ([Backlight.writable]): as
     * root, or as the shell user on a phone that allows it. Elevated starts
     * it as the shell user through root too (#1250), so a rooted phone alone
     * doesn't make it so.
     */
    private val backlightWritable by lazy {
        android.os.Process.myUid() == 0 || runCatching { backlight.writable() }.getOrDefault(false)
    }
    /** The backlight is put back if the helper exits while it's off ([restoreBacklightAtExit]). */
    private val backlightAtExit = java.util.concurrent.atomic.AtomicBoolean()
    /**
     * Whether the backlight read lit just before the screen went dark, null when
     * it couldn't be read: only then does a 0 afterwards mean a dark panel (#1314).
     */
    @Volatile private var backlightLitBefore: Boolean? = null
    private val phoneInteractive by lazy { UserActivity.interactive() }
    /** The phone was asleep and was woken, dark, for app windows (#483): it sleeps again after them. */
    @Volatile private var wokenForWindows = false
    private var lastWokenForWindows = 0L
    private const val WAKE_SETTLE_MS = 2_000L
    /** How long input to a window waits for the phone to wake for it. */
    private const val INPUT_WAKE_WAIT_MS = 500L
    private const val INPUT_WAKE_POLL_MS = 20L
    /** When input last waited for a wake that didn't take. */
    @Volatile private var lastInputWakeMissed = 0L
    /** Use of the phone's own screen, while it's woken for windows (#528). */
    private val phoneScreenActivity by lazy { UserActivity.forDisplay(android.view.Display.DEFAULT_DISPLAY) }
    /** A touch on the phone's own screen, lighting it up if it dimmed (#528). */
    private val phoneScreenTouch by lazy { UserActivity.touchOn(android.view.Display.DEFAULT_DISPLAY) }
    /** When input to each window's display last counted as a touch there ([undimBeforeInput]). */
    private val lastUndim = java.util.concurrent.ConcurrentHashMap<Int, Long>()
    @Volatile private var savedBrightness: Int? = null

    /** The only fixed shell commands the app may run through the helper. */
    private val allowedCommands = setOf(
        "cmd statusbar expand-notifications",
        "svc wifi enable",
        "svc wifi disable",
        "svc bluetooth enable",
        "svc bluetooth disable",
        // Location from the PC (#746): Android 11+, and the setting before that.
        *locationCommands(true).toTypedArray(),
        *locationCommands(false).toTypedArray(),
        // Automatic brightness from the PC (#1447).
        autoBrightnessCommand(true),
        autoBrightnessCommand(false),
        "hotspot on",
        "hotspot off",
    ) + if (app.nectarlink.android.BuildConfig.BANKING_PAUSE) {
        // Pause for banking apps: seeing which app is in front (not in the build without it).
        setOf("appops set $PKG GET_USAGE_STATS allow")
    } else {
        emptySet()
    } + if (app.nectarlink.android.BuildConfig.PLAY) {
        // The Play build's Elevated gives itself the secure settings only when the user turns
        // on what writes them (Wireless debugging back on, Assist on demand, banking pause),
        // and gives them back once nothing needs them; and the camera or microphone always
        // waits for a tap on the phone there.
        setOf(SECURE_SETTINGS_GRANT, SECURE_SETTINGS_REVOKE)
    } else {
        // Start without asking: the camera or microphone a chosen PC asked for.
        setOf(app.nectarlink.android.service.PcAutoStart.OPEN_COMMAND)
    }

    /**
     * The app's notification listener, by its class name (the same in every build), which
     * [listenerReconnectCommands] turns off and on.
     */
    internal const val LISTENER = "app.nectarlink.android.notifications.NotificationListener"

    /**
     * `notification-listener reconnect <user>`: NectarLink's own notification access
     * off and on again for that Android user, as the user does in Android's settings
     * (#1625). Some phones (HyperOS 3) keep the access granted but never connect the
     * listener, and Android counts it as bound: asking it to bind again does nothing.
     */
    private const val LISTENER_RECONNECT_PREFIX = "notification-listener reconnect "

    /** One [listenerReconnectCommand] at a time, so the last word is always "on". */
    private val listenerReconnectLock = Any()

    /** The [LISTENER_RECONNECT_PREFIX] line for Android user [user]. */
    internal fun listenerReconnectCommand(user: Int): String = "$LISTENER_RECONNECT_PREFIX$user"

    /** The Android user a [listenerReconnectCommand] line is for, or null when [cmd] is anything else. */
    internal fun listenerReconnectUser(cmd: String): Int? {
        if (!cmd.startsWith(LISTENER_RECONNECT_PREFIX)) return null
        val user = cmd.removePrefix(LISTENER_RECONNECT_PREFIX)
        return user.takeIf { it.length in 1..9 && it.all { c -> c in '0'..'9' } }?.toIntOrNull()
    }

    /**
     * What [listenerReconnectCommand] runs for Android user [user]: off, then on, both with
     * the user, so a work profile's NectarLink changes its own access and not the
     * personal one's (`cmd notification` takes the user from Android 10).
     */
    internal fun listenerReconnectCommands(user: Int): List<Array<String>> {
        val component = "$PKG/$LISTENER"
        return listOf(
            arrayOf("cmd", "notification", "disallow_listener", component, user.toString()),
            arrayOf("cmd", "notification", "allow_listener", component, user.toString()),
        )
    }

    /** NectarLink granting itself WRITE_SECURE_SETTINGS through the helper (the Play build). */
    internal const val SECURE_SETTINGS_GRANT = "pm grant $PKG android.permission.WRITE_SECURE_SETTINGS"

    /** NectarLink giving WRITE_SECURE_SETTINGS back once nothing it does needs it (the Play build). */
    internal const val SECURE_SETTINGS_REVOKE = "pm revoke $PKG android.permission.WRITE_SECURE_SETTINGS"

    /**
     * Android 15's sensitive-notification access back to Android's own rule, in the
     * Play build: a Play install over a GitHub one keeps what the GitHub build granted.
     * The op by its lowercase name, which the app already reads (`NotificationListener`).
     */
    internal val SENSITIVE_RESET = arrayOf("appops", "set", PKG, "android:receive_sensitive_notifications", "default")

    /**
     * Sharing the screen without Android's own prompt back to Android's rule, in the Play
     * build, which never allows it: its Elevated shares the screen through a display of
     * its own, and anything else asks Android. A Play install over a GitHub one keeps
     * what the GitHub build allowed, so it's reset rather than left out.
     */
    internal val PROJECT_MEDIA_RESET = arrayOf("appops", "set", PKG, "PROJECT_MEDIA", "default")

    /**
     * The commands that turn location on or off, newest Android's first: the
     * location service's own (Android 11+), then the setting it keeps.
     */
    internal fun locationCommands(on: Boolean): List<String> = listOf(
        "cmd location set-location-enabled $on",
        // Settings.Secure.LOCATION_MODE: 3 is on (high accuracy), 0 off.
        "settings put secure location_mode ${if (on) 3 else 0}",
    )

    /** The command that turns automatic brightness on or off. */
    internal fun autoBrightnessCommand(on: Boolean): String =
        "settings put system screen_brightness_mode ${if (on) 1 else 0}"

    /**
     * The command that sets the ring, notification or alarm volume ([stream]) to step
     * [index], for a phone that ignores the app's own request (#1447).
     */
    internal fun volumeCommand(stream: Int, index: Int): String = "media volume --stream $stream --set $index"

    /** [volumeCommand] for `AudioManager`'s STREAM_RING (2), STREAM_ALARM (4) and STREAM_NOTIFICATION (5) only. */
    private val VOLUME_COMMAND = Regex("media volume --stream [245] --set [0-9]{1,3}")

    internal const val BRIGHTNESS_PREFIX = "settings put system screen_brightness "
    // Rotate from the PC (#473): held while mirrored, then put back.
    private const val AUTO_ROTATE_PREFIX = "settings put system accelerometer_rotation "
    private const val ROTATION_PREFIX = "settings put system user_rotation "

    /**
     * Whether the app may run [cmd] through the helper: one of [allowedCommands],
     * a screen brightness, a ring, notification or alarm volume ([volumeCommand]), the screen's
     * rotation, or NectarLink's own notification access off and on ([listenerReconnectCommand]).
     * Apps are uninstalled through [manageAnswer] only, which names the user.
     */
    internal fun isAllowedCommand(cmd: String): Boolean {
        if (cmd in allowedCommands) return true
        if (listenerReconnectUser(cmd) != null) return true
        if (VOLUME_COMMAND.matches(cmd)) return true
        if (cmd.startsWith(BRIGHTNESS_PREFIX)) {
            val v = cmd.removePrefix(BRIGHTNESS_PREFIX).toIntOrNull()
            return v != null && v in 0..255
        }
        if (cmd.startsWith(AUTO_ROTATE_PREFIX)) {
            return cmd.removePrefix(AUTO_ROTATE_PREFIX) in setOf("0", "1")
        }
        if (cmd.startsWith(ROTATION_PREFIX)) {
            return cmd.removePrefix(ROTATION_PREFIX) in setOf("0", "1", "2", "3")
        }
        return false
    }

    /**
     * The answer to [request], `MANAGE <action> <package>` (#762): the command
     * for it (the app checked the PC may ask; the helper checks again that it
     * is one it may run), run through [run], which gives its exit code and
     * output, or null when it didn't finish.
     */
    internal fun manageAnswer(
        request: String,
        play: Boolean = app.nectarlink.android.BuildConfig.PLAY,
        run: (List<String>) -> Pair<Int, String>?,
    ): String {
        // Not in the Play build: a PC doesn't stop, clear or turn off other apps there.
        if (play) return MANAGE_REFUSED
        val parts = request.split(' ')
        if (parts.size != 3 || parts[0] != "MANAGE") return MANAGE_REFUSED
        val action = parts[1]
        val command = app.nectarlink.services.client.NectarlinkServiceContract.appManageCommand(action, parts[2])
            ?: return MANAGE_REFUSED
        val (exitCode, output) = run(command) ?: return MANAGE_FAILED
        return if (app.nectarlink.services.client.NectarlinkServiceContract.appManageSucceeded(action, exitCode, output)) {
            MANAGE_DONE
        } else {
            MANAGE_FAILED
        }
    }

    /** Runs [command] (arguments, no shell) and gives its exit code and output, or null if it didn't end in time. */
    internal fun runForResult(
        command: List<String>,
        maxChars: Int = MANAGE_OUTPUT_CHARS,
        timeoutMs: Long = MANAGE_TIMEOUT_MS,
    ): Pair<Int, String>? = runCatching {
        val proc = ProcessBuilder(command).redirectErrorStream(true).start()
        var output = ""
        val reader = thread(isDaemon = true, name = "manage-output") {
            output = runCatching {
                proc.inputStream.bufferedReader().use { r ->
                    // All of it is read, so the command never waits on a full pipe; the start is kept.
                    val buf = CharArray(1024)
                    val text = StringBuilder()
                    while (true) {
                        val n = r.read(buf)
                        if (n < 0) break
                        if (text.length < maxChars) text.append(buf, 0, minOf(n, maxChars - text.length))
                    }
                    text.toString()
                }
            }.getOrDefault("")
        }
        if (!proc.waitFor(timeoutMs, java.util.concurrent.TimeUnit.MILLISECONDS)) {
            proc.destroy()
            return@runCatching null
        }
        reader.join(1_000)
        proc.exitValue() to output
    }.getOrNull()

    private val smsReadLock = Any()

    private val APP_OP_MODES = setOf("allow", "ignore", "deny", "default", "foreground")

    /**
     * The mode in `appops get` output (`WRITE_SMS: ignore`, or `No operations.`
     * for an op never changed, which is `default`), or null when it isn't one
     * of the modes `appops set` takes.
     */
    internal fun parseAppOpMode(output: String): String? {
        if (output.trim().startsWith("No operations")) return "default"
        val mode = Regex("""^\s*\w+:\s*(\w+)""").find(output)?.groupValues?.get(1)
        return mode?.takeIf { it in APP_OP_MODES }
    }

    /**
     * The commands that mark a conversation's received texts and picture messages
     * (every text in a group is one) read: allow the write, make it, put the app-op back to the mode it had (`previousMode`,
     * from [parseAppOpMode]).
     */
    internal fun smsReadCommands(thread: Long, previousMode: String): List<Array<String>> = listOf(
        arrayOf("appops", "set", "com.android.shell", "WRITE_SMS", "allow"),
        arrayOf(
            "content", "update", "--uri", "content://sms/inbox",
            "--bind", "read:i:1", "--bind", "seen:i:1",
            "--where", "thread_id=$thread AND read=0",
        ),
        arrayOf(
            "content", "update", "--uri", "content://mms/inbox",
            "--bind", "read:i:1", "--bind", "seen:i:1",
            "--where", "thread_id=$thread AND read=0",
        ),
        arrayOf("appops", "set", "com.android.shell", "WRITE_SMS", previousMode),
    )

    /** Texts (`sms`) and picture messages (`mms`) of a conversation, by their numbers in the phone's messages. */
    internal class SmsIds(val sms: List<Long>, val mms: List<Long>) {
        val isEmpty get() = sms.isEmpty() && mms.isEmpty()
    }

    /**
     * The messages a comma-separated list names (`sms:12,mms:7`, from the app, which checked
     * them), or null if anything in it isn't `sms:` or `mms:` and a number.
     */
    internal fun parseSmsIds(csv: String): SmsIds? {
        val sms = mutableListOf<Long>()
        val mms = mutableListOf<Long>()
        for (token in csv.split(',')) {
            val (kind, number) = token.split(':', limit = 2).takeIf { it.size == 2 } ?: return null
            val id = digitsToLong(number)?.takeIf { it > 0 } ?: return null
            when (kind) {
                "sms" -> sms += id
                "mms" -> mms += id
                else -> return null
            }
        }
        return SmsIds(sms, mms)
    }

    private fun digitsToLong(text: String?): Long? =
        text?.takeIf { it.length in 1..18 && it.all { c -> c in '0'..'9' } }?.toLongOrNull()

    /**
     * `<seq> <what B takes>`: the number of a clipboard write the app waits on, and the rest as
     * `B` reads it. Null when it's anything else.
     */
    internal fun parseClipboardWrite(rest: String): Pair<Long, String>? {
        val (seq, clip) = rest.split(' ', limit = 2).takeIf { it.size == 2 && it[1].isNotEmpty() } ?: return null
        return (digitsToLong(seq) ?: return null) to clip
    }

    /**
     * `<seq> <command>`: a command the app waits on (`CW`, turning Elevated off), or null
     * when it's anything else. The helper runs it only when it's one of [GiveBack.allowed].
     */
    internal fun parseAckedCommand(rest: String): Pair<Long, String>? {
        val (seq, cmd) = rest.split(' ', limit = 2).takeIf { it.size == 2 && it[1].isNotEmpty() } ?: return null
        return (digitsToLong(seq) ?: return null) to cmd
    }

    /** Whether the helper runs [cmd] for `CW`: only what turning Elevated off gives back. */
    internal fun isGiveBackCommand(cmd: String): Boolean = cmd in giveBackCommands

    private val giveBackCommands by lazy { GiveBack.allowed(PKG) }

    /** `<seq>`: the number of a clipboard read the app waits on, or null when it's anything else. */
    internal fun parseClipboardRead(rest: String): Long? = digitsToLong(rest.trim())

    /** Formats the helper's `CR` reply to `BR <seq>` (#1315). */
    internal fun formatClipboardReadReply(
        seq: Long,
        text: String?,
        html: String?,
        sensitive: Boolean,
        own: Boolean,
        timestampMs: Long,
    ): String {
        if (text.isNullOrBlank()) return "CR\t$seq\tempty"
        val encoder = java.util.Base64.getEncoder()
        val b64Text = encoder.encodeToString(text.toByteArray(Charsets.UTF_8))
        val b64Html = html?.takeIf(String::isNotBlank)
            ?.let { encoder.encodeToString(it.toByteArray(Charsets.UTF_8)) }
            .orEmpty()
        val safeTs = timestampMs.coerceAtLeast(0L)
        return "CR\t$seq\tclip\t$b64Text\t$b64Html\t${if (sensitive) "1" else "0"}\t${if (own) "1" else "0"}\t$safeTs"
    }

    /** Formats a control line announcing a copied image ready to fetch via `CLIPIMG <seq>` (#1499). */
    internal fun formatClipboardImageNotice(
        imgSeq: Long,
        mime: String,
        size: Long,
        uri: String,
        timestampMs: Long,
    ): String {
        val cleanMime = mime.trim().lowercase().replace('\t', ' ').replace('\n', ' ').replace('\r', ' ')
        val b64Uri = java.util.Base64.getEncoder().encodeToString(uri.toByteArray(Charsets.UTF_8))
        return "$CLIP_IMAGE_PREFIX$imgSeq\t$cleanMime\t$size\t$b64Uri\t${timestampMs.coerceAtLeast(0L)}"
    }

    /** Formats a control line announcing a copied image skipped for exceeding [MAX_AUTO_CLIP_IMAGE_BYTES] (#1499). */
    internal fun formatClipboardImageTooLarge(uri: String, timestampMs: Long): String {
        val b64Uri = java.util.Base64.getEncoder().encodeToString(uri.toByteArray(Charsets.UTF_8))
        return "$CLIP_IMAGE_LARGE_PREFIX$b64Uri\t${timestampMs.coerceAtLeast(0L)}"
    }

    /**
     * Whether a clipboard URI may be passed to `content read` / `content gettype` as the shell.
     * Rejects non-content schemes, blocked system providers, NectarLink's own FileProvider,
     * leading dashes, and control characters.
     */
    internal fun isSafeShellContentUri(
        uriString: String?,
        scheme: String?,
        authority: String?,
        appPackage: String = PKG,
    ): Boolean {
        if (uriString.isNullOrBlank()) return false
        if (uriString.startsWith("-")) return false
        if (uriString.any { it.code < 0x20 || it.code == 0x7F }) return false
        if (!app.nectarlink.android.files.OutgoingFiles.isAllowedShareUri(scheme, authority, appPackage)) return false
        val cleanAuth = app.nectarlink.android.files.OutgoingFiles.stripAuthorityUserInfo(authority) ?: return false
        if (cleanAuth == "${appPackage.lowercase()}.files") return false
        return true
    }

    /** Parses the MIME type printed by `content gettype --uri <uri>` (`Result: image/png`). */
    internal fun parseContentGetType(output: String): String? {
        val match = Regex("""(?m)^\s*Result:\s*(\S+)""").find(output) ?: return null
        val mime = match.groupValues[1].trim()
        if (mime.isEmpty() || mime.equals("null", ignoreCase = true)) return null
        return mime.lowercase()
    }

    /**
     * Decides whether a clipboard URI item is an image clip and returns its image MIME type
     * (or null when it isn't an image). Avoids calling [queryMime] when [descMimeTypes] already
     * proves a specific image or non-image type.
     */
    internal fun resolveImageClipMime(
        descMimeTypes: List<String>,
        queryMime: () -> String?,
    ): String? {
        val normalized = descMimeTypes.map { it.trim().lowercase() }.filter { it.isNotEmpty() }
        val descImage = normalized.firstOrNull { it.startsWith("image/") }
        if (descImage != null) {
            if (descImage != "image/*") return descImage
            val probed = queryMime()?.trim()?.lowercase()?.takeIf { it.isNotEmpty() }
            return when {
                probed == null -> "image/*"
                probed.startsWith("image/") -> probed
                else -> null
            }
        }
        val canProbe = normalized.isEmpty() || normalized.all {
            it == "*/*" || it == "application/octet-stream" || it == "text/uri-list"
        }
        if (!canProbe) return null
        val probed = queryMime()?.trim()?.lowercase()?.takeIf { it.isNotEmpty() } ?: return null
        return probed.takeIf { it.startsWith("image/") }
    }

    /** Bounded stream read result for `content read`. */
    internal sealed interface ReadBytesResult {
        class Ok(val bytes: ByteArray) : ReadBytesResult
        data object TooLarge : ReadBytesResult
        data object Empty : ReadBytesResult
    }

    /**
     * Reads [input] up to [maxBytes], returning [ReadBytesResult.TooLarge] as soon as one byte
     * past [maxBytes] arrives (so callers can stop reading immediately without buffering huge files).
     */
    internal fun readStreamCapped(input: java.io.InputStream, maxBytes: Long): ReadBytesResult {
        if (maxBytes <= 0L) return ReadBytesResult.TooLarge
        val out = java.io.ByteArrayOutputStream()
        val buf = ByteArray(64 * 1024)
        var total = 0L
        while (true) {
            val remainingPlusOne = (maxBytes - total + 1L).coerceAtMost(buf.size.toLong()).toInt()
            val n = input.read(buf, 0, remainingPlusOne)
            if (n < 0) break
            if (n == 0) continue
            total += n
            if (total > maxBytes) return ReadBytesResult.TooLarge
            out.write(buf, 0, n)
        }
        return if (out.size() == 0) ReadBytesResult.Empty else ReadBytesResult.Ok(out.toByteArray())
    }

    /**
     * Whether a clipboard write took, from what reads back after it: [readBack] null when the
     * clipboard can't be read (the write was taken then, as setPrimaryClip didn't refuse it),
     * empty when what's there has no text. A phone can take the write and drop it without a word.
     */
    internal fun clipboardTook(written: String, readBack: String?): Boolean =
        readBack == null || readBack.replace("\r\n", "\n") == written.replace("\r\n", "\n")

    internal class SmsUnreadRequest(val seq: Long, val mms: Boolean, val id: Long)

    /** `<seq> sms|mms <id>`, or null when it's anything else. */
    internal fun parseSmsUnreadRequest(rest: String): SmsUnreadRequest? {
        val (seq, kind, id) = rest.trim().split(' ').takeIf { it.size == 3 } ?: return null
        return SmsUnreadRequest(
            digitsToLong(seq) ?: return null,
            when (kind) {
                "sms" -> false
                "mms" -> true
                else -> return null
            },
            digitsToLong(id)?.takeIf { it > 0 } ?: return null,
        )
    }

    /** What one deletion removes from a conversation. */
    internal sealed interface SmsDeleteTarget {
        /**
         * The whole conversation, but only what is dated up to [before] (ms), the newest message
         * the PC showed: a text that came since, which nobody saw, stays.
         */
        class Upto(val before: Long) : SmsDeleteTarget

        /** Only these messages of it. */
        class Only(val ids: SmsIds) : SmsDeleteTarget
    }

    internal class SmsDeleteRequest(val seq: Long, val thread: Long, val target: SmsDeleteTarget)

    /**
     * `<seq> <thread> @<ms>` (a whole conversation, only what is dated up to then: the newest the
     * PC showed) or `<seq> <thread> <sms:1,mms:2>` (some of its messages), or null when it's
     * anything else. A conversation without its date, or a list that doesn't parse, is nothing:
     * there is no unbounded delete.
     */
    internal fun parseSmsDeleteRequest(rest: String): SmsDeleteRequest? {
        val parts = rest.trim().split(' ')
        if (parts.size != 3) return null
        val seq = digitsToLong(parts[0]) ?: return null
        val thread = digitsToLong(parts[1])?.takeIf { it > 0 } ?: return null
        val last = parts[2]
        if (last.startsWith("@")) {
            val before = digitsToLong(last.substring(1))?.takeIf { it > 0 } ?: return null
            return SmsDeleteRequest(seq, thread, SmsDeleteTarget.Upto(before))
        }
        val ids = parseSmsIds(last)?.takeIf { !it.isEmpty } ?: return null
        return SmsDeleteRequest(seq, thread, SmsDeleteTarget.Only(ids))
    }

    /**
     * The commands that mark one received message unread: the same allow, change and put back as
     * [smsReadCommands], on a text (`content://sms/<id>`) or a picture message (`content://mms/<id>`).
     */
    internal fun smsUnreadCommands(mms: Boolean, id: Long, previousMode: String): List<Array<String>> = listOf(
        arrayOf("appops", "set", "com.android.shell", "WRITE_SMS", "allow"),
        arrayOf(
            "content", "update", "--uri", "content://${if (mms) "mms" else "sms"}/$id",
            "--bind", "read:i:0",
        ),
        arrayOf("appops", "set", "com.android.shell", "WRITE_SMS", previousMode),
    )

    /** What reads back whether a message is still unread (see [parseReadFlag]). */
    internal fun smsUnreadCheck(mms: Boolean, id: Long): Array<String> =
        arrayOf("content", "query", "--uri", "content://${if (mms) "mms" else "sms"}/$id", "--projection", "read")

    /** The `read` column in `content query` output (`Row: 0 read=0`), or null when it isn't there. */
    internal fun parseReadFlag(output: String): Int? =
        Regex("""\bread=(\d+)""").find(output)?.groupValues?.get(1)?.toIntOrNull()

    /**
     * The latest date a whole-conversation deletion takes in [store], from [before] (ms). The
     * phone's conversation list keeps its date to the second, rounded down, while a text keeps
     * its own milliseconds, so the newest text the PC showed is usually a little later than the
     * date it was given: the bound is the end of that second. Picture messages are dated in
     * seconds.
     */
    internal fun smsDateBound(store: String, before: Long): Long =
        if (store == "mms") before / 1000 else before / 1000 * 1000 + 999

    /**
     * The selection of a deletion in a store: the messages [ids] of a conversation, or the whole
     * conversation up to the date it was given (see [smsDateBound]). The thread's number scopes
     * both, and there is no selection without a bound.
     */
    private fun smsDeleteWhere(store: String, thread: Long, target: SmsDeleteTarget, ids: List<Long>): String =
        when (target) {
            is SmsDeleteTarget.Only -> "thread_id=$thread AND _id IN (${ids.joinToString(",")})"
            is SmsDeleteTarget.Upto -> "thread_id=$thread AND date<=${smsDateBound(store, target.before)}"
        }

    /** The stores a deletion touches, with the numbers it names in each (none for a whole conversation). */
    private fun smsDeleteStores(target: SmsDeleteTarget): List<Pair<String, List<Long>>> = when (target) {
        is SmsDeleteTarget.Upto -> listOf("sms" to emptyList(), "mms" to emptyList())
        is SmsDeleteTarget.Only -> listOf("sms" to target.ids.sms, "mms" to target.ids.mms).filter { it.second.isNotEmpty() }
    }

    /**
     * The commands that delete a conversation, or only some of its messages: the same allow,
     * change and put back as [smsReadCommands]. Texts and picture messages are two stores.
     */
    internal fun smsDeleteCommands(thread: Long, target: SmsDeleteTarget, previousMode: String): List<Array<String>> =
        listOf(arrayOf("appops", "set", "com.android.shell", "WRITE_SMS", "allow")) +
            smsDeleteStores(target).map { (store, ids) ->
                arrayOf("content", "delete", "--uri", "content://$store", "--where", smsDeleteWhere(store, thread, target, ids))
            } +
            listOf(arrayOf("appops", "set", "com.android.shell", "WRITE_SMS", previousMode))

    /** What lists the messages a deletion should have removed (see [parseRowCount]), per store. */
    internal fun smsDeleteChecks(thread: Long, target: SmsDeleteTarget): List<Array<String>> =
        smsDeleteStores(target).map { (store, ids) ->
            arrayOf(
                "content", "query", "--uri", "content://$store", "--projection", "_id",
                "--where", smsDeleteWhere(store, thread, target, ids),
            )
        }

    /** How many rows `content query` printed, or null when its output isn't a result at all. */
    internal fun parseRowCount(output: String): Int? {
        val rows = output.lineSequence().count { it.startsWith("Row:") }
        return if (rows > 0 || output.trim().startsWith("No result found")) rows else null
    }

    @JvmStatic
    fun main(args: Array<String>) {
        // The app that starts the helper (over adb, USB or Shizuku) passes the
        // token it will present; nothing else may connect.
        val token = args.getOrNull(0)?.takeIf { it.length in 32..64 && it.all { c -> c in '0'..'9' || c in 'a'..'f' } }
            ?: return fail("usage: InputServer <token> [$STAY]")
        staysForApp = args.getOrNull(1) == STAY
        endWhenNotNeeded()
        // Before anything is put back below: what one of them left dark is lit again there.
        runCatching { LeftoverHelpers.end(ownApkFile()) }.onFailure { System.err.println("can't look for leftover helpers: $it") }
        grantAppOps()
        // A helper killed with the backlight off (#1314) left the screen black.
        if (backlightWritable && runCatching { backlight.restoreLeftover() }.getOrDefault(false)) {
            System.err.println("put back the backlight an earlier helper left off")
        }
        // Or with the panel off, or the brightness at 0 (#1424).
        runCatching { restoreDarkLeftover() }.onFailure { System.err.println("can't light what an earlier helper left dark: $it") }
        // A helper that stopped while the PC's mouse was here left the
        // pointer's acceleration off.
        PointerFlow.restoreAcceleration()
        startClipboardWatcher()
        // No window is open yet: an association left by a helper that was killed goes.
        Thread { VirtualDevice.forget() }.start()
        val injector = runCatching { Injector() }.getOrElse { return fail("can't inject input: $it") }
        val server = runCatching { Loopback.listen(backlog = 8) }.getOrElse { return fail("${RootShell.CANT_LISTEN}: $it") }
        serverSocket = server
        println("ready ${server.localPort}")
        System.out.flush()
        HelperDoor(server, token) { client, reader, first -> serve(client, reader, first, injector) }.run()
    }

    /**
     * Android 15's sensitive-notification access, which the Play build never grants:
     * null there, so its code carries no trace of it (android/scripts/check-store-build.py).
     */
    private fun sensitiveGrant(): Array<String>? =
        if (app.nectarlink.android.BuildConfig.PLAY) null else arrayOf("appops", "set", PKG, "RECEIVE_SENSITIVE_NOTIFICATIONS", "allow")

    /** The grants [grantAppOps] runs, for the [play] build or not, on Android [sdk]. */
    internal fun startGrants(play: Boolean, sdk: Int): List<Array<String>> = buildList {
        if (!play) add(arrayOf("pm", "grant", PKG, "android.permission.WRITE_SECURE_SETTINGS"))
        if (sdk >= android.os.Build.VERSION_CODES.S) {
            add(arrayOf("appops", "set", PKG, "MANAGE_ONGOING_CALLS", "allow"))
        }
        if (sdk >= android.os.Build.VERSION_CODES.VANILLA_ICE_CREAM) {
            if (play) add(SENSITIVE_RESET) else sensitiveGrant()?.let { add(it) }
        }
        add(arrayOf("cmd", "notification", "allow_dnd", PKG))
        add(arrayOf("appops", "set", PKG, "WRITE_SETTINGS", "allow"))
        add(arrayOf("appops", "set", PKG, "READ_CLIPBOARD_IN_BACKGROUND", "allow"))
        add(if (play) PROJECT_MEDIA_RESET else arrayOf("appops", "set", PKG, "PROJECT_MEDIA", "allow"))
    }

    /**
     * What the helper grants NectarLink as it starts. The Play build leaves out
     * what Play would read as working around Android's own protections: the
     * sensitive-notification access Android 15 keeps for itself (one-time codes
     * in texts still reach PCs through Messages), which it sets back to Android's
     * rule instead ([SENSITIVE_RESET]), sharing the screen without Android's
     * prompt, also set back ([PROJECT_MEDIA_RESET]), and WRITE_SECURE_SETTINGS, which the app
     * grants itself only for what the user turned on that needs it
     * (`Elevated.grants`, `Elevated.grantSecureSettings`).
     */
    private fun grantAppOps() {
        // The app waits for "ready", which comes after these: one that hangs doesn't hold it up for long.
        val until = SystemClock.uptimeMillis() + GRANTS_MS
        fun runGrant(cmd: Array<String>): String? {
            val left = (until - SystemClock.uptimeMillis()).coerceAtMost(GRANT_MS)
            if (left <= 0) return null
            val (_, output) = runForResult(cmd.asList(), timeoutMs = left) ?: return null.also {
                System.err.println("a grant took too long: ${cmd.joinToString(" ")}")
            }
            return output
        }
        startGrants(app.nectarlink.android.BuildConfig.PLAY, android.os.Build.VERSION.SDK_INT).forEach { runGrant(it) }
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.VANILLA_ICE_CREAM) {
            val enabled = runGrant(arrayOf("settings", "get", "secure", "enabled_notification_listeners"))
            if (enabled?.contains("$PKG/") == true) {
                runGrant(arrayOf("cmd", "notification", "allow_listener", "$PKG/$LISTENER"))
            }
        }
    }

    @Volatile private var clipListenerProxy: Any? = null

    /** The clipboard service and its listener calls, once the watcher found them. */
    @Volatile private var clipWatch: Triple<Any, Method, Method?>? = null
    @Volatile private var clipWatching = false
    private val clipWatchLock = Any()

    /**
     * Starts or stops passing the phone's copies to the app (#655): only
     * while some device takes them by itself. Stopping unregisters the
     * listener, so the helper reads nothing from the clipboard.
     */
    private fun watchClipboard(on: Boolean) = synchronized(clipWatchLock) {
        if (on == clipWatching) return@synchronized
        val (clipboard, add, remove) = clipWatch ?: return@synchronized
        val proxy = clipListenerProxy ?: return@synchronized
        val method = if (on) add else remove ?: return@synchronized
        runCatching { method.invoke(clipboard, *buildClipboardArgs(method.parameterTypes, proxy, null)) }
            .onSuccess {
                clipWatching = on
                if (!on) clearPendingClipImage()
            }
            .onFailure { System.err.println("can't ${if (on) "start" else "stop"} watching the clipboard: $it") }
    }

    /** The clipboard service and its setPrimaryClip, once the watcher found them. */
    @Volatile private var clipManager: Any? = null
    @Volatile private var clipService: Pair<Any, Method>? = null
    @Volatile private var clipGet: Method? = null

    /** Empties the clipboard if the text (base64) is still what's on it. */
    private fun clearClipboard(rest: String) {
        val (service, set) = clipService ?: return
        val get = clipGet ?: return
        runCatching {
            val text = String(android.util.Base64.decode(rest, android.util.Base64.NO_WRAP), Charsets.UTF_8)
            val clip = get.invoke(service, *buildClipboardArgs(get.parameterTypes, null, null))
                as? android.content.ClipData ?: return
            if (clip.itemCount == 0 || clip.getItemAt(0).text?.toString() != text) return
            val empty = android.content.ClipData.newPlainText("Nectarlink", "")
            set.invoke(service, *buildClipboardArgs(set.parameterTypes, null, empty))
        }.onFailure { System.err.println("can't clear the clipboard: $it") }
    }

    /**
     * Puts a PC's text on the clipboard as the shell, marked to suppress the
     * clipboard overlay: SystemUI (Samsung's copy toast too) honours that
     * only for clips the shell sets, so the copy doesn't pop up on the phone.
     *
     * [deviceId]: the clipboard to set. 0 is the phone's own; an app window's
     * display is on a virtual device with a clipboard of its own, which the
     * app there pastes from (#713). The helper owns that device, so Android
     * lets it set that clipboard.
     *
     * True when the clip is on that clipboard: setPrimaryClip took it, and the phone's own
     * clipboard reads it back (when the shell can read it), as a phone may drop it without a word.
     */
    private fun setClipboard(rest: String, deviceId: Int = 0): Boolean {
        val (service, set) = clipService ?: return false.also { System.err.println("no clipboard to set") }
        return runCatching {
            val parts = rest.split(' ')
            val decode = { b64: String -> String(android.util.Base64.decode(b64, android.util.Base64.NO_WRAP), Charsets.UTF_8) }
            val text = decode(parts[0])
            val html = parts.getOrNull(1)?.takeIf(String::isNotEmpty)?.let(decode)
            val clip = if (html != null) {
                android.content.ClipData.newHtmlText("Nectarlink", text, html)
            } else {
                android.content.ClipData.newPlainText("Nectarlink", text)
            }
            clip.description.extras = android.os.PersistableBundle().apply {
                putBoolean("com.android.systemui.SUPPRESS_CLIPBOARD_OVERLAY", true)
                putBoolean("android.content.extra.IS_REMOTE_DEVICE", true)
                if (parts.getOrNull(2) == "1") putBoolean("android.content.extra.IS_SENSITIVE", true)
            }
            set.invoke(service, *buildClipboardArgs(set.parameterTypes, null, clip, deviceId))
            // Only the phone's own clipboard reads back here; an app window's has its device.
            val get = clipGet?.takeIf { deviceId == 0 }
            // No clip at all is a clipboard the shell may not read; one that kept something else isn't.
            val readBack = get?.let {
                runCatching {
                    val now = it.invoke(service, *buildClipboardArgs(it.parameterTypes, null, null))
                        as? android.content.ClipData
                    now?.let { c -> if (c.itemCount > 0) c.getItemAt(0).text?.toString().orEmpty() else "" }
                }.getOrNull()
            }
            clipboardTook(text, readBack).also { took ->
                if (!took) System.err.println("the clipboard didn't keep what was set")
            }
        }.onFailure { System.err.println("can't set the clipboard: $it") }.getOrDefault(false)
    }

    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi")
    private fun startClipboardWatcher() {
        runCatching {
            val sm = Class.forName("android.os.ServiceManager")
            val binder = sm.getMethod("getService", String::class.java).invoke(null, "clipboard") as? android.os.IBinder ?: return
            val stub = Class.forName("android.content.IClipboard\$Stub")
            val clipboard = stub.getMethod("asInterface", android.os.IBinder::class.java).invoke(null, binder) ?: return
            clipManager = clipboard
            val getMethod = clipboard.javaClass.methods.firstOrNull { it.name == "getPrimaryClip" } ?: return
            clipGet = getMethod
            clipboard.javaClass.methods.firstOrNull { it.name == "setPrimaryClip" }?.let { clipService = clipboard to it }
            val addMethod = clipboard.javaClass.methods.firstOrNull { it.name == "addPrimaryClipChangedListener" } ?: return
            val proxy = clipListener { readAndSendPrimaryClip(clipboard, getMethod) }
            clipListenerProxy = proxy
            val removeMethod = clipboard.javaClass.methods.firstOrNull { it.name == "removePrimaryClipChangedListener" }
            synchronized(clipWatchLock) {
                clipWatch = Triple(clipboard, addMethod, removeMethod)
                addMethod.invoke(clipboard, *buildClipboardArgs(addMethod.parameterTypes, proxy, null))
                clipWatching = true
            }
        }.onFailure {
            System.err.println("clipboard watcher unavailable: $it")
        }
    }

    /** A clipboard listener (an IOnPrimaryClipChangedListener) that runs [changed] on each change. */
    private fun clipListener(changed: () -> Unit): Any {
        val listenerClass = Class.forName("android.content.IOnPrimaryClipChangedListener")
        val listenerBinder = object : android.os.Binder() {
            override fun onTransact(code: Int, data: android.os.Parcel, reply: android.os.Parcel?, flags: Int): Boolean {
                if (code == FIRST_CALL_TRANSACTION) {
                    runCatching { data.enforceInterface("android.content.IOnPrimaryClipChangedListener") }
                    changed()
                    return true
                }
                return super.onTransact(code, data, reply, flags)
            }
        }
        var proxyRef: Any? = null
        val proxy = java.lang.reflect.Proxy.newProxyInstance(
            listenerClass.classLoader,
            arrayOf(listenerClass),
        ) { _, method, args ->
            when (method.name) {
                "asBinder" -> listenerBinder
                "dispatchPrimaryClipChanged" -> {
                    changed()
                    null
                }
                "hashCode" -> System.identityHashCode(listenerBinder)
                "equals" -> args?.getOrNull(0) === proxyRef
                "toString" -> "NectarlinkClipListener"
                else -> null
            }
        }
        proxyRef = proxy
        return proxy
    }

    /** Listeners on app windows' own clipboards, by virtual device ID (#789). */
    private val deviceClipListeners = java.util.concurrent.ConcurrentHashMap<Int, Any>()

    /**
     * Watches the clipboard of virtual device [deviceId], an app window's. An
     * app there copies to that clipboard, not the phone's, so each copy is
     * put on the phone's own clipboard too, and from there it reaches the
     * PC like any copy on the phone (#789).
     */
    internal fun watchDeviceClipboard(deviceId: Int) {
        val (clipboard, add, _) = clipWatch ?: return
        val get = clipGet ?: return
        if (deviceClipListeners.containsKey(deviceId)) return
        runCatching {
            val listener = clipListener { copyFromDevice(clipboard, get, deviceId) }
            add.invoke(clipboard, *buildClipboardArgs(add.parameterTypes, listener, null, deviceId))
            deviceClipListeners[deviceId] = listener
        }.onFailure { System.err.println("can't watch an app window's clipboard: $it") }
    }

    /** Stops watching virtual device [deviceId]'s clipboard, as its last window closes. */
    internal fun unwatchDeviceClipboard(deviceId: Int) {
        val listener = deviceClipListeners.remove(deviceId) ?: return
        val (clipboard, _, remove) = clipWatch ?: return
        remove ?: return
        runCatching { remove.invoke(clipboard, *buildClipboardArgs(remove.parameterTypes, listener, null, deviceId)) }
            .onFailure { System.err.println("can't stop watching an app window's clipboard: $it") }
    }

    /** Puts what was copied on virtual device [deviceId] on the phone's own clipboard. */
    private fun copyFromDevice(clipboard: Any, get: Method, deviceId: Int) {
        clipExecutor.execute {
            runCatching {
                val clip = get.invoke(clipboard, *buildClipboardArgs(get.parameterTypes, null, null, deviceId))
                    as? android.content.ClipData ?: return@runCatching
                val copy = phoneCopyOf(clip)
                if (copy != null) {
                    val (service, set) = clipService ?: return@runCatching
                    set.invoke(service, *buildClipboardArgs(set.parameterTypes, null, copy))
                } else if (clipWatching && !isOwnClip(clip.description)) {
                    // App window copied an image URI: the shell can't re-post another app's
                    // content URI on the phone clipboard, so send it straight to the app (#1499).
                    val out = controlOut ?: return@runCatching
                    sendImageClip(clip, out, clipChanges.incrementAndGet())
                }
            }.onFailure { System.err.println("can't pass on an app window's copy: $it") }
        }
    }

    /**
     * The phone clipboard's copy of [clip], from an app window: its text and
     * HTML only, since the shell may not pass on another app's content links.
     * Null for NectarLink's own paste into the window (#713) or no text.
     */
    private fun phoneCopyOf(clip: android.content.ClipData): android.content.ClipData? {
        val desc = clip.description
        if (desc?.label?.toString() == "Nectarlink" || desc?.extras?.getBoolean("android.content.extra.IS_REMOTE_DEVICE") == true) {
            return null
        }
        val item = (0 until clip.itemCount).map(clip::getItemAt).firstOrNull { !it.text.isNullOrBlank() } ?: return null
        val label = desc?.label ?: ""
        val html = item.htmlText?.takeIf(String::isNotBlank)
        val copy = if (html != null) {
            android.content.ClipData.newHtmlText(label, item.text, html)
        } else {
            android.content.ClipData.newPlainText(label, item.text)
        }
        if (desc?.extras?.getBoolean("android.content.extra.IS_SENSITIVE") == true) {
            copy.description.extras = android.os.PersistableBundle().apply {
                putBoolean("android.content.extra.IS_SENSITIVE", true)
            }
        }
        return copy
    }

    /**
     * Arguments for an IClipboard method, by parameter type. Its int
     * parameters are the user (0) and, from Android 14, the device: [deviceId].
     */
    private fun buildClipboardArgs(
        paramTypes: Array<Class<*>>,
        listener: Any?,
        clipData: android.content.ClipData?,
        deviceId: Int = 0,
    ): Array<Any?> {
        var seenPkg = false
        var ints = 0
        return Array(paramTypes.size) { i ->
            val t = paramTypes[i]
            when {
                t.name == "android.content.IOnPrimaryClipChangedListener" -> listener
                t == android.content.ClipData::class.java -> clipData
                t == String::class.java -> if (!seenPkg) {
                    seenPkg = true
                    "com.android.shell"
                } else {
                    null
                }
                t == Int::class.javaPrimitiveType || t == Int::class.javaObjectType -> if (ints++ == 1) deviceId else 0
                t == Boolean::class.javaPrimitiveType || t == Boolean::class.javaObjectType -> false
                else -> null
            }
        }
    }

    @Volatile private var lastSentClipKey: String? = null
    private val clipExecutor = java.util.concurrent.Executors.newSingleThreadExecutor { r ->
        Thread(r, "nectarlink-clip-watcher").apply { isDaemon = true }
    }
    /** Copied images on their own: one from a slow app takes seconds, and the text copied next goes first. */
    private val clipImageExecutor = java.util.concurrent.Executors.newSingleThreadScheduledExecutor { r ->
        Thread(r, "nectarlink-clip-image").apply { isDaemon = true }
    }
    /** Counts the phone's copies: an image that took long isn't passed on after something copied later. */
    private val clipChanges = java.util.concurrent.atomic.AtomicLong()

    private class PendingClipImage(val seq: Long, val bytes: ByteArray, val createdAtMs: Long)
    private val pendingClipImageLock = Any()
    private var pendingClipImage: PendingClipImage? = null
    private val clipImageSeq = java.util.concurrent.atomic.AtomicLong(0L)

    private fun storePendingClipImage(bytes: ByteArray): Long = synchronized(pendingClipImageLock) {
        val seq = clipImageSeq.incrementAndGet()
        pendingClipImage = PendingClipImage(seq, bytes, SystemClock.uptimeMillis())
        // One the app doesn't fetch isn't kept for longer than it may be fetched.
        clipImageExecutor.schedule(
            { synchronized(pendingClipImageLock) { if (pendingClipImage?.seq == seq) pendingClipImage = null } },
            PENDING_CLIP_IMAGE_TTL_MS,
            java.util.concurrent.TimeUnit.MILLISECONDS,
        )
        seq
    }

    private fun clearPendingClipImage() = synchronized(pendingClipImageLock) {
        pendingClipImage = null
    }

    /** Sends the pending copied image for [reqSeq] as a 4-byte big-endian length + raw bytes (#1499). */
    private fun servePendingClipImage(out: java.io.OutputStream, reqSeq: Long?) {
        val bytes = synchronized(pendingClipImageLock) {
            val current = pendingClipImage
            if (current == null || reqSeq == null || current.seq != reqSeq) {
                null
            } else {
                pendingClipImage = null
                val age = SystemClock.uptimeMillis() - current.createdAtMs
                if (age in 0..PENDING_CLIP_IMAGE_TTL_MS) current.bytes else null
            }
        }
        val dataOut = java.io.DataOutputStream(out)
        if (bytes == null) {
            dataOut.writeInt(0)
            dataOut.flush()
            return
        }
        dataOut.writeInt(bytes.size)
        dataOut.write(bytes)
        dataOut.flush()
    }

    /** Queries the content provider's MIME type via `content gettype --uri <uri>` as shell. */
    private fun queryContentType(uriString: String): String? = runCatching {
        val proc = ProcessBuilder("content", "gettype", "--uri", uriString)
            .redirectErrorStream(true)
            .start()
        var output = ""
        val reader = thread(isDaemon = true, name = "clip-gettype") {
            output = runCatching {
                proc.inputStream.bufferedReader().use { r ->
                    val buf = CharArray(512)
                    val sb = StringBuilder()
                    while (true) {
                        val n = r.read(buf)
                        if (n < 0) break
                        if (sb.length < CONTENT_STDERR_MAX_CHARS) {
                            sb.append(buf, 0, minOf(n, CONTENT_STDERR_MAX_CHARS - sb.length))
                        }
                    }
                    sb.toString()
                }
            }.getOrDefault("")
        }
        if (!proc.waitFor(CONTENT_GETTYPE_TIMEOUT_MS, java.util.concurrent.TimeUnit.MILLISECONDS)) {
            proc.destroyForcibly()
            return@runCatching null
        }
        reader.join(500)
        if (proc.exitValue() != 0) null else parseContentGetType(output)
    }.getOrNull()

    /**
     * Reads [uriString] as the shell user via `content read --uri <uri>`, leveraging the
     * UID 2000 URI read grant that Android's ClipboardService gave on `getPrimaryClip` (#1499).
     */
    private fun readContentUriBytes(uriString: String, maxBytes: Long): ReadBytesResult? = runCatching {
        val proc = ProcessBuilder("content", "read", "--uri", uriString).start()
        var readResult: ReadBytesResult? = null
        val stdoutThread = thread(isDaemon = true, name = "clip-img-read") {
            readResult = runCatching {
                proc.inputStream.use { readStreamCapped(it, maxBytes) }
            }.getOrNull()
            if (readResult === ReadBytesResult.TooLarge) {
                proc.destroyForcibly()
            }
        }
        val stderrThread = thread(isDaemon = true, name = "clip-img-err") {
            runCatching {
                proc.errorStream.use { err ->
                    val sink = ByteArray(1024)
                    while (err.read(sink) >= 0) {
                        // Drain stderr so the child process never blocks on a full pipe.
                    }
                }
            }
        }
        val finished = proc.waitFor(CONTENT_READ_TIMEOUT_MS, java.util.concurrent.TimeUnit.MILLISECONDS)
        if (!finished) {
            proc.destroyForcibly()
            stdoutThread.join(500)
            stderrThread.join(500)
            if (readResult === ReadBytesResult.TooLarge) return@runCatching ReadBytesResult.TooLarge
            System.err.println("copied image read timed out")
            return@runCatching null
        }
        stdoutThread.join(1_000)
        stderrThread.join(500)
        val result = readResult
        if (result === ReadBytesResult.TooLarge) return@runCatching ReadBytesResult.TooLarge
        val exit = proc.exitValue()
        if (exit != 0 || result !is ReadBytesResult.Ok) {
            System.err.println("can't read copied image via content read (exit=$exit)")
            return@runCatching null
        }
        result
    }.getOrNull()

    /** Passes on the image in [clip], the phone's copy number [change], unless something was copied after it. */
    private fun sendImageClip(clip: android.content.ClipData, out: java.io.Writer, change: Long) {
        clipImageExecutor.execute {
            runCatching { handlePrimaryImageClip(clip, out) { clipChanges.get() != change } }
                .onFailure { System.err.println("can't pass on a copied image: $it") }
        }
    }

    private fun handlePrimaryImageClip(clip: android.content.ClipData, out: java.io.Writer, outdated: () -> Boolean) {
        if (outdated()) return
        val desc = clip.description
        if (desc?.extras?.getBoolean("android.content.extra.IS_SENSITIVE") == true) return
        val descMimes = if (desc != null) {
            (0 until desc.mimeTypeCount).mapNotNull { desc.getMimeType(it) }
        } else {
            emptyList()
        }
        val timestampMs = runCatching { desc?.timestamp ?: 0L }.getOrDefault(0L).coerceAtLeast(0L)
        var probes = 0
        for (i in 0 until clip.itemCount) {
            val uri = clip.getItemAt(i).uri ?: continue
            val uriString = uri.toString()
            if (!isSafeShellContentUri(uriString, uri.scheme, uri.authority, PKG)) continue
            // Past the probe cap, stop: a null probe reads as "image/*" when
            // the clip says image/*, which would take a non-image for one.
            var capped = false
            val mime = resolveImageClipMime(descMimes) {
                if (probes >= MAX_IMAGE_CLIP_PROBES) {
                    capped = true
                    return@resolveImageClipMime null
                }
                probes += 1
                queryContentType(uriString)
            }
            if (capped) break
            if (mime == null) continue
            val dedupKey = "img\u0000$uriString\u0000$timestampMs"
            if (dedupKey == lastSentClipKey) return
            val read = readContentUriBytes(uriString, MAX_AUTO_CLIP_IMAGE_BYTES)
            if (outdated()) return
            when (read) {
                ReadBytesResult.TooLarge -> {
                    lastSentClipKey = dedupKey
                    synchronized(out) {
                        out.write(formatClipboardImageTooLarge(uriString, timestampMs) + "\n")
                        out.flush()
                    }
                }
                is ReadBytesResult.Ok -> {
                    lastSentClipKey = dedupKey
                    val seq = storePendingClipImage(read.bytes)
                    val notice = formatClipboardImageNotice(seq, mime, read.bytes.size.toLong(), uriString, timestampMs)
                    synchronized(out) {
                        out.write(notice + "\n")
                        out.flush()
                    }
                }
                ReadBytesResult.Empty, null -> Unit
            }
            return
        }
    }

    private class PrimaryClipSnapshot(
        val text: String,
        val html: String?,
        val sensitive: Boolean,
        val own: Boolean,
        val timestampMs: Long,
    )

    private fun isOwnClip(desc: android.content.ClipDescription?): Boolean {
        val label = desc?.label?.toString()
        val extras = desc?.extras
        return label == "Nectarlink" ||
            label == "host clipboard" ||
            extras?.getBoolean("com.android.systemui.SUPPRESS_CLIPBOARD_OVERLAY") == true ||
            extras?.getBoolean("android.content.extra.IS_REMOTE_DEVICE") == true
    }

    private fun extractPrimaryClip(clip: android.content.ClipData): PrimaryClipSnapshot? {
        val desc = clip.description
        val isOwn = isOwnClip(desc)
        val isSensitive = desc?.extras?.getBoolean("android.content.extra.IS_SENSITIVE") == true
        val timestampMs = runCatching { desc?.timestamp ?: 0L }.getOrDefault(0L).coerceAtLeast(0L)
        for (i in 0 until clip.itemCount) {
            val item = clip.getItemAt(i)
            val cs = item.text ?: continue
            val text = cs.toString().takeIf(String::isNotBlank) ?: continue
            val html = item.htmlText?.takeIf(String::isNotBlank)
                ?: app.nectarlink.android.clipboard.styledHtml(cs)
            return PrimaryClipSnapshot(text, html, isSensitive, isOwn, timestampMs)
        }
        return null
    }

    private fun readClipboardOnce(seq: Long) {
        val out = controlOut ?: return
        clipExecutor.execute {
            val snap = runCatching {
                val clipboard = clipManager ?: return@runCatching null
                val get = clipGet ?: return@runCatching null
                val clip = get.invoke(clipboard, *buildClipboardArgs(get.parameterTypes, null, null))
                    as? android.content.ClipData ?: return@runCatching null
                extractPrimaryClip(clip)
            }.onFailure { System.err.println("can't read the clipboard: $it") }.getOrNull()
            val line = if (snap != null) {
                formatClipboardReadReply(seq, snap.text, snap.html, snap.sensitive, snap.own, snap.timestampMs)
            } else {
                formatClipboardReadReply(seq, null, null, sensitive = false, own = false, timestampMs = 0L)
            }
            runCatching {
                synchronized(out) {
                    out.write(line + "\n")
                    out.flush()
                }
            }
        }
    }

    private fun readAndSendPrimaryClip(clipboard: Any, getMethod: Method) {
        val out = controlOut ?: return
        val change = clipChanges.incrementAndGet()
        clipExecutor.execute {
            runCatching {
                val clip = getMethod.invoke(clipboard, *buildClipboardArgs(getMethod.parameterTypes, null, null))
                    as? android.content.ClipData ?: return@runCatching
                if (isOwnClip(clip.description)) {
                    lastSentClipKey = null
                    return@runCatching
                }
                val snap = extractPrimaryClip(clip)
                if (snap == null) {
                    sendImageClip(clip, out, change)
                    return@runCatching
                }
                val normalized = snap.text.replace("\r\n", "\n").replace('\r', '\n')
                val dedupKey = "$normalized\u0000${snap.html.orEmpty()}"
                if (dedupKey == lastSentClipKey) return@runCatching
                lastSentClipKey = dedupKey
                val b64Text = android.util.Base64.encodeToString(snap.text.toByteArray(Charsets.UTF_8), android.util.Base64.NO_WRAP)
                val b64Html = if (snap.html != null) {
                    android.util.Base64.encodeToString(snap.html.toByteArray(Charsets.UTF_8), android.util.Base64.NO_WRAP)
                } else {
                    ""
                }
                synchronized(out) {
                    // The app drops a sensitive one unless the user chose to sync those.
                    out.write("CLIP\t$b64Text\t$b64Html\t${if (snap.sensitive) "1" else "0"}\t${snap.timestampMs}\n")
                    out.flush()
                }
            }
        }
    }

    private fun fail(why: String) {
        System.err.println(why)
    }

    /**
     * The app's connection ended but the helper stays ([staysForApp]): it puts
     * back what only made sense with the app there (the PC's mouse, a gamepad,
     * watching the clipboard) and waits for the app to connect again.
     */
    private fun letGoOfApp() {
        keepUnfrozen.appGone()
        runCatching { PointerFlow.stop() }
        runCatching { UhidBridge.closeAll() }
        watchClipboard(false)
        clearPendingClipImage()
    }

    private fun ownApkFile(): File? =
        System.getenv("CLASSPATH")?.takeIf { it.isNotEmpty() }?.let(::File)

    /**
     * Ends the helper once nothing needs it any more: after an hour without the
     * app ([AppAbsence]), and one that [STAY]s as soon as the APK it runs from
     * is gone (NectarLink was uninstalled or updated, and nothing will connect
     * to it again).
     */
    private fun endWhenNotNeeded() {
        val apk = ownApkFile()?.takeIf { staysForApp }
        val absence = AppAbsence(SystemClock.elapsedRealtime())
        thread(isDaemon = true, name = "still-needed") {
            while (true) {
                Thread.sleep(NEEDED_CHECK_MS)
                val awaited = synchronized(watchdogLock) { watchdogThread?.isAlive == true }
                val why = when {
                    apk != null && !apk.exists() -> "NectarLink's APK is gone"
                    absence.over(SystemClock.elapsedRealtime(), connected = controlOut != null, awaited = awaited, came = appCame) ->
                        if (appCame) "NectarLink hasn't been back for an hour" else "NectarLink never connected"
                    else -> continue
                }
                System.err.println("$why: stopping")
                if (displayTurnedOff || screenOffAsked) runCatching { askScreenPower(true) }
                shutdown()
            }
        }
    }

    private fun setWatchdogArmed(on: Boolean) {
        synchronized(watchdogLock) {
            watchdogArmed = on
            if (!on) {
                watchdogGeneration++
                watchdogThread?.interrupt()
                watchdogThread = null
                watchdogTracker.reset()
            }
        }
    }

    private fun onAppConnectedForWatchdog() {
        synchronized(watchdogLock) {
            watchdogGeneration++
            watchdogThread?.interrupt()
            watchdogThread = null
            watchdogTracker.onAppConnected(SystemClock.uptimeMillis())
        }
    }

    private fun cancelWatchdog() {
        synchronized(watchdogLock) {
            watchdogGeneration++
            watchdogThread?.interrupt()
            watchdogThread = null
            watchdogTracker.reset()
        }
    }

    private fun onAppDisconnectedForWatchdog() {
        val (gen, firstDelay) = synchronized(watchdogLock) {
            val delay = watchdogTracker.onAppDisconnected(
                nowMs = SystemClock.uptimeMillis(),
                armed = watchdogArmed,
                quit = false,
            ) ?: return
            watchdogGeneration++
            watchdogThread?.interrupt()
            watchdogGeneration to delay
        }
        val worker = thread(isDaemon = true, name = "app-watchdog") {
            runWatchdogLoop(gen, firstDelay)
        }
        synchronized(watchdogLock) {
            if (watchdogGeneration == gen) watchdogThread = worker else worker.interrupt()
        }
    }

    private fun runWatchdogLoop(gen: Long, firstDelayMs: Long) {
        var delayMs: Long? = firstDelayMs
        while (delayMs != null) {
            try {
                Thread.sleep(delayMs)
            } catch (_: InterruptedException) {
                return
            }
            synchronized(watchdogLock) {
                if (watchdogGeneration != gen || !watchdogArmed || controlOut != null) return
            }
            val apkExists = ownApkFile()?.exists() != false
            val pidofRes = if (apkExists) runForResult(AppWatchdog.pidofCommand(PKG)) else null
            val processRunning = pidofRes != null && AppWatchdog.isProcessRunning(pidofRes.first, pidofRes.second)
            val forceStopped = if (apkExists && !processRunning) {
                val pkgRes = runForResult(AppWatchdog.dumpsysPackageCommand(PKG), maxChars = WATCHDOG_DUMP_CHARS)
                pkgRes != null && AppWatchdog.isPackageForceStopped(pkgRes.second)
            } else {
                false
            }
            val serviceRunning = if (apkExists && processRunning) {
                val svcRes = runForResult(AppWatchdog.dumpsysServiceCommand(PKG), maxChars = WATCHDOG_DUMP_CHARS)
                svcRes != null && AppWatchdog.isConnectionServiceRunning(svcRes.second, PKG)
            } else {
                false
            }
            // Also while a process runs: Android starts one again for the notification listener. With
            // its service up too, the user has opened it since.
            val stopExit = if (apkExists && !serviceRunning) {
                runForResult(AppWatchdog.dumpsysExitInfoCommand(PKG), maxChars = WATCHDOG_DUMP_CHARS)
                    ?.let { AppWatchdog.stopButtonExit(it.second, PKG) }
                    ?.takeIf { it != heededStop }
            } else {
                null
            }
            val (decision, nextDelay) = synchronized(watchdogLock) {
                if (watchdogGeneration != gen) return
                val decided = watchdogTracker.decide(
                    armed = watchdogArmed,
                    appConnected = controlOut != null,
                    apkExists = apkExists,
                    forceStopped = forceStopped || stopExit != null,
                    processRunning = processRunning,
                    serviceRunning = serviceRunning,
                )
                val next = if (decided == AppWatchdog.Decision.STOP) null else watchdogTracker.nextDelayMs()
                decided to next
            }
            when (decision) {
                AppWatchdog.Decision.STOP -> {
                    if (forceStopped) System.err.println("watchdog: $PKG was force-stopped; leaving it off")
                    if (stopExit != null) {
                        heededStop = stopExit
                        System.err.println("watchdog: $PKG was stopped in Android's active apps; leaving it off")
                    }
                    return
                }
                AppWatchdog.Decision.WAIT_ALIVE -> {
                    System.err.println("watchdog: $PKG and ConnectionService are running; waiting for reconnect")
                }
                AppWatchdog.Decision.RESTART -> {
                    val started = restartAppForWatchdog()
                    System.err.println("watchdog: restarted $PKG (${if (started) "ok" else "failed"})")
                }
            }
            delayMs = nextDelay
        }
    }

    private fun restartAppForWatchdog(): Boolean {
        val svc = runForResult(AppWatchdog.startServiceCommand(PKG))
        if (svc != null && AppWatchdog.serviceStartSucceeded(svc.first, svc.second)) {
            return true
        }
        System.err.println("watchdog: start-foreground-service failed (${svc?.second?.trim().orEmpty()}); trying broadcast")
        val bc = runForResult(AppWatchdog.fallbackBroadcastCommand(PKG))
        return bc != null && AppWatchdog.broadcastSucceeded(bc.first, bc.second)
    }

    private fun shutdown() {
        cancelWatchdog()
        clearPendingClipImage()
        runCatching { serverSocket?.close() }
        runCatching { PointerFlow.stop() }
        runCatching { UhidBridge.closeAll() }
        val open = synchronized(windows) { windows.toList().also { windows.clear() } }
        open.forEach { runCatching { it.stop() } }
        // The windows' own cleanup won't run before the exit: their association goes here.
        if (open.isNotEmpty()) VirtualDevice.forget()
        kotlin.system.exitProcess(0)
    }

    /** Whether this connection was told its input is refused, so it's said once. */
    @Volatile private var blockedReported = false

    /** A line to the app on its control connection, when it's there ([CallAudio]'s log, screen-off pickups). */
    internal fun tellApp(line: String) {
        val out = controlOut ?: return
        runCatching {
            synchronized(out) {
                out.write(line + "\n")
                out.flush()
            }
        }
    }

    /** Records a diagnostic line to both stderr and the app's info log (#1509). */
    internal fun diag(message: String) {
        val clean = message.replace('\n', ' ').replace('\r', ' ').trim().take(MAX_DIAG_CHARS)
        if (clean.isEmpty()) return
        System.err.println(clean)
        tellApp(DIAG + clean)
    }

    private fun reportInputBlocked() {
        if (blockedReported) return
        val out = controlOut ?: return
        blockedReported = true
        runCatching {
            synchronized(out) {
                out.write("BLOCKED\n")
                out.flush()
            }
        }
    }

    /** What a connection that signed in ([HelperDoor]) asked for with its [first] line. */
    private fun serve(client: Socket, reader: java.io.BufferedReader, first: String, injector: Injector) {
        client.use {
            if (first.startsWith("V ")) return appWindow(client, first, reader)
            if (first == "A") return streamDeviceAudio(client.getOutputStream())
            if (first == "CALL") return CallAudio.serve(client)
            if (first.startsWith("CALLAPP ")) {
                return AppCallAudio.serve(client, first.removePrefix("CALLAPP ").toIntOrNull())
            }
            if (first == "VOICECHATS") return VoiceChats.serve(client)
            if (first == "CALLCHECK") return CallAudio.check(client)
            if (first == "APPS" || first.startsWith("APPS ")) {
                val ownerId = first.removePrefix("APPS").trim().toIntOrNull()?.takeIf { it in 0..MAX_APP_USER } ?: 0
                return listSecondaryApps(client.getOutputStream(), ownerId)
            }
            // Every app of the main user, for a PC's System apps (#762).
            if (!app.nectarlink.android.BuildConfig.PLAY && first == "ALLAPPS") {
                listAllApps(client.getOutputStream())
                return
            }
            // Its own connection, so a slow `pm` never holds up input.
            if (first.startsWith("MANAGE ")) {
                val answer = if (app.nectarlink.android.BuildConfig.PLAY) MANAGE_REFUSED else manageAnswer(first) { runForResult(it) }
                client.getOutputStream().apply {
                    write("$answer\n".toByteArray(Charsets.UTF_8))
                    flush()
                }
                return
            }
            // Dedicated binary transfer for a copied image (#1499), keeping the control line fast.
            if (first.startsWith("$CLIP_IMAGE_CMD ")) {
                val reqSeq = digitsToLong(first.removePrefix("$CLIP_IMAGE_CMD ").trim())
                servePendingClipImage(client.getOutputStream(), reqSeq)
                return
            }
            val writer = java.io.OutputStreamWriter(client.getOutputStream(), Charsets.UTF_8)
            controlOut = writer
            appCame = true
            onAppConnectedForWatchdog()
            blockedReported = false
            // Picking the phone up lights its screen (#1424): the app tells PCs.
            if (!app.nectarlink.android.BuildConfig.PLAY && pickupReadable) {
                runCatching {
                    synchronized(writer) {
                        writer.write("$PICKUP\n")
                        writer.flush()
                    }
                }
            }
            var quit = false
            try {
                quit = HelperControl(reader, input = injector::handle, command = ::runCommandLine, reply = { line ->
                    synchronized(writer) {
                        writer.write(line + "\n")
                        writer.flush()
                    }
                }).run(first)
            } finally {
                // No finger stays down on the phone once the app can't lift it (#739).
                runCatching { injector.liftFingers(null) }
                stopWatchingForHands()
                if (controlOut === writer) {
                    controlOut = null
                    if (displayTurnedOff || screenOffAsked) runCatching { askScreenPower(true) }
                    if (staysForApp && !quit) {
                        letGoOfApp()
                        onAppDisconnectedForWatchdog()
                    } else {
                        shutdown()
                    }
                }
            }
        }
    }

    /**
     * One shell command, or the screen's power, from the app's control
     * connection ([HelperControl.isCommand]), on the thread for these.
     */
    private fun runCommandLine(line: String) {
        val (verb, rest) = line.split(' ', limit = 2)
        when (verb) {
            "C" -> if (isAllowedCommand(rest)) {
                when (rest) {
                    "hotspot on" -> setHotspot(true)
                    "hotspot off" -> setHotspot(false)
                    else -> {
                        val listenerUser = listenerReconnectUser(rest)
                        if (listenerUser != null) {
                            Thread { reconnectListener(listenerUser) }.start()
                        } else if (runForResult(rest.split(' '), timeoutMs = COMMAND_TIMEOUT_MS) == null) {
                            System.err.println("a command didn't finish: ${rest.substringBefore(' ')}")
                        }
                    }
                }
            }
            // `CW <seq> <command>`: a command the app waits on, saying when it ran (`SW <seq> ok|fail`):
            // what turning Elevated off gives back, so the app stops the helper only after the last
            // one, and compiling NectarLink, so it's asked again when it didn't happen.
            "CW" -> parseAckedCommand(rest)?.let { (seq, cmd) ->
                fun runAndTell(timeoutMs: Long) {
                    val ran = runForResult(cmd.split(' '), timeoutMs = timeoutMs)?.first == 0
                    tellApp("SW $seq ${if (ran) "ok" else "fail"}")
                }
                when {
                    // Takes up to a minute: the commands after it don't wait for that.
                    cmd == COMPILE_APP_COMMAND -> Thread { runAndTell(COMPILE_TIMEOUT_MS) }.start()
                    cmd == KeepUnfrozen.GIVE_BACK -> tellApp("SW $seq ${if (keepUnfrozen.giveBackNow()) "ok" else "fail"}")
                    isGiveBackCommand(cmd) -> runAndTell(COMMAND_TIMEOUT_MS)
                    else -> tellApp("SW $seq fail")
                }
            }
            "P" -> askScreenPower(rest.trim() != "0")
        }
    }

    private fun setHotspot(enable: Boolean) {
        if (ShellTethering.set(enable)) return
        // Older Android or ROMs without the tethering service.
        val candidates = if (enable) {
            listOf(
                arrayOf("cmd", "connectivity", "start-tethering", "wifi"),
                arrayOf("cmd", "wifi", "start-softap"),
                arrayOf("svc", "wifi", "tether", "enable"),
            )
        } else {
            listOf(
                arrayOf("cmd", "connectivity", "stop-tethering", "wifi"),
                arrayOf("cmd", "wifi", "stop-softap"),
                arrayOf("svc", "wifi", "tether", "disable"),
            )
        }
        for (cmd in candidates) {
            if (runForResult(cmd.asList())?.first == 0) break
        }
    }

    /**
     * Turns NectarLink's notification access off and on for Android user [user]
     * ([listenerReconnectCommands]), only while it's on: never grants access the user
     * didn't give. On again even when off didn't work. One at a time.
     */
    private fun reconnectListener(user: Int) = synchronized(listenerReconnectLock) {
        val granted = runCatching {
            val proc = Runtime.getRuntime().exec(
                arrayOf("settings", "--user", user.toString(), "get", "secure", "enabled_notification_listeners"),
            )
            val enabled = proc.inputStream.bufferedReader().readText()
            proc.waitFor()
            enabled.split(':').any { it.trim().startsWith("$PKG/") }
        }.getOrDefault(false)
        if (!granted) {
            diag("notification listener: access isn't on, left as it is")
            return@synchronized
        }
        val exits = listenerReconnectCommands(user).map { cmd ->
            runCatching { Runtime.getRuntime().exec(cmd).waitFor() }.getOrDefault(-1)
        }
        diag("notification listener: turned access off and on again, exits ${exits.joinToString(" ")}")
    }

    /** `AudioRecord.SUBMIX_FIXED_VOLUME`: locks `DEVICE_OUT_REMOTE_SUBMIX` to full fixed volume while recording. */
    internal const val SUBMIX_FIXED_VOLUME_TAG = "fixedVolume"

    /**
     * Ways [streamDeviceAudio] tries to open a `REMOTE_SUBMIX` recorder, in order.
     *
     * Tagging the capture attributes with [SUBMIX_FIXED_VOLUME_TAG] lets
     * Android's own `AudioRecord` call `IAudioService.forceRemoteSubmixFullVolume`
     * for `DEVICE_OUT_REMOTE_SUBMIX` alone while recording (released on stop,
     * release or process death), keeping the submix loud without pressing
     * `KEYCODE_VOLUME_UP` or changing the phone's own speaker or ringer volume
     * (#241, #1550).
     */
    internal enum class SubmixWay(
        /** Tagged [SUBMIX_FIXED_VOLUME_TAG]: `AudioRecord` keeps the submix at full volume itself. */
        val fixedVolume: Boolean,
    ) {
        /** Android 12+ shell context + `REMOTE_SUBMIX` attributes with `"fixedVolume"`. */
        SHELL_FIXED_VOLUME(fixedVolume = true),
        /** Android 12+ shell context + plain `REMOTE_SUBMIX` source. */
        SHELL_SOURCE(fixedVolume = false),
        /** `REMOTE_SUBMIX` attributes with `"fixedVolume"` (no shell context). */
        ATTRS_FIXED_VOLUME(fixedVolume = true),
        /** `REMOTE_SUBMIX` attributes without `"fixedVolume"` (no shell context). */
        ATTRS_PLAIN(fixedVolume = false),
        /** Legacy `AudioRecord(REMOTE_SUBMIX, ...)` constructor. */
        LEGACY_SOURCE(fixedVolume = false),
    }

    /** Ordered `REMOTE_SUBMIX` capture attempts for [sdk]. */
    internal fun submixWays(sdk: Int): List<SubmixWay> = buildList {
        if (sdk >= android.os.Build.VERSION_CODES.S) {
            add(SubmixWay.SHELL_FIXED_VOLUME)
            add(SubmixWay.SHELL_SOURCE)
        }
        add(SubmixWay.ATTRS_FIXED_VOLUME)
        add(SubmixWay.ATTRS_PLAIN)
        add(SubmixWay.LEGACY_SOURCE)
    }

    /**
     * Builds `AudioAttributes` for `REMOTE_SUBMIX` capture, optionally tagged
     * with [SUBMIX_FIXED_VOLUME_TAG] so `AudioRecord` locks the remote submix
     * itself to full fixed volume without touching any speaker or ring stream.
     */
    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi")
    internal fun buildSubmixAttributes(fixedVolume: Boolean): android.media.AudioAttributes {
        val attrBuilder = android.media.AudioAttributes.Builder()
        attrBuilder.javaClass
            .getMethod("setInternalCapturePreset", Int::class.javaPrimitiveType)
            .invoke(attrBuilder, android.media.MediaRecorder.AudioSource.REMOTE_SUBMIX)
        if (fixedVolume) {
            attrBuilder.javaClass
                .getMethod("addTag", String::class.java)
                .invoke(attrBuilder, SUBMIX_FIXED_VOLUME_TAG)
        }
        return attrBuilder.build()
    }

    /**
     * Tries each [SubmixWay] in [ways] until one opens and starts recording, and
     * says which one did ([onStarted]). Releases any recorder whose start fails so
     * no submix handle leaks.
     */
    internal fun <R> startSubmixRecorder(
        ways: List<SubmixWay>,
        open: (SubmixWay) -> R?,
        start: (R) -> Unit,
        release: (R) -> Unit,
        onAllFailed: (RuntimeException?) -> Unit = {},
        onStarted: (SubmixWay) -> Unit = {},
    ): R? {
        var failure: RuntimeException? = null
        for (way in ways) {
            val rec = open(way) ?: continue
            try {
                start(rec)
                onStarted(way)
                return rec
            } catch (e: RuntimeException) {
                failure = e
                runCatching { release(rec) }
            }
        }
        onAllFailed(failure)
        return null
    }

    /**
     * Captures internal device audio at 48 kHz 16-bit stereo PCM in the
     * `shell` process (`CAPTURE_AUDIO_OUTPUT` / `REMOTE_SUBMIX`) without a
     * MediaProjection prompt and streams 10 ms (1920-byte) frames until the
     * socket closes.
     */
    @android.annotation.SuppressLint("MissingPermission", "PrivateApi", "DiscouragedPrivateApi", "WrongConstant")
    private fun streamDeviceAudio(out: java.io.OutputStream) {
        val rate = 48_000
        val channelMask = android.media.AudioFormat.CHANNEL_IN_STEREO
        val encoding = android.media.AudioFormat.ENCODING_PCM_16BIT
        val frameBytes = (rate / 100) * 2 * 2 // 1920 bytes = 10 ms
        val minBuf = maxOf(
            android.media.AudioRecord.getMinBufferSize(rate, channelMask, encoding),
            frameBytes * 4,
        )
        val format = android.media.AudioFormat.Builder()
            .setSampleRate(rate)
            .setChannelMask(channelMask)
            .setEncoding(encoding)
            .build()

        fun buildWithAttributes(shellContext: Boolean, fixedVolume: Boolean): android.media.AudioRecord? {
            if (shellContext && android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.S) return null
            val recBuilder = android.media.AudioRecord.Builder()
                .setAudioFormat(format)
                .setBufferSizeInBytes(minBuf)
            if (shellContext && android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.S) {
                recBuilder.setContext(ShellContext.get())
            }
            val setAttrs = recBuilder.javaClass.getMethod(
                "setAudioAttributes",
                android.media.AudioAttributes::class.java,
            )
            setAttrs.invoke(recBuilder, buildSubmixAttributes(fixedVolume))
            return recBuilder.build()
        }

        // With the shell's own context (Android 12+), as scrcpy does: without
        // one, startRecording throws inside AudioRecord on Android 17 (#518,
        // #1061). Fixed-volume attributes come first so the submix captures at
        // full scale without injecting volume keys (#241, #1550).
        // Nothing outside REMOTE_SUBMIX: any other source is the microphone,
        // and the PC asked for what the phone plays, not what it hears.
        fun openWay(way: SubmixWay): android.media.AudioRecord? = runCatching {
            val rec = when (way) {
                SubmixWay.SHELL_FIXED_VOLUME -> buildWithAttributes(shellContext = true, fixedVolume = true)
                SubmixWay.SHELL_SOURCE -> {
                    if (android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.S) {
                        null
                    } else {
                        android.media.AudioRecord.Builder()
                            .setContext(ShellContext.get())
                            .setAudioSource(android.media.MediaRecorder.AudioSource.REMOTE_SUBMIX)
                            .setAudioFormat(format)
                            .setBufferSizeInBytes(minBuf)
                            .build()
                    }
                }
                SubmixWay.ATTRS_FIXED_VOLUME -> buildWithAttributes(shellContext = false, fixedVolume = true)
                SubmixWay.ATTRS_PLAIN -> buildWithAttributes(shellContext = false, fixedVolume = false)
                SubmixWay.LEGACY_SOURCE -> android.media.AudioRecord(
                    android.media.MediaRecorder.AudioSource.REMOTE_SUBMIX,
                    rate,
                    channelMask,
                    encoding,
                    minBuf,
                )
            } ?: return@runCatching null
            if (rec.state == android.media.AudioRecord.STATE_INITIALIZED) {
                rec
            } else {
                rec.release()
                null
            }
        }.onFailure {
            if (way == SubmixWay.SHELL_FIXED_VOLUME || way == SubmixWay.SHELL_SOURCE) {
                System.err.println("device audio: no recorder with the shell's context ($way): $it")
            }
        }.getOrNull()

        var way: SubmixWay? = null
        val recorder = startSubmixRecorder(
            ways = submixWays(android.os.Build.VERSION.SDK_INT),
            open = ::openWay,
            start = { it.startRecording() },
            release = { it.release() },
            onAllFailed = { failure ->
                // Some phones can't capture the submix from here at all: the phone's
                // sound stays off and the screen still mirrors.
                failure?.let { System.err.println("device audio unavailable: $it") }
            },
            onStarted = { way = it },
        ) ?: return
        // Which way recorded, so a report of quiet sound on the PC shows it.
        diag("device audio: recording the submix with $way")
        // A way without the fixedVolume tag records at the submix's own volume, low by
        // default (#241): ask the audio service for what the tag has AudioRecord ask for.
        val fullVolume = if (way?.fixedVolume == false) holdSubmixFullVolume() else null
        try {
            val buf = ByteArray(frameBytes)
            while (true) {
                val n = recorder.read(buf, 0, buf.size)
                if (n <= 0) break
                out.write(buf, 0, n)
                out.flush()
            }
        } catch (_: java.io.IOException) {
            // Client disconnected.
        } catch (e: RuntimeException) {
            // Reading failed after all (#518): the phone's sound stops and
            // the screen still mirrors.
            System.err.println("device audio unavailable: $e")
        } finally {
            fullVolume?.let { runCatching { forceSubmixFullVolume(false, it) } }
            runCatching { recorder.stop() }
            runCatching { recorder.release() }
        }
    }

    /**
     * Keeps the remote submix alone at full volume while recording, the way
     * `AudioRecord` does for [SUBMIX_FIXED_VOLUME_TAG]: the audio service raises
     * only `DEVICE_OUT_REMOTE_SUBMIX` and lets go when told or when this process
     * ends. The phone's speaker and ringer stay where they are, which the volume
     * keys pressed before didn't do on every phone (#1550). The token to let go
     * with, or null when the call couldn't be made.
     */
    private fun holdSubmixFullVolume(): android.os.IBinder? {
        val token = android.os.Binder()
        return runCatching {
            forceSubmixFullVolume(true, token)
            token
        }.onFailure { diag("device audio: can't keep the submix at full volume: $it") }.getOrNull()
    }

    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi")
    private fun forceSubmixFullVolume(on: Boolean, token: android.os.IBinder) {
        val binder = Class.forName("android.os.ServiceManager")
            .getMethod("getService", String::class.java).invoke(null, "audio") as android.os.IBinder
        val audio = Class.forName("android.media.IAudioService\$Stub")
            .getMethod("asInterface", android.os.IBinder::class.java).invoke(null, binder)!!
        audio.javaClass
            .getMethod("forceRemoteSubmixFullVolume", Boolean::class.javaPrimitiveType, android.os.IBinder::class.java)
            .invoke(audio, on, token)
    }

    /**
     * Brightness 0, remembering what it was, for a panel that can't be turned
     * off. Some phones ignore it (ColorOS 16, #1314). False when it couldn't be written.
     */
    private fun dimScreen(): Boolean {
        if (savedBrightness == null) savedBrightness = screenBrightnessSetting()
        return runCatching {
            Runtime.getRuntime().exec(arrayOf("settings", "put", "system", "screen_brightness", "0")).waitFor() == 0
        }.getOrDefault(false)
    }

    /** Reads a value of the music stream from the audio service, by the method's name. */
    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi")
    private fun musicStreamReader(): (String) -> Int {
        val binder = Class.forName("android.os.ServiceManager")
            .getMethod("getService", String::class.java).invoke(null, "audio") as android.os.IBinder
        val audio = Class.forName("android.media.IAudioService\$Stub")
            .getMethod("asInterface", android.os.IBinder::class.java).invoke(null, binder)!!
        return { method ->
            audio.javaClass.getMethod(method, Int::class.javaPrimitiveType).invoke(audio, STREAM_MUSIC) as Int
        }
    }

    @Volatile private var volumeTarget = -1
    private val steppingVolume = java.util.concurrent.atomic.AtomicBoolean(false)

    /**
     * Moves the music volume to [target] with the volume keys, for phones that
     * ignore the app's own request (FuntouchOS, unless the screen is being
     * touched). A slider sends many values, so the newest one is what it heads for.
     */
    private fun stepVolumeTo(target: Int, injector: Injector) {
        volumeTarget = target
        if (!steppingVolume.compareAndSet(false, true)) return
        thread(isDaemon = true, name = "volume-keys") {
            try {
                val read = musicStreamReader()
                var presses = 0
                var unchanged = 0
                while (presses++ < MAX_VOLUME_PRESSES) {
                    val now = read("getStreamVolume")
                    val wanted = volumeTarget
                    if (now == wanted) break
                    injector.pressKey(if (now < wanted) KeyEvent.KEYCODE_VOLUME_UP else KeyEvent.KEYCODE_VOLUME_DOWN)
                    // The key lands a moment later, so wait for it instead of
                    // reading straight away and pressing again on top of it.
                    var moved = false
                    var waited = 0L
                    while (!moved && waited < VOLUME_SETTLE_MS) {
                        Thread.sleep(VOLUME_POLL_MS)
                        waited += VOLUME_POLL_MS
                        moved = read("getStreamVolume") != now
                    }
                    // A first press can just show the volume panel. Keys that keep
                    // changing nothing: stop, don't press forever.
                    unchanged = if (moved) 0 else unchanged + 1
                    if (unchanged >= 3) break
                }
            } catch (e: Exception) {
                System.err.println("can't step the volume: $e")
            } finally {
                steppingVolume.set(false)
            }
        }
    }

    /**
     * Turns the phone's own screen dark or back on, keeping its display drawing
     * while it's mirrored ([ScreenDark] has the ways, in order). The panel
     * alone first: the display keeps running, so the mirror of the built-in
     * screen keeps showing it. Android 15's requestDisplayPower turns the whole
     * display off, which froze the mirror on its last picture (#683), so it's
     * never the way while the screen is shown; then a helper that may write
     * the backlight's node turns it to 0 (#1314), and the brightness setting
     * at 0 is the last resort. Back on, the screen's brightness is pushed to
     * the panel again unless [relight] is false (the phone goes to sleep next).
     */
    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi", "BlockedPrivateApi")
    private fun setDisplayPower(on: Boolean, relight: Boolean = true): Unit = synchronized(panelLock) {
        val wasOff = displayTurnedOff
        displayTurnedOff = !on
        // Not dark: nothing to light. A phone that went to sleep dark is
        // left alone, or its panel would light while it sleeps.
        if (on) return if (wasOff || darkWay != null) screenOn(relight) else Unit
        val sdk = android.os.Build.VERSION.SDK_INT
        val shown = ScreenDark.screenShown(windows.size, screenMirrors.get())
        val current = darkWay
        if (current != null && ScreenDark.keeps(current, shown)) {
            darkenAgain(current)
            if (screenOffAsked) watchPickup()
            return
        }
        if (current == ScreenDark.Way.DISPLAY) {
            // A mirror of the screen opened while its display was off for app windows.
            System.err.println("the phone's screen is mirrored now: its display goes back on, dark another way")
            if (!bringDisplayBack()) return
        }
        if (current == null) backlightLitBefore = backlightLit()
        darkWay = null
        var how: ScreenDark.Way? = null
        for (way in ScreenDark.offWays(sdk, backlightWritable, shown)) {
            if (darken(way)) {
                how = way
                break
            }
            if (way == ScreenDark.Way.PANEL && shown && sdk >= android.os.Build.VERSION_CODES.VANILLA_ICE_CREAM) {
                System.err.println("not turning the whole display off: the phone's screen is mirrored, and it would freeze (#683)")
            }
        }
        darkWay = how
        System.err.println(if (how != null) "screen off through ${ScreenDark.label(how)}" else "can't turn the phone's screen off")
        if (how != null) keepDarkRecord(how)
        heldDark = ScreenDark.watched(how, sdk)
        if (heldDark) keepScreenDark()
        if (how != null && screenOffAsked) watchPickup()
    }

    /**
     * The app asks for the phone's screen dark or back on (`P`), for a mirror
     * or app windows: a screen asked dark lights again when it's picked up.
     */
    private fun askScreenPower(on: Boolean) = synchronized(panelLock) {
        screenOffAsked = !on
        if (!on) wakeLitForWindows = false
        setDisplayPower(on)
    }

    /**
     * Lights the screen, dark for the PC, as soon as the phone is picked up
     * (#1424): a touch on its touchscreen, or a volume key. It's read only
     * while the screen is dark, and lets go once it's lit. Where the phone's
     * input can't be read, it stays as it was: dark until the PC turns it back
     * on, or its power button is pressed twice. Under [panelLock].
     */
    private fun watchPickup() {
        if (app.nectarlink.android.BuildConfig.PLAY || pickupWatch != null) return
        val watch = PhysicalInput.Watch(pickupDevices, PhysicalInput.eventSize(android.os.Process.is64Bit())) { how ->
            pickedUp(how)
        }
        if (watch.start() == 0) {
            watch.stop()
            if (pickupUnreadableLogged.compareAndSet(false, true)) {
                System.err.println("can't read the phone's touchscreen or keys: picking it up won't light its screen")
            }
            return
        }
        pickupWatch = watch
    }

    /** Reading the phone's touchscreen while another phone uses its screen; under [panelLock]. */
    @Volatile private var viewerWatch: PhysicalInput.Watch? = null
    /** Tried since the last viewer came; the input thread's. */
    @Volatile private var viewerWatched = false
    @Volatile private var touchedToldAt = 0L

    /** Tells the app when someone touches the phone itself, from a viewer's first touch until it's gone. */
    private fun watchForHands() {
        if (app.nectarlink.android.BuildConfig.PLAY || viewerWatched) return
        viewerWatched = true
        val watch = PhysicalInput.Watch(pickupDevices, PhysicalInput.eventSize(android.os.Process.is64Bit())) {
            val now = SystemClock.uptimeMillis()
            if (now - touchedToldAt >= TOUCHED_EVERY_MS) {
                touchedToldAt = now
                tellApp(TOUCHED_HERE)
            }
            // Goes on reading.
            false
        }
        if (watch.start() == 0) {
            watch.stop()
            return
        }
        synchronized(panelLock) { viewerWatch = watch }
        tellApp(WATCHING)
    }

    private fun stopWatchingForHands() {
        synchronized(panelLock) {
            viewerWatch?.stop()
            viewerWatch = null
        }
        viewerWatched = false
    }

    /** Whether one of Android's [GuardedScreens] is in front. Yes when that can't be known. */
    private fun guardedInFront(): Boolean = runCatching {
        val manager = ShellContext.get().getSystemService(android.app.ActivityManager::class.java)
        @Suppress("DEPRECATION") // The shell still sees every app's.
        val tasks = manager.getRunningTasks(FRONT_TASKS).filter(::onOwnDisplay)
        tasks.isEmpty() || tasks.filterIndexed { i, task -> i == 0 || shows(task) }
            .any { GuardedScreens.guards(it.topActivity?.packageName, it.topActivity?.className) }
    }.onFailure { System.err.println("can't tell what's in front: $it") }.getOrDefault(true)

    /** Whether [task] is on the phone's own display, not in an app window on a PC, where Android says. */
    private fun onOwnDisplay(task: Any): Boolean =
        runCatching { task.javaClass.getField("displayId").getInt(task) }.getOrDefault(android.view.Display.DEFAULT_DISPLAY) in
            setOf(android.view.Display.DEFAULT_DISPLAY, android.view.Display.INVALID_DISPLAY)

    /** Whether [task] is on the screen too, beside the first (split screen), where Android says. */
    private fun shows(task: Any): Boolean =
        runCatching { task.javaClass.getField("isVisible").getBoolean(task) }.getOrDefault(false)

    /** Stops reading the phone's input. Under [panelLock]. */
    private fun stopPickupWatch() {
        pickupWatch?.stop()
        pickupWatch = null
    }

    /**
     * The phone was picked up while its screen was dark for the PC: the
     * screen lights the usual way ([screenOn], its brightness pushed again so
     * a ColorOS panel doesn't stay black, #1314) and stays lit for the rest of
     * this mirroring, and the app is told, to tell the PC. Not while the phone
     * is asleep, which wakes by its power key as usual: false then, and the
     * phone's input is still read.
     */
    private fun pickedUp(how: PhysicalInput.Pickup): Boolean {
        synchronized(panelLock) {
            if (!screenOffAsked || pickupWatch == null) return false
            if (phoneInteractive?.invoke() == false) return false
            screenOffAsked = false
            stopPickupWatch()
            System.err.println("the phone was picked up (${how.name.lowercase()}): its screen lights")
            wokenForWindows = false
            setDisplayPower(true)
        }
        tellApp(LIT)
        return true
    }

    /** The boot this is, to tell a [ScreenDark.RECORD] of this boot from an older one. */
    private fun bootId(): String? = runCatching { File(PanelProbe.BOOT_ID).readText().trim() }.getOrNull()

    /** Keeps a [ScreenDark.RECORD] of the screen dark through [way], for a helper after this one. */
    private fun keepDarkRecord(way: ScreenDark.Way) {
        val boot = bootId()?.takeIf { it.isNotBlank() } ?: return
        runCatching { File(ScreenDark.RECORD).writeText(ScreenDark.record(boot, way, savedBrightness)) }
            .onFailure { System.err.println("can't keep how the screen went dark: $it") }
    }

    private fun dropDarkRecord() {
        runCatching { File(ScreenDark.RECORD).delete() }
    }

    /**
     * Lights what an earlier helper left dark and couldn't light again (it was
     * killed, #1424): in this boot, the panel and the display through the
     * usual way back ([screenOn]) on a phone that's awake; a phone asleep
     * lights by itself when it wakes. A brightness left at 0 is put back,
     * after a restart too, unless it was changed since. The record is read
     * before the app can connect; the rest runs on its own thread, as the
     * panel's first use may wait for [PanelProbe]. The record goes once that's
     * done, so a helper killed halfway leaves it for the next one, and stays
     * when the app has asked for the screen dark again meanwhile: it's that
     * darkness's record then.
     */
    private fun restoreDarkLeftover() {
        val file = File(ScreenDark.RECORD)
        if (!file.exists()) return
        val left = ScreenDark.parseRecord(runCatching { file.readText() }.getOrNull(), bootId())
        if (left == null) {
            dropDarkRecord()
            return
        }
        thread(isDaemon = true, name = "dark-leftover") {
            runCatching { lightLeftover(left) }.onFailure { System.err.println("can't light what an earlier helper left dark: $it") }
        }
    }

    private fun lightLeftover(left: ScreenDark.Leftover) = synchronized(panelLock) {
        if (darkWay != null || displayTurnedOff) return@synchronized
        val plan = ScreenDark.restore(left, phoneInteractive?.invoke(), left.brightness?.let { screenBrightnessSetting() })
        val brightness = plan.brightness
        if (plan.light) {
            System.err.println("an earlier helper left the screen dark through ${ScreenDark.label(left.way)}: lighting it")
            darkWay = left.way
            savedBrightness = brightness
            if (plan.litBefore) backlightLitBefore = true
            displayTurnedOff = true
            // screenOn drops the record once the screen is back.
            setDisplayPower(true)
            return@synchronized
        }
        if (brightness != null) {
            System.err.println("an earlier helper left the brightness at 0: putting it back")
            runCatching {
                Runtime.getRuntime().exec(arrayOf("settings", "put", "system", "screen_brightness", brightness.toString())).waitFor()
            }
        }
        dropDarkRecord()
    }

    /** The screen brightness setting, 0 to 255; null when it can't be read. */
    private fun screenBrightnessSetting(): Int? = runCatching {
        val proc = Runtime.getRuntime().exec(arrayOf("settings", "get", "system", "screen_brightness"))
        val out = proc.inputStream.bufferedReader().use { it.readText().trim().toIntOrNull() }
        proc.waitFor()
        out
    }.getOrNull()

    /** The screen dark through [way]; false when that didn't work. Under [panelLock]. */
    private fun darken(way: ScreenDark.Way): Boolean = when (way) {
        ScreenDark.Way.PANEL -> setPanelPowerMode(false)
        ScreenDark.Way.DISPLAY -> requestDisplayPower(false)
        ScreenDark.Way.BACKLIGHT -> runCatching { backlight.turnOff() }
            .onFailure { System.err.println("backlight: $it") }
            .getOrDefault(false)
            .also { if (it) restoreBacklightAtExit() }
        // Only when nothing else worked: on Android 16 this write wakes a
        // panel that just went off, leaving it dim but lit (#217).
        ScreenDark.Way.DIM -> dimScreen()
    }

    /** The backlight put back when the helper exits while it's off; once. */
    private fun restoreBacklightAtExit() {
        if (backlightAtExit.compareAndSet(false, true)) {
            Runtime.getRuntime().addShutdownHook(Thread { runCatching { backlight.restore() } })
        }
    }

    /** The screen, already dark through [way], darkened again in case the phone lit it. Under [panelLock]. */
    private fun darkenAgain(way: ScreenDark.Way) {
        when (way) {
            ScreenDark.Way.PANEL -> setPanelPowerMode(false, log = false)
            ScreenDark.Way.DISPLAY -> requestDisplayPower(false)
            ScreenDark.Way.BACKLIGHT -> runCatching { backlight.keepDark() }
            ScreenDark.Way.DIM -> dimScreen()
        }
    }

    /**
     * The whole display asked to come back, once more after a failed try
     * ([ScreenDark.bringBack]); a second failure hands the still-off display to
     * the next screen-on attempt and keeps its recovery record. Under [panelLock].
     */
    private fun bringDisplayBack(): Boolean {
        val back = ScreenDark.bringBack(
            on = { requestDisplayPower(true) },
            sleep = { Thread.sleep(it) },
            log = { System.err.println(it) },
        )
        if (back) return true
        handOffDisplayOff()
        return false
    }

    /**
     * The screen back on the way it went dark, and the panel too either way.
     * Then, when it was turned dark and is to be lit ([relight]) and the phone
     * is awake, its brightness is pushed to the panel again ([pushBrightnessAgain]): Android
     * never saw a panel turned off on its own, so the panel came back with its
     * backlight still at 0 until the brightness slider moved (#1314, ColorOS
     * 16). A whole display that doesn't come back is asked once more; if it
     * still doesn't, the off state is kept for the next attempt. Under [panelLock].
     */
    private fun screenOn(relight: Boolean) {
        val wasWay = darkWay
        darkWay = null
        heldDark = false
        stopPickupWatch()
        val panel = setPanelPowerMode(true)
        var display = false
        if (wasWay == ScreenDark.Way.DISPLAY) {
            display = bringDisplayBack()
            if (!display) {
                // The display is still off: restoring the backlight or writing
                // the setting here is skipped, because neither reaches a panel
                // that has no display.
                return
            }
        }
        // Any node turned off is put back, whichever way the screen went dark.
        val light = runCatching { backlight.restore() }.getOrDefault(false)
        val saved = savedBrightness
        if (saved != null) {
            savedBrightness = null
            runCatching {
                Runtime.getRuntime().exec(arrayOf("settings", "put", "system", "screen_brightness", saved.toString())).waitFor()
            }
        }
        val how = when {
            display -> ScreenDark.Way.DISPLAY
            light -> ScreenDark.Way.BACKLIGHT
            panel -> ScreenDark.Way.PANEL
            saved != null -> ScreenDark.Way.DIM
            else -> null
        }
        System.err.println(if (how != null) "screen on through ${ScreenDark.label(how)}" else "can't turn the phone's screen on")
        if (!relight) {
            dropDarkRecord()
            clearBrightnessSnapshots()
            return
        }
        if (phoneInteractive?.invoke() == false) {
            System.err.println("the phone isn't awake: its brightness is left as it is")
            dropDarkRecord()
            clearBrightnessSnapshots()
            return
        }
        pushBrightnessAgain(wasWay)
        // Keep the record until the screen is really back: a failed power-on
        // during the push leaves it for the next helper.
        if (!displayTurnedOff) {
            dropDarkRecord()
            clearBrightnessSnapshots()
        }
    }

    /** Forgets the backlight reading taken before the screen went dark; it is only for the relight when it comes back. */
    private fun clearBrightnessSnapshots() {
        backlightLitBefore = null
    }

    /**
     * Pushes the brightness again on the path the display's own scale selects:
     * BrightnessInfo maximum above 1.5 on Android 13 and newer goes through
     * [ScreenDark.RawRelight]; Android 12 and older and a 0..1 or unreadable
     * range keep the legacy nudge path unchanged.
     */
    private fun pushBrightnessAgain(wasWay: ScreenDark.Way?) {
        val sdk = android.os.Build.VERSION.SDK_INT
        val reading = if (sdk >= 33) brightnessInfo(android.view.Display.DEFAULT_DISPLAY) else null
        if (!ScreenDark.usesRawScale(sdk, reading?.maximum)) {
            if (pushBrightnessAgainLegacy()) System.err.println("pushed the screen's brightness to the panel again")
            return
        }
        pushBrightnessAgainRaw(wasWay)
    }

    /**
     * The raw-scale relight: settle, read the panel, setBrightness B1 at a
     * step away from the target, setBrightness B2 at the target itself, poll
     * for lit, then the proven power cycle. No temporary brightness is used.
     * [ScreenDark.RawRelight] has the chain and why each step is what it is.
     * Its power callback goes through [bringDisplayBack], so a failed on is
     * retried and, if it still fails, leaves the display handed off with its
     * persistent recovery record. [wasWay] is how the screen went dark.
     */
    private fun pushBrightnessAgainRaw(wasWay: ScreenDark.Way?) {
        val display = android.view.Display.DEFAULT_DISPLAY
        ScreenDark.RawRelight(
            sdk = android.os.Build.VERSION.SDK_INT,
            backlightLitBefore = backlightLitBefore,
            wasWay = wasWay,
            probe = { backlightProbe() },
            reread = { brightnessInfo(display) },
            hasSetBrightness = hasSetDisplayBrightness(),
            setBrightness = { value -> setDisplayBrightness(display, value) },
            power = { on -> if (on) bringDisplayBack() else requestDisplayPower(on) },
            sleep = { Thread.sleep(it) },
            log = { System.err.println(it) },
        ).run()
    }

    /**
     * The legacy 0..1 push, unchanged from main: nudge the temporary
     * brightness and release it, then cycle the display's power when the
     * backlight was seen lit before and reads dark now. Android 10 to 12 keep
     * their own setTemporaryBrightness signatures through [ScreenDark.temporaryArgs].
     */
    private fun pushBrightnessAgainLegacy(): Boolean {
        var pushed = nudgeBrightness()
        var done = ScreenDark.Relight.NUDGE
        val before = backlightLitBefore
        while (before == true) {
            Thread.sleep(ScreenDark.RELIGHT_SETTLE_MS)
            val now = backlightLit()
            when (ScreenDark.nextRelight(done, before, now)) {
                null -> {
                    if (now == false) System.err.println("the backlight still reads 0 after ${done.name.lowercase()}")
                    return pushed && now != false
                }
                ScreenDark.Relight.NUDGE -> return pushed
                ScreenDark.Relight.POWER_CYCLE -> {
                    System.err.println("the backlight still reads 0: cycling the display's power (#1314)")
                    if (!requestDisplayPower(false)) {
                        System.err.println("the display's power can't be cycled here")
                        return false
                    }
                    Thread.sleep(ScreenDark.POWER_CYCLE_MS)
                    // Never leave the display off: a second try if the first didn't take.
                    pushed = requestDisplayPower(true) || requestDisplayPower(true)
                    done = ScreenDark.Relight.POWER_CYCLE
                }
            }
        }
        return pushed
    }

    /**
     * Leaves the whole display recorded off when a power-on failed: [displayTurnedOff]
     * stays true and [darkWay] becomes DISPLAY, so the next [setDisplayPower] true
     * (session end or disconnect, window wake) asks for it again. The on-disk
     * recovery record is kept too, for a helper after this one if the process
     * exits first. Under [panelLock].
     */
    private fun handOffDisplayOff() {
        System.err.println("relight: the display wouldn't come back")
        displayTurnedOff = true
        darkWay = ScreenDark.Way.DISPLAY
        keepDarkRecord(ScreenDark.Way.DISPLAY)
    }

    /**
     * One look at the backlight nodes for a relight check: whether they read
     * lit ([ScreenDark.lit]) and every node path with the value it read, for
     * the log only. Null when the look itself fails. The same single
     * backlight.nodes() look gives both, so the logged values are the ones
     * the decision was made on.
     */
    private fun backlightProbe(): ScreenDark.NodeReading? =
        runCatching {
            val nodes = backlight.nodes()
            ScreenDark.NodeReading(
                lit = ScreenDark.lit(nodes.map { it.value }),
                detail = nodes.takeIf { it.isNotEmpty() }
                    ?.joinToString(", ") { "${it.dir}=${it.value}" },
            )
        }.getOrNull()

    /** Whether the backlight reads lit ([ScreenDark.lit]); null when no node could be read. */
    private fun backlightLit(): Boolean? = backlightProbe()?.lit

    /**
     * The brightness BrightnessInfo reports for [display] now: its brightness
     * and the range it is on. Null when it can't be read. This is the
     * relight's only source for S; getBrightness is never used (on this
     * ColorOS in automatic mode it returns a third value that would move the
     * slider if written back).
     */
    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi", "BlockedPrivateApi")
    private fun brightnessInfo(display: Int): ScreenDark.Reading? {
        val manager = runCatching { displayManager() }.getOrNull() ?: return null
        return runCatching {
            val info = manager.javaClass.getMethod("getBrightnessInfo", Int::class.javaPrimitiveType).invoke(manager, display) ?: return null
            val brightness = info.javaClass.getField("brightness").getFloat(info)
            val minimum = runCatching { info.javaClass.getField("brightnessMinimum").getFloat(info) }.getOrDefault(0f)
            val maximum = runCatching { info.javaClass.getField("brightnessMaximum").getFloat(info) }
                .recoverCatching { info.javaClass.getField("brightnessMax").getFloat(info) }.getOrNull()
            check(minimum.isFinite() && (maximum == null || maximum.isFinite()))
            check(maximum == null || maximum >= minimum)
            ScreenDark.Reading(brightness, minimum, maximum)
        }.getOrNull()
    }

    /**
     * Sets [display]'s brightness to [value] through the display manager's
     * setBrightness; [value] is on the display's own scale (2..4095 here), not
     * Android's 0..1. Throws when the method is missing or the call fails;
     * [ScreenDark.RawRelight] catches it and logs the target and cause.
     */
    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi", "BlockedPrivateApi")
    private fun setDisplayBrightness(display: Int, value: Float): Boolean {
        val manager = displayManager()
        manager.javaClass.getMethod("setBrightness", Int::class.javaPrimitiveType, Float::class.javaPrimitiveType)
            .invoke(manager, display, value)
        return true
    }

    /** Whether this release has IDisplayManager.setBrightness(int, float): some ROMs the relight meets don't. */
    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi", "BlockedPrivateApi")
    private fun hasSetDisplayBrightness(): Boolean = runCatching {
        displayManager().javaClass.getMethod("setBrightness", Int::class.javaPrimitiveType, Float::class.javaPrimitiveType)
        true
    }.getOrDefault(false)

    /**
     * A temporary brightness a step away ([ScreenDark.nudge]) held for a moment,
     * then let go with NaN so the screen's own brightness, set or adaptive, comes
     * back. Where there's no temporary brightness, the brightness setting is
     * moved and put back. False when neither could be done.
     */
    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi", "BlockedPrivateApi")
    private fun nudgeBrightness(): Boolean {
        val manager = runCatching { displayManager() }
            .onFailure { System.err.println("can't push the brightness again: $it") }
            .getOrNull() ?: return false
        val display = android.view.Display.DEFAULT_DISPLAY
        val current = screenBrightness(manager, display)
        val nudge = ScreenDark.nudge(current)
        val temporary = manager.javaClass.methods.firstNotNullOfOrNull { method ->
            if (method.name == "setTemporaryBrightness") ScreenDark.temporary(method.parameterTypes.toList())?.let { method to it } else null
        }
        if (temporary != null) {
            val (method, form) = temporary
            val pushed = runCatching {
                method.invoke(manager, *ScreenDark.temporaryArgs(form, display, nudge))
                Thread.sleep(ScreenDark.NUDGE_MS)
                true
            }.onFailure { System.err.println("setTemporaryBrightness: $it") }.getOrDefault(false)
            // Let go even if holding it failed halfway, so the screen isn't left at the nudge.
            val letGo = runCatching { method.invoke(manager, *ScreenDark.temporaryArgs(form, display, null)) }
                .onFailure { System.err.println("setTemporaryBrightness: $it") }.isSuccess
            if (pushed && letGo) return true
        }
        // Android 12 and newer, without a temporary brightness: the setting itself, then back.
        return runCatching {
            val set = manager.javaClass.getMethod("setBrightness", Int::class.javaPrimitiveType, Float::class.javaPrimitiveType)
            val saved = manager.javaClass.getMethod("getBrightness", Int::class.javaPrimitiveType).invoke(manager, display) as Float
            check(saved.isFinite()) { "no brightness to put back" }
            set.invoke(manager, display, ScreenDark.nudge(saved))
            Thread.sleep(ScreenDark.NUDGE_MS)
            set.invoke(manager, display, saved)
            true
        }.onFailure { System.err.println("setBrightness: $it") }.getOrDefault(false)
    }

    /**
     * The built-in screen's brightness on Android's 0 to 1 scale: what it shows
     * (`getBrightnessInfo`, adaptive brightness included), else its setting
     * (`getBrightness`), else the old 0 to 255 setting. Null when none can be read.
     */
    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi", "BlockedPrivateApi")
    private fun screenBrightness(manager: Any, display: Int): Float? {
        val int = Int::class.javaPrimitiveType
        runCatching {
            val info = manager.javaClass.getMethod("getBrightnessInfo", int).invoke(manager, display)
            info?.javaClass?.getField("brightness")?.getFloat(info)
        }.getOrNull()?.takeIf { it.isFinite() }?.let { return it }
        runCatching { manager.javaClass.getMethod("getBrightness", int).invoke(manager, display) as Float }
            .getOrNull()?.takeIf { it.isFinite() }?.let { return it }
        return runCatching {
            val proc = Runtime.getRuntime().exec(arrayOf("settings", "get", "system", "screen_brightness"))
            val out = proc.inputStream.bufferedReader().use { it.readText().trim().toIntOrNull() }
            proc.waitFor()
            out?.let { it / 255f }
        }.getOrNull()
    }

    /** The display manager service, `IDisplayManager`, through its binder. */
    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi")
    private fun displayManager(): Any {
        val binder = Class.forName("android.os.ServiceManager")
            .getMethod("getService", String::class.java).invoke(null, "display") as android.os.IBinder
        return checkNotNull(
            Class.forName("android.hardware.display.IDisplayManager\$Stub")
                .getMethod("asInterface", android.os.IBinder::class.java).invoke(null, binder),
        ) { "no display manager" }
    }

    /**
     * Keeps the screen dark while it's meant to be ([ScreenDark.watched]): on
     * Android 16 the display controller turns a panel turned off back on when
     * it updates the brightness (#247), and adaptive brightness does that by
     * itself, so the panel came back on dimmer instead of staying off (#1264);
     * the phone's brightness writes over a backlight at 0 likewise (#1314).
     * Once the phone goes to sleep (its power button was pressed), the screen
     * is left to it, so it lights up as usual when it wakes. Under [panelLock].
     */
    private fun keepScreenDark() {
        if (panelWatch != null) return
        panelWatch = thread(isDaemon = true, name = "panel-off") {
            var lastOff = SystemClock.uptimeMillis()
            var wasAwake = false
            while (true) {
                Thread.sleep(PanelPower.CHECK_MS)
                var sleptForPc = false
                val keep = synchronized(panelLock) {
                    val way = darkWay
                    if (!heldDark || way == null) {
                        panelWatch = null
                        return@synchronized false
                    }
                    val now = SystemClock.uptimeMillis()
                    val interactive = phoneInteractive?.invoke()
                    val step = ScreenDark.watch(way, interactive, wasAwake, now, lastOff)
                    if (interactive == true) wasAwake = true
                    when (step) {
                        PanelPower.Step.WAIT -> true
                        PanelPower.Step.TURN_OFF -> {
                            darkenAgain(way)
                            lastOff = now
                            true
                        }
                        PanelPower.Step.LET_GO -> {
                            System.err.println("the phone went to sleep: its screen is left to it")
                            if (way == ScreenDark.Way.BACKLIGHT) runCatching { backlight.restore() }
                            darkWay = null
                            heldDark = false
                            panelWatch = null
                            // It lights as usual when it wakes: nothing left to light or to watch for.
                            stopPickupWatch()
                            dropDarkRecord()
                            // Put to sleep while dark for the PC (its power button, a cover):
                            // the PC stops asking for it dark this mirroring, and nothing
                            // darkens it again when it wakes (#1424).
                            if (ScreenDark.sleptForPc(step, interactive, screenOffAsked)) {
                                screenOffAsked = false
                                displayTurnedOff = false
                                wakeLitForWindows = true
                                sleptForPc = true
                            }
                            false
                        }
                    }
                }
                if (sleptForPc) tellApp(LIT)
                if (!keep) break
            }
        }
    }

    /**
     * Android 15+: `IDisplayManager.requestDisplayPower` for the built-in
     * display. It turns that whole display off, so a mirror of it stops, while
     * other displays (app windows) keep running. False when it isn't there or
     * didn't work.
     */
    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi", "BlockedPrivateApi")
    private fun requestDisplayPower(on: Boolean): Boolean {
        if (android.os.Build.VERSION.SDK_INT < 35) return false
        return runCatching {
            val manager = displayManager()
            val method = manager.javaClass.methods.first {
                it.name == "requestDisplayPower" && it.parameterTypes.size == 2 &&
                    it.parameterTypes[0] == Int::class.javaPrimitiveType
            }
            // On or off; some releases take a display state instead (STATE_ON 2, STATE_OFF 1).
            val power: Any = if (method.parameterTypes[1] == Boolean::class.javaPrimitiveType) on else if (on) 2 else 1
            (method.invoke(manager, android.view.Display.DEFAULT_DISPLAY, power) as? Boolean) != false
        }.onFailure { System.err.println("requestDisplayPower: $it") }.getOrDefault(false)
    }

    /**
     * Each built-in panel's power mode through SurfaceControl. From Android
     * 14 the panels' tokens are in `DisplayControl` ([displayControl]). The
     * tokens are asked for each time: a foldable's built-in panels change.
     */
    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi", "BlockedPrivateApi")
    private fun setPanelPowerMode(on: Boolean, log: Boolean = true): Boolean = runCatching {
        val sc = Class.forName("android.view.SurfaceControl")
        val tokens = runCatching {
            listOfNotNull(sc.getMethod("getInternalDisplayToken").invoke(null) as? android.os.IBinder)
        }.getOrNull().orEmpty().ifEmpty { displayControlTokens() }
        check(tokens.isNotEmpty()) { "no display token" }
        val setMode = sc.getMethod("setDisplayPowerMode", android.os.IBinder::class.java, Int::class.javaPrimitiveType)
        tokens.forEach { setMode.invoke(null, it, if (on) POWER_MODE_NORMAL else POWER_MODE_OFF) }
        true
    }.onFailure { if (log) System.err.println("setDisplayPowerMode: $it") }.getOrDefault(false)

    /**
     * The built-in panels' tokens from `DisplayControl`, once a child process
     * survived looking them up ([PanelProbe]): on ColorOS 16 the lookup ends
     * the process asking with SIGKILL (#1314), which nothing here could catch.
     */
    private fun displayControlTokens(): List<android.os.IBinder> {
        val probe = PanelProbe.probe(android.os.Build.VERSION.SDK_INT)
        check(PanelPower.mayUseDisplayControl(probe)) { "DisplayControl skipped this boot: its probe was ${probe.name.lowercase()}" }
        val dc = checkNotNull(displayControl) { "no DisplayControl" }
        return PanelProbe.displayTokens(dc)
    }

    /**
     * `DisplayControl`, a class of the system server whose native half lives
     * in `libandroid_servers`, loaded once ([PanelPower]): the library opens in
     * one class loader only, so every load after the first failed and the
     * screen only dimmed (#1264). Null when it can't be loaded, which a second
     * try wouldn't change.
     */
    private val displayControl: Class<*>? by lazy {
        runCatching { PanelProbe.loadDisplayControl() }.onFailure { System.err.println("DisplayControl: $it") }.getOrNull()
    }

    /**
     * Reads until `\n` (ignoring bare `\r` as a line break so embedded `\r`
     * in typed text can never start a second command), capped at [maxChars].
     */
    internal fun java.io.Reader.nextLine(maxChars: Int = MAX_LINE_CHARS): String? {
        return nextLineThatFits(maxChars) { throw java.io.IOException("line too long") }
    }

    /**
     * [nextLine], but a line over [maxChars] is read to its end and left out,
     * with [onTooLong] told how it started, and the one after it is next.
     */
    internal fun java.io.Reader.nextLineThatFits(maxChars: Int = MAX_LINE_CHARS, onTooLong: (String) -> Unit): String? {
        val sb = StringBuilder()
        var skipping = false
        while (true) {
            val ch = read()
            if (ch < 0) return if (sb.isEmpty() || skipping) null else sb.toString()
            if (ch == '\n'.code) {
                if (!skipping) return sb.toString()
                skipping = false
                sb.setLength(0)
                continue
            }
            if (ch == '\r'.code || skipping) continue
            if (sb.length >= maxChars) {
                skipping = true
                onTooLong(sb.substring(0, minOf(sb.length, 64)))
                continue
            }
            sb.append(ch.toChar())
        }
    }

    internal data class OwnedProfile(val userId: Int, val kind: String)

    private data class SecondaryAppList(val ownerUserId: Int, val apps: Set<Pair<Int, String>>)

    @Volatile private var lastSecondaryAppList: SecondaryAppList? = null

    private const val FLAG_GUEST = 0x00000004
    private const val FLAG_MANAGED_PROFILE = 0x00000020
    private const val FLAG_DISABLED = 0x00000040
    private const val FLAG_QUIET_MODE = 0x00000080
    private const val FLAG_PROFILE = 0x00001000
    // Honor MagicOS / Huawei EMUI App Twin flag (`CLONED_PROFILE` on a `full.SECONDARY` user with `parentId=0`, #896).
    private const val FLAG_CLONED_PROFILE = 0x04000000

    internal fun parseAppWindowUser(arg: String?): Int? =
        arg?.toIntOrNull()?.takeIf { it in 0..MAX_APP_USER }

    internal fun isExcludedProfileType(userType: String): Boolean {
        if (userType.isEmpty()) return false
        if (userType.startsWith("android.os.usertype.full.")) return true
        val upper = userType.uppercase(java.util.Locale.ROOT)
        return upper == "PRIVATE" ||
            upper.endsWith(".PRIVATE") ||
            "SECURE_FOLDER" in upper ||
            "SECUREFOLDER" in upper ||
            "KNOX" in upper
    }

    /**
     * Samsung Knox / Secure Folder containers historically allocate user IDs starting at 150
     * (keeping AOSP work/clone `10..`, Samsung Dual Messenger `95`, Huawei App Twin `128`,
     * and Xiaomi/OnePlus `999` untouched). Fail closed even if a build uses generic `MANAGED`
     * flags/types without a real Samsung capture.
     */
    internal fun isExcludedProfileId(userId: Int): Boolean = userId in 150..160

    private val EXCLUDED_PROFILE_NAMES = setOf(
        "secure folder",
        "securefolder",
        "knox",
        "private space",
        "安全文件夹",
        "安全資料夾",
        "보안 폴더",
        "sicherer ordner",
        "dossier sécurisé",
        "carpeta segura",
        "pasta segura",
        "folder aman",
        "セキュリティフォルダ",
        "защищённая папка",
        "защищенная папка",
    )

    internal fun isExcludedProfileName(name: String): Boolean {
        val normalized = name.trim().lowercase(java.util.Locale.ROOT)
        if (normalized.isEmpty()) return false
        return EXCLUDED_PROFILE_NAMES.any { it in normalized }
    }

    /**
     * Evaluates Samsung Secure Folder exclusion fail-closed:
     * - Always excludes known Secure Folder user IDs ([isExcludedProfileId]).
     * - On Samsung devices, trusts `SemPersonaManager.isSecureFolderId` when available,
     *   and fails closed (excludes) for managed/work profiles if reflection fails or returns null
     *   so an unrecognized One UI build never exposes an open Secure Folder as a work profile.
     */
    internal fun shouldExcludeSamsungProfile(
        userId: Int,
        kind: String,
        isSamsungDevice: Boolean,
        reflectionResult: Boolean?,
    ): Boolean {
        if (isExcludedProfileId(userId)) return true
        if (reflectionResult == true) return true
        if (isSamsungDevice && reflectionResult == null && kind == "work") return true
        return false
    }

    @android.annotation.SuppressLint("PrivateApi")
    private fun isSamsungSecureFolder(userId: Int, kind: String): Boolean {
        val isSamsung = android.os.Build.MANUFACTURER.equals("samsung", ignoreCase = true)
        val reflected: Boolean? = if (isSamsung) {
            runCatching {
                Class.forName("com.samsung.android.knox.SemPersonaManager")
                    .getMethod("isSecureFolderId", Int::class.javaPrimitiveType)
                    .invoke(null, userId) as? Boolean
            }.getOrNull()
        } else {
            false
        }
        return shouldExcludeSamsungProfile(userId, kind, isSamsung, reflected)
    }

    internal fun parseOwnedSecondaryProfiles(
        dumpsysUserOutput: String,
        ownerUserId: Int = 0,
        profileParentId: (Int) -> Int? = { null },
    ): List<OwnedProfile> {
        val header = Regex("""UserInfo\{(\d+):([^:]*):([0-9a-fA-F]+)\}""")
        val parentRegex = Regex("""\bparentId=(-?\d+)\b""")
        val typeRegex = Regex("""(?:^|\s)Type:\s*([^\s,]+)""")
        val flagsLineRegex = Regex("""(?:^|\s)Flags:\s*-?\d+\s*\(([^)]*)\)""")
        val stateRegex = Regex("""(?:^|\s)State:\s*([A-Z0-9_]+)""")
        val lines = dumpsysUserOutput.lines()
        val profiles = ArrayList<OwnedProfile>()
        val seen = HashSet<Int>()

        var i = 0
        while (i < lines.size) {
            val line = lines[i]
            val match = header.find(line)
            if (match == null) {
                i++
                continue
            }
            val userId = match.groupValues[1].toIntOrNull()
            val profileName = match.groupValues[2]
            val headerFlags = match.groupValues[3].toIntOrNull(16) ?: 0
            val parentId = parentRegex.find(line)?.groupValues?.get(1)?.toIntOrNull()
            val headerUnusable = line.contains("<removing>") ||
                line.contains("<partial>") ||
                line.contains("<pre-created>")
            val block = ArrayList<String>()
            i++
            while (i < lines.size && header.find(lines[i]) == null) {
                val sub = lines[i]
                if (sub.isNotBlank() && !sub.startsWith("    ")) break
                block += sub
                i++
            }
            if (userId == null || userId == ownerUserId || userId !in 1..MAX_APP_USER || userId in seen) continue
            if (isExcludedProfileId(userId) || isExcludedProfileName(profileName)) continue
            if (headerUnusable || (parentId != null && parentId != ownerUserId)) continue
            if ((headerFlags and (FLAG_GUEST or FLAG_DISABLED or FLAG_QUIET_MODE)) != 0) continue

            val text = block.joinToString("\n")
            val userType = typeRegex.find(text)?.groupValues?.get(1).orEmpty()
            val flagsNames = flagsLineRegex.find(text)?.groupValues?.get(1).orEmpty()
            if (Regex("""\b(GUEST|DISABLED|QUIET_MODE|PRIVATE_PROFILE|SECURE_FOLDER|KNOX|KNOX_WORKSPACE)\b""").containsMatchIn(flagsNames)) continue

            val isClonedProfile = (headerFlags and FLAG_CLONED_PROFILE) != 0 ||
                Regex("""\bCLONED_PROFILE\b""").containsMatchIn(flagsNames)
            val isManagedProfile = userType == "android.os.usertype.profile.MANAGED" ||
                (headerFlags and FLAG_MANAGED_PROFILE) != 0 ||
                Regex("""\bMANAGED_PROFILE\b""").containsMatchIn(flagsNames)
            if ((headerFlags and FLAG_PROFILE) == 0 && !isClonedProfile && !isManagedProfile) continue
            if (isExcludedProfileType(userType) &&
                !(isClonedProfile && userType == "android.os.usertype.full.SECONDARY")
            ) continue

            val state = stateRegex.find(text)?.groupValues?.get(1)
            if (state != "RUNNING_UNLOCKED") continue

            // Older Android releases omit parentId and predate FLAG_PROFILE. For a
            // managed profile, ask UserManager directly when the dump omits its parent.
            if (parentId == null && (!isManagedProfile || profileParentId(userId) != ownerUserId)) continue
            val kind = if (isManagedProfile) "work" else "clone"
            seen += userId
            profiles += OwnedProfile(userId, kind)
        }
        return profiles
    }

    internal fun parseQueryActivitiesPackages(output: String): List<String> =
        Regex("""([A-Za-z][A-Za-z0-9_]*(?:\.[A-Za-z][A-Za-z0-9_]*)+)/[^\s}]+""")
            .findAll(output)
            .map { it.groupValues[1] }
            .distinct()
            .toList()

    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi")
    private fun managedProfileParentId(userId: Int): Int? = runCatching {
        val binder = Class.forName("android.os.ServiceManager")
            .getMethod("getService", String::class.java)
            .invoke(null, "user") as? android.os.IBinder ?: return@runCatching null
        val manager = Class.forName("android.os.IUserManager\$Stub")
            .getMethod("asInterface", android.os.IBinder::class.java)
            .invoke(null, binder) ?: return@runCatching null
        val parent = Class.forName("android.os.IUserManager")
            .getMethod("getProfileParent", Int::class.javaPrimitiveType)
            .invoke(manager, userId) ?: return@runCatching null
        parent.javaClass.getField("id").getInt(parent)
    }.getOrNull()

    private fun activeSecondaryProfiles(ownerUserId: Int): List<OwnedProfile> {
        val usersText = runCatching {
            val proc = Runtime.getRuntime().exec(arrayOf("dumpsys", "user"))
            val text = proc.inputStream.bufferedReader().readText()
            proc.waitFor()
            text
        }.getOrDefault("")
        return parseOwnedSecondaryProfiles(usersText, ownerUserId, ::managedProfileParentId)
            .filterNot { isSamsungSecureFolder(it.userId, it.kind) }
    }

    /** What the helper knows of one of the main user's apps for `ALLAPPS` (#762). */
    internal data class ListedApp(
        val pkg: String,
        val label: String,
        val system: Boolean,
        val removed: Boolean,
        val off: Boolean,
        val noLauncher: Boolean,
    )

    /** Apps in an `ALLAPPS` answer, at most (the PC takes 2000). */
    internal const val MAX_ALL_APPS = 2000

    /**
     * One `ALLAPPS` line: `<pkg>\t<marks>\t<label>`, the marks a letter each
     * (`s` came with the phone, `r` removed for the user, `o` turned off, `n`
     * no home screen icon), or `-` for none.
     */
    internal fun allAppLine(app: ListedApp): String {
        val marks = buildString {
            if (app.system) append('s')
            if (app.removed) append('r')
            if (app.off) append('o')
            if (app.noLauncher) append('n')
        }.ifEmpty { "-" }
        val label = app.label.replace('\t', ' ').replace('\n', ' ').replace('\r', ' ').trim().take(100)
        return "${app.pkg}\t$marks\t$label"
    }

    /** Writes an `ALLAPPS` answer: a line for each of the main user's apps ([allAppLine]). */
    private fun listAllApps(out: java.io.OutputStream) {
        val writer = java.io.OutputStreamWriter(out, Charsets.UTF_8)
        val apps = runCatching { allAppsViaBinder() }.getOrNull() ?: allAppsViaCmd()
        for (app in apps.take(MAX_ALL_APPS)) {
            if (!PACKAGE.matches(app.pkg)) continue
            writer.write(allAppLine(app))
            writer.write("\n")
        }
        writer.flush()
    }

    private const val FLAG_SYSTEM = 0x1
    private const val FLAG_INSTALLED = 0x00800000
    private const val MATCH_DISABLED_COMPONENTS = 0x200
    private const val MATCH_UNINSTALLED_PACKAGES = 0x2000

    /**
     * Every package of user 0 through the package manager's binder, as the
     * shell sees them: uninstalled ones still known to it included, with
     * labels from the shell's own package manager where the APK is there.
     */
    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi")
    private fun allAppsViaBinder(): List<ListedApp>? {
        val binder = Class.forName("android.os.ServiceManager")
            .getMethod("getService", String::class.java)
            .invoke(null, "package") as? android.os.IBinder ?: return null
        val ipm = Class.forName("android.content.pm.IPackageManager\$Stub")
            .getMethod("asInterface", android.os.IBinder::class.java)
            .invoke(null, binder) ?: return null
        val method = ipm.javaClass.methods.firstOrNull {
            it.name == "getInstalledPackages" && it.parameterTypes.size == 2
        } ?: return null
        val wanted = MATCH_UNINSTALLED_PACKAGES or MATCH_DISABLED_COMPONENTS
        val flags: Any = if (method.parameterTypes[0] == Long::class.javaPrimitiveType) wanted.toLong() else wanted
        val slice = method.invoke(ipm, flags, 0) ?: return null
        val items = slice.javaClass.getMethod("getList").invoke(slice) as? List<*> ?: return null
        val launchable = launcherPackages()
        val pm = runCatching { ShellContext.get().packageManager }.getOrNull()
        return items.mapNotNull { item ->
            val info = item as? android.content.pm.PackageInfo ?: return@mapNotNull null
            val ai = info.applicationInfo ?: return@mapNotNull null
            val pkg = info.packageName ?: return@mapNotNull null
            val label = if (pm != null) runCatching { ai.loadLabel(pm).toString() }.getOrDefault("") else ""
            ListedApp(
                pkg = pkg,
                label = label.takeIf { it != pkg }.orEmpty(),
                system = (ai.flags and FLAG_SYSTEM) != 0,
                removed = (ai.flags and FLAG_INSTALLED) == 0,
                off = !ai.enabled,
                noLauncher = launchable != null && pkg !in launchable,
            )
        }.takeIf { it.isNotEmpty() }
    }

    /** The packages with a home screen icon for user 0, turned-off ones too; null when it can't be told. */
    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi")
    private fun launcherPackages(): Set<String>? = runCatching {
        val binder = Class.forName("android.os.ServiceManager")
            .getMethod("getService", String::class.java)
            .invoke(null, "package") as? android.os.IBinder ?: return@runCatching null
        val ipm = Class.forName("android.content.pm.IPackageManager\$Stub")
            .getMethod("asInterface", android.os.IBinder::class.java)
            .invoke(null, binder) ?: return@runCatching null
        val method = ipm.javaClass.methods.firstOrNull {
            it.name == "queryIntentActivities" && it.parameterTypes.size == 4
        } ?: return@runCatching null
        val flags: Any = if (method.parameterTypes[2] == Long::class.javaPrimitiveType) {
            MATCH_DISABLED_COMPONENTS.toLong()
        } else {
            MATCH_DISABLED_COMPONENTS
        }
        val launcher = android.content.Intent(android.content.Intent.ACTION_MAIN)
            .addCategory(android.content.Intent.CATEGORY_LAUNCHER)
        val slice = method.invoke(ipm, launcher, null, flags, 0) ?: return@runCatching null
        val items = slice.javaClass.getMethod("getList").invoke(slice) as? List<*> ?: return@runCatching null
        items.mapNotNull { (it as? android.content.pm.ResolveInfo)?.activityInfo?.packageName }.toSet()
    }.getOrNull()

    /** The same from `pm list packages`, without labels, where the binder call isn't there. */
    private fun allAppsViaCmd(): List<ListedApp> {
        fun listed(vararg options: String): Set<String> = runCatching {
            val proc = Runtime.getRuntime().exec(arrayOf("pm", "list", "packages", *options, "--user", "0"))
            val text = proc.inputStream.bufferedReader().readText()
            proc.waitFor()
            parsePmPackages(text)
        }.getOrDefault(emptySet())
        val known = listed("-u")
        val installed = listed()
        val system = listed("-s", "-u")
        val off = listed("-d")
        val launchable = launcherPackages()
        return known.sorted().map { pkg ->
            ListedApp(
                pkg = pkg,
                label = "",
                system = pkg in system,
                removed = pkg !in installed,
                off = pkg in off,
                noLauncher = launchable != null && pkg !in launchable,
            )
        }
    }

    /** The packages in `pm list packages` output (`package:<name>` lines). */
    internal fun parsePmPackages(output: String): Set<String> =
        output.lineSequence()
            .map { it.trim() }
            .filter { it.startsWith("package:") }
            .map { it.removePrefix("package:") }
            .filter { PACKAGE.matches(it) }
            .toSet()

    /**
     * Lists `<userId>\t<kind>\t<pkg>\t<label>` lines for launchable apps in owned unlocked
     * secondary profiles. The label is empty where it's the app's own name, which the app
     * knows in its own language: one that's there is a name given to the clone (#1513), or
     * the only name of an app the owner doesn't have.
     */
    private fun listSecondaryApps(out: java.io.OutputStream, ownerUserId: Int) {
        val allow = HashSet<Pair<Int, String>>()
        val writer = java.io.OutputStreamWriter(out, Charsets.UTF_8)
        val listed = activeSecondaryProfiles(ownerUserId).map { profile ->
            profile to (queryUserAppsViaBinder(profile.userId) ?: querySecondaryUserAppsViaCmd(profile.userId))
        }
        val cloned = listed.flatMapTo(HashSet()) { (_, apps) -> apps.map { it.first } }
        val own = if (cloned.isEmpty()) emptySet() else queryUserAppsViaBinder(ownerUserId, cloned).orEmpty().toSet()
        for ((profile, apps) in listed) {
            val seen = HashSet<String>()
            for ((pkg, label) in apps) {
                if (pkg == PKG || !PACKAGE.matches(pkg) || !seen.add(pkg)) continue
                allow += profile.userId to pkg
                val given = if ((pkg to label) in own) "" else label
                writer.write("${profile.userId}\t${profile.kind}\t$pkg\t$given\n")
            }
        }
        lastSecondaryAppList = SecondaryAppList(ownerUserId, allow)
        writer.flush()
    }

    /** Android user [userId]'s launcher entries as package and name, all or [only] some packages'; null when it can't be read. */
    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi")
    private fun queryUserAppsViaBinder(userId: Int, only: Set<String>? = null): List<Pair<String, String>>? = runCatching {
        val binder = Class.forName("android.os.ServiceManager")
            .getMethod("getService", String::class.java)
            .invoke(null, "package") as? android.os.IBinder ?: return@runCatching null
        val ipm = Class.forName("android.content.pm.IPackageManager\$Stub")
            .getMethod("asInterface", android.os.IBinder::class.java)
            .invoke(null, binder) ?: return@runCatching null
        val method = ipm.javaClass.methods.firstOrNull {
            it.name == "queryIntentActivities" && it.parameterTypes.size == 4
        } ?: return@runCatching null
        val flags: Any = if (method.parameterTypes[2] == Long::class.javaPrimitiveType) 0L else 0
        val launcher = android.content.Intent(android.content.Intent.ACTION_MAIN)
            .addCategory(android.content.Intent.CATEGORY_LAUNCHER)
        val slice = method.invoke(ipm, launcher, null, flags, userId) ?: return@runCatching null
        val items = slice.javaClass.getMethod("getList").invoke(slice) as? List<*> ?: return@runCatching null
        val pm = runCatching { ShellContext.get().packageManager }.getOrNull()
        items.mapNotNull { item ->
            val info = item as? android.content.pm.ResolveInfo ?: return@mapNotNull null
            val pkg = info.activityInfo?.packageName ?: return@mapNotNull null
            if (only != null && pkg !in only) return@mapNotNull null
            val label = if (pm != null) {
                runCatching { info.loadLabel(pm).toString() }.getOrDefault("")
            } else {
                ""
            }
            val cleanLabel = label.replace('\t', ' ').replace('\n', ' ').replace('\r', ' ').trim().take(100)
            pkg to cleanLabel
        }
    }.getOrNull()?.takeIf { it.isNotEmpty() }

    private fun querySecondaryUserAppsViaCmd(userId: Int): List<Pair<String, String>> = runCatching {
        val proc = Runtime.getRuntime().exec(
            arrayOf(
                "cmd", "package", "query-activities", "--brief",
                "-a", android.content.Intent.ACTION_MAIN,
                "-c", android.content.Intent.CATEGORY_LAUNCHER,
                "--user", userId.toString(),
            ),
        )
        val text = proc.inputStream.bufferedReader().readText()
        proc.waitFor()
        parseQueryActivitiesPackages(text).map { it to "" }
    }.getOrDefault(emptyList())

    /** An app window (or full-screen mirror when `pkg == "-"`) on this connection, until it closes. */
    private fun appWindow(client: Socket, request: String, reader: java.io.BufferedReader) {
        val parts = request.split(' ')
        if (parts.size < 7) return
        val numbers = parts.subList(1, 6).map { it.toIntOrNull() ?: return }
        val (width, height, dpi, bitrate, fps) = numbers
        val pkg = parts.getOrNull(6)?.takeIf { it == "-" || PACKAGE.matches(it) } ?: return
        val codec = parts.getOrNull(7)?.takeIf { it in setOf("h264", "h265", "av1") } ?: "h264"
        val userArg = parts.getOrNull(8)?.takeIf { it.isNotEmpty() }
        val userId = if (userArg != null) parseAppWindowUser(userArg) ?: return else 0
        if (pkg == "-" && userId != 0) return
        val how = parts.drop(9)
        if (width !in 16..4096 || height !in 16..4096 || dpi !in 72..1000) return
        val profile = if (userId > 0) {
            val listed = lastSecondaryAppList ?: return
            if ((userId to pkg) !in listed.apps) return
            // The profile can be paused or locked after the PC fetched its list.
            activeSecondaryProfiles(listed.ownerUserId).firstOrNull { it.userId == userId } ?: return
        } else null
        val window = AppDisplay(
            width,
            height,
            dpi,
            bitrate.coerceIn(500_000, 40_000_000),
            fps.coerceIn(1, 120),
            codec,
            wakePhone = ::wakeForWindow,
            sleepsWithPhone = WindowWake.sleepsWithPhone,
            wokenForWindows = { wokenForWindows },
            keepPhoneActive = ::keepPhoneActiveForWindows,
        )
        windows.add(window)
        if (pkg == "-") {
            screenMirrors.incrementAndGet()
            // The screen went dark for app windows by turning its display off,
            // which would freeze this mirror: dark another way instead.
            if (displayTurnedOff && darkWay == ScreenDark.Way.DISPLAY) runCatching { setDisplayPower(false) }
        }
        // Further lines: keyframe or resize requests; the end of them closes the window.
        Thread {
            try {
                while (true) {
                    val line = reader.nextLine() ?: break
                    when {
                        line == "K" -> window.requestKeyframe()
                        line.startsWith("R ") -> {
                            val r = line.split(' ')
                            val rw = r.getOrNull(1)?.toIntOrNull()
                            val rh = r.getOrNull(2)?.toIntOrNull()
                            val rdpi = r.getOrNull(3)?.toIntOrNull()
                            if (rw != null && rh != null && rdpi != null &&
                                rw in 16..4096 && rh in 16..4096 && rdpi in 72..1000
                            ) {
                                window.resize(rw, rh, rdpi)
                            }
                        }
                    }
                }
            } catch (_: java.io.IOException) {
            }
            window.stop()
        }.start()
        try {
            runCatching {
                window.run(
                    pkg,
                    client.getOutputStream(),
                    userId,
                    cloned = profile?.kind == "clone",
                    continues = CONTINUE in how,
                    unlessInFront = UNLESS_IN_FRONT in how,
                )
            }.onFailure { e ->
                // Reflection wraps the real failure; report the innermost one, with where it happened.
                var cause: Throwable = e
                while (cause.cause != null && cause.cause !== cause) cause = cause.cause!!
                System.err.println("app window ended: $cause")
                cause.stackTrace.take(8).forEach { System.err.println("  at $it") }
            }
        } finally {
            windows.remove(window)
            if (pkg == "-") screenMirrors.decrementAndGet()
            lastUndim.remove(window.displayId)
            window.stop()
            if (windows.isEmpty()) sleepAfterWindows()
        }
    }

    /**
     * Wakes the phone for a window on a plain display, which sleeps with it
     * (#152) and takes no input while it's asleep (#483). WAKEUP does nothing
     * to a phone that's awake. A phone that was asleep stays dark: its own
     * screen goes off at once and it stays locked, so it looks asleep while
     * the window works. Asleep again while dark means its power button was
     * pressed to see it, so then it lights up as usual. A panel turned off
     * for the PC goes back off.
     */
    @Synchronized
    private fun wakeForWindow() {
        // Each window checks on its own, and waking takes a moment to show.
        val now = android.os.SystemClock.uptimeMillis()
        if (now - lastWokenForWindows < WAKE_SETTLE_MS) return
        val wasAsleep = UserActivity.interactive()?.invoke() == false
        if (wasAsleep) lastWokenForWindows = now
        runCatching { Runtime.getRuntime().exec(arrayOf("input", "keyevent", "KEYCODE_WAKEUP")).waitFor() }
        when {
            wokenForWindows && wasAsleep -> {
                wokenForWindows = false
                runCatching { setDisplayPower(true) }
            }
            displayTurnedOff -> runCatching { setDisplayPower(false) }
            // It went to sleep dark for the PC: it wakes lit, as it would by itself.
            wasAsleep && wakeLitForWindows -> wakeLitForWindows = false
            wasAsleep -> {
                wokenForWindows = true
                runCatching { setDisplayPower(false) }
            }
        }
    }

    /**
     * A phone woken, dark, for windows counts its own screen as used, so it
     * doesn't time out and sleep between taps: its windows would drop the next
     * touch, and waking it again would take that for its power button.
     */
    private fun keepPhoneActiveForWindows() {
        if (WindowWake.keepPhoneActive(wokenForWindows, displayTurnedOff)) phoneScreenActivity?.invoke()
    }

    /**
     * Input for the window on [display], while that window's display is
     * asleep, wakes the phone first and waits (briefly) for it, so the touch
     * isn't dropped. This is how a phone whose windows sleep with it is woken
     * at all ([WindowWake]).
     */
    private fun wakeBeforeInput(display: Int) {
        val window = synchronized(windows) { windows.firstOrNull { it.displayId == display } } ?: return
        if (!window.asleepForInput()) return
        wakeForWindow()
        // A wake that didn't take a moment ago won't now: the input goes on
        // as it is rather than a wheel's every step waiting in turn.
        val now = SystemClock.uptimeMillis()
        if (now - lastInputWakeMissed < WAKE_SETTLE_MS) return
        System.err.println("input for display $display while it's asleep: woke the phone")
        val until = now + INPUT_WAKE_WAIT_MS
        while (window.asleepForInput()) {
            if (SystemClock.uptimeMillis() >= until) {
                lastInputWakeMissed = SystemClock.uptimeMillis()
                System.err.println("display $display still asleep after waking the phone")
                return
            }
            Thread.sleep(INPUT_WAKE_POLL_MS)
        }
    }

    /**
     * Input for the window on [display] counts as a touch there first, and
     * on a phone whose windows sleep with it ([WindowWake.sleepsWithPhone]),
     * on the phone's own screen too: a screen dimmed for want of use took the
     * first touch only to light up again, and the click was lost (#528). On a
     * stock phone the phone's own screen is left to time out as usual. Before
     * Android 12 a touch is for the whole phone anyway. How often, and when
     * it waits for the screen: [WindowWake.undim].
     */
    private fun undimBeforeInput(display: Int) {
        val now = SystemClock.uptimeMillis()
        val step = WindowWake.undim(now, lastUndim[display])
        if (step == WindowWake.Undim.NONE) return
        lastUndim[display] = now
        UserActivity.touchOn(display)?.invoke()
        if (WindowWake.sleepsWithPhone && android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.S) {
            phoneScreenTouch?.invoke()
        }
        if (step == WindowWake.Undim.TOUCH_AND_SETTLE) Thread.sleep(WindowWake.UNDIM_SETTLE_MS)
    }

    /** The last window closed: a phone woken for windows goes back to sleep, as it was. */
    @Synchronized
    private fun sleepAfterWindows() {
        if (!wokenForWindows) return
        wokenForWindows = false
        // The panel's own power first, or it would stay off the next time the phone wakes.
        // No brightness pushed: the phone sleeps next, and lights up as usual when it wakes.
        runCatching { setDisplayPower(true, relight = false) }
        runCatching { Runtime.getRuntime().exec(arrayOf("input", "keyevent", "KEYCODE_SLEEP")).waitFor() }
    }

    private val PACKAGE = Regex("[A-Za-z][A-Za-z0-9_]*(\\.[A-Za-z][A-Za-z0-9_]*)+")

    /** The lines that press, type or move something: the wheel's finger goes before them. */
    private val ENDS_WHEEL = setOf("D", "M", "U", "MT", MouseEvents.NAME, "S", "PG", "K", "Y", "T", "G", "FS", "FM")

    private class Injector {
        private val manager: Any
        private val inject: Method
        /** The PC's fingers down on each display (#739). */
        private val fingers = MultiTouch()
        /** The finger that follows the PC's wheel, under [fingers]' lock like them. */
        private val wheelFinger = WheelFinger()
        private var wheelWatch: java.util.concurrent.ScheduledFuture<*>? = null
        private val wheelTimer = java.util.concurrent.Executors.newSingleThreadScheduledExecutor { r ->
            Thread(r, "wheel-finger").apply { isDaemon = true }
        }
        private var lastGamepadButtons = 0
        /** The PC's mouse as a mouse (#1856), under [fingers]' lock like them. */
        private val mouse = MouseEvents()
        private val setActionButton: Method? = runCatching {
            MotionEvent::class.java.getMethod("setActionButton", Int::class.javaPrimitiveType)
        }.getOrNull()
        private val setDisplayId: Method? = runCatching {
            InputEvent::class.java.getMethod("setDisplayId", Int::class.javaPrimitiveType)
        }.getOrNull()
        private val getDisplayId: Method? = runCatching { InputEvent::class.java.getMethod("getDisplayId") }.getOrNull()
        private val inputDiag = InputDiag()
        @Volatile private var missingSetDisplayIdLogged = false
        @Volatile private var lastClipFailLogMs = 0L

        init {
            // Android 14 moved injection to InputManagerGlobal.
            val global = runCatching { Class.forName("android.hardware.input.InputManagerGlobal") }.getOrNull()
            val owner = global ?: Class.forName("android.hardware.input.InputManager")
            manager = checkNotNull(owner.getDeclaredMethod("getInstance").invoke(null)) { "InputManager instance is null" }
            inject = owner.getMethod("injectInputEvent", InputEvent::class.java, Int::class.javaPrimitiveType)
        }

        fun handle(full: String) {
            var line = full
            // The display the line is for (-1: the screen's own).
            var display = -1
            if (line.startsWith("@")) {
                val space = line.indexOf(' ')
                display = line.substring(1, space).toInt()
                line = line.substring(space + 1)
            }
            val parts = line.split(' ', limit = 2)
            val rest = parts.getOrElse(1) { "" }
            // The wheel's finger never stays down beside a tap, a key or anything else the PC does.
            if (parts[0] in ENDS_WHEEL) endWheel()
            when (parts[0]) {
                // The first finger, as ever; `MT` names another (#739).
                "D", "M", "U" -> MultiTouch.parseFirst(parts[0], rest)?.let { finger(display, it) }
                "MT" -> MultiTouch.parse(rest)?.let { finger(display, it) }
                MouseEvents.NAME -> MouseEvents.parse(rest)?.let { mouse(display, it) }
                VIEWER -> if (display < 0) fromViewer(rest)
                VIEWER_GONE -> if (display < 0) stopWatchingForHands()
                // The mirroring on this line's display ended: its fingers lift.
                "MX" -> liftFingers(display)
                "S" -> {
                    val (x, y, dx, dy) = rest.split(' ').map { it.toFloat() }
                    scroll(display, x, y, dx, dy)
                }
                "SF" -> WheelFinger.parse(rest)?.let { wheel(display, it) }
                "PG" -> PageSwipe.parse(rest)?.let { page(display, it) }
                "K" -> key(display, rest.toInt())
                "V" -> if (display < 0) stepVolumeTo(rest.toInt(), this)
                "Y" -> {
                    val (code, meta) = rest.split(' ').map { it.toInt() }
                    shortcut(display, code, meta)
                }
                "FS" -> if (display < 0) {
                    val (edge, y) = rest.split(' ')
                    reply(PointerFlow.start(edge, y.toFloat()))
                }
                "FM" -> {
                    val (dx, dy, buttons, wheel) = rest.split(' ').map { it.toInt() }
                    PointerFlow.move(dx, dy, buttons, wheel)
                }
                "FW" -> {
                    val out = controlOut
                    if (out != null) {
                        PointerFlow.whereAsync { answer ->
                            if (controlOut === out) {
                                runCatching {
                                    synchronized(out) {
                                        out.write(answer + "\n")
                                        out.flush()
                                    }
                                }
                            }
                        }
                    }
                }
                "FX" -> PointerFlow.stop()
                "T" -> type(display, rest)
                "G" -> gamepad(display, rest)
                // The Play build doesn't write the phone's messages as the shell: not read,
                // unread or deleted.
                "R" -> if (display < 0 && !app.nectarlink.android.BuildConfig.PLAY) {
                    rest.trim().toLongOrNull()?.takeIf { it > 0 }?.let { markSmsRead(it) }
                }
                // `SU <seq> sms|mms <id>`: mark a received message unread.
                "SU" -> if (display < 0 && !app.nectarlink.android.BuildConfig.PLAY) {
                    parseSmsUnreadRequest(rest)?.let { markSmsUnread(it.seq, it.mms, it.id) }
                }
                // `SD <seq> <thread> @<ms>|<sms:1,mms:2...>`: delete a conversation up to a date, or some of its messages.
                "SD" -> if (display < 0 && !app.nectarlink.android.BuildConfig.PLAY) {
                    parseSmsDeleteRequest(rest)?.let { deleteSms(it.seq, it.thread, it.target) }
                }
                "B" -> {
                    val took = if (display < 0) {
                        setClipboard(rest)
                    } else {
                        // For an app window's paste: the clipboard of the device its display is on.
                        VirtualDevice.deviceIdOf(display)?.let { setClipboard(rest, it) } ?: setClipboard(rest)
                    }
                    if (!took) {
                        val now = SystemClock.uptimeMillis()
                        if (now - lastClipFailLogMs >= InputDiag.REPEAT_FAILURE_MS) {
                            lastClipFailLogMs = now
                            diag("clipboard write for display ${if (display >= 0) display else 0} did not take")
                        }
                    }
                }
                // `BW <seq> <what B takes>`: the phone's clipboard, saying how it went (`SW <seq> ok|fail`),
                // so the app writes it itself when this didn't take (#1049).
                "BW" -> if (display < 0) parseClipboardWrite(rest)?.let { (seq, clip) ->
                    reply("SW $seq ${if (setClipboard(clip)) "ok" else "fail"}")
                }
                // `BR <seq>`: read the phone's current clipboard once (`CR\t<seq>\t...`, #1315).
                "BR" -> if (display < 0) parseClipboardRead(rest)?.let { seq -> readClipboardOnce(seq) }
                "X" -> if (display < 0) clearClipboard(rest)
                "W" -> if (display < 0) watchClipboard(rest.trim() != "0")
                WATCHDOG -> if (display < 0) setWatchdogArmed(rest.trim() != "0")
                STAY_AWAKE -> if (display < 0) keepUnfrozen.want(parseStayAwake(rest))
            }
        }

        /** [line] from a phone or tablet that sees this screen. */
        private fun fromViewer(line: String) {
            // Only what a viewer sends: fingers, keys and text, on the phone's own screen.
            if (line.substringBefore(' ') !in VIEWER_LINES) return
            watchForHands()
            if (GuardedScreens.matters(line)) {
                if (guardedInFront()) {
                    liftFingers(-1)
                    reply(VIEWER_REFUSED)
                    return
                }
                // Lines can wait here: the app's windows feel the touch when it's played.
                if (viewerWatch == null) reply(VIEWER_PLAYS)
            }
            handle(line)
        }

        /** A line back to the app, on the connection that asked. */
        private fun reply(line: String) {
            val out = controlOut ?: return
            synchronized(out) {
                out.write(line + "\n")
                out.flush()
            }
        }

        private fun eventKind(event: InputEvent): String = when (event) {
            is KeyEvent -> "key"
            is MotionEvent -> when {
                event.actionMasked == MotionEvent.ACTION_SCROLL -> "scroll"
                event.isFromSource(InputDevice.SOURCE_JOYSTICK) -> "gamepad"
                event.isFromSource(InputDevice.SOURCE_MOUSE) -> "mouse"
                else -> "touch"
            }
            else -> "event"
        }

        private fun send(display: Int, event: InputEvent) {
            if (display > 0 && event is MotionEvent &&
                WindowWake.startsInput(event.actionMasked, event.isFromSource(InputDevice.SOURCE_JOYSTICK))
            ) {
                wakeBeforeInput(display)
                undimBeforeInput(display)
            }
            val targetDisplay = if (display >= 0) display else 0
            val kind = eventKind(event)
            val now = SystemClock.uptimeMillis()
            if (display >= 0) {
                val setter = setDisplayId
                if (setter != null) {
                    setter.invoke(event, display)
                } else if (!missingSetDisplayIdLogged) {
                    missingSetDisplayIdLogged = true
                    diag("InputEvent.setDisplayId unavailable on sdk=${android.os.Build.VERSION.SDK_INT}")
                }
            }
            val eventDisplay = if (display >= 0) runCatching { getDisplayId?.invoke(event) as? Int }.getOrNull() else null
            // 0: asynchronous; the app doesn't wait for the target app.
            try {
                val injected = (inject.invoke(manager, event, 0) as? Boolean) != false
                inputDiag.recordResult(targetDisplay, kind, injected, setDisplayId != null, eventDisplay, now)?.let(::diag)
            } catch (e: java.lang.reflect.InvocationTargetException) {
                val cause = InputDiag.unwrapCause(e)
                // Xiaomi, Redmi and POCO refuse it until USB debugging
                // (Security settings) is on: the app tells the PC what to do.
                if (cause is SecurityException) reportInputBlocked()
                inputDiag.recordFailure(targetDisplay, kind, cause, now)?.let(::diag)
                throw e
            }
        }

        private fun finger(display: Int, line: MultiTouch.Line) = synchronized(fingers) {
            val now = SystemClock.uptimeMillis()
            if (line.action == MultiTouch.DOWN) leaveMouse(display, now)
            fingers.handle(display, line, now).forEach { inject(display, it, now) }
        }

        /**
         * Lifts the PC's fingers on [on] (-1: the screen), or on every display when null, and
         * takes its mouse away with any button it holds.
         */
        fun liftFingers(on: Int?) = synchronized(fingers) {
            endWheel()
            val now = SystemClock.uptimeMillis()
            for ((display, step) in fingers.liftAll(on)) inject(display, step, now)
            leaveMouse(on, now)
        }

        /**
         * The PC's mouse as a mouse. Beside a finger still down it only waits, unless it presses:
         * Android takes one of the two at a time, and the finger is what's left over then.
         */
        private fun mouse(display: Int, line: MouseEvents.Line) = synchronized(fingers) {
            if (fingers.anyDown(display)) {
                if (line.buttons == 0) return@synchronized
                liftFingers(display)
            }
            val now = SystemClock.uptimeMillis()
            mouse.handle(display, line, now).forEach { inject(display, it, now) }
        }

        private fun leaveMouse(display: Int?, now: Long) {
            for ((on, step) in mouse.leave(display, now)) inject(on, step, now)
        }

        private fun inject(display: Int, step: MouseEvents.Step, now: Long) {
            val properties = arrayOf(MotionEvent.PointerProperties().apply { id = 0; toolType = MotionEvent.TOOL_TYPE_MOUSE })
            val coords = arrayOf(
                MotionEvent.PointerCoords().apply {
                    x = step.x
                    y = step.y
                    pressure = if (step.buttonState != 0) 1f else 0f
                    size = 1f
                    // Wheel down is a negative vertical scroll on Android.
                    setAxisValue(MotionEvent.AXIS_VSCROLL, -step.dy)
                    setAxisValue(MotionEvent.AXIS_HSCROLL, step.dx)
                },
            )
            val event = MotionEvent.obtain(
                step.downTime, now, step.action, 1, properties, coords, 0, step.buttonState, 1f, 1f, 0, 0,
                InputDevice.SOURCE_MOUSE, 0,
            )
            try {
                if (step.actionButton != 0) {
                    // Android refuses a button's event that doesn't say which: the press itself still goes.
                    val setter = setActionButton ?: return
                    setter.invoke(event, step.actionButton)
                }
                send(display, event)
            } finally {
                event.recycle()
            }
        }

        /**
         * A page as one finger's swipe, start to end: what the PC sends next
         * waits for it, so the mouse can't cut it short. A finger still down
         * from before lifts first, or this one would be the second of a pinch.
         */
        private fun page(display: Int, swipe: PageSwipe) {
            liftFingers(display)
            swipe.play(now = SystemClock::uptimeMillis, sleep = Thread::sleep) { action, x, y ->
                finger(display, MultiTouch.Line(0, action, x, y))
            }
        }

        /**
         * The wheel as a finger that follows it. Beside a finger the PC holds down
         * it would be the second of a pinch, so then it's the wheel as it is.
         */
        private fun wheel(display: Int, turn: WheelFinger.Turn) = synchronized(fingers) {
            if (fingers.anyDown(display)) {
                endWheel()
                scroll(display, turn.x, turn.y, turn.dx, turn.dy)
            } else {
                try {
                    val now = SystemClock.uptimeMillis()
                    wheelFinger.turn(display, turn, now).forEach { inject(it.display, it.step, now) }
                } finally {
                    watchWheel()
                }
            }
        }

        /** A failure here holds up nothing that comes after it. */
        private fun endWheel() = synchronized(fingers) {
            val now = SystemClock.uptimeMillis()
            playWheel(wheelFinger.end(), now)
        }

        private fun playWheel(steps: List<WheelFinger.Out>, now: Long) {
            runCatching { steps.forEach { inject(it.display, it.step, now) } }
                .onFailure { System.err.println("the wheel's finger: ${InputDiag.unwrapCause(it)}") }
        }

        /** Looks after the wheel's finger again when it's due, for as long as there is one. */
        private fun watchWheel(): Unit = synchronized(fingers) {
            wheelWatch?.cancel(false)
            val at = wheelFinger.nextAt
            wheelWatch = at?.let {
                wheelTimer.schedule({
                    synchronized(fingers) {
                        val now = SystemClock.uptimeMillis()
                        playWheel(wheelFinger.due(now), now)
                        watchWheel()
                    }
                }, (it - SystemClock.uptimeMillis()).coerceAtLeast(1), java.util.concurrent.TimeUnit.MILLISECONDS)
            }
        }

        private fun inject(display: Int, step: MultiTouch.Step, now: Long) {
            val lifting = when (step.actionMasked) {
                MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> step.actionIndex
                else -> -1
            }
            // Fingers, as a real touch has: a launcher's double tap, say, can look for one.
            val properties = Array(step.fingers.size) { i ->
                MotionEvent.PointerProperties().apply {
                    id = step.fingers[i].id
                    toolType = MotionEvent.TOOL_TYPE_FINGER
                }
            }
            val coords = Array(step.fingers.size) { i ->
                MotionEvent.PointerCoords().apply {
                    x = step.fingers[i].x
                    y = step.fingers[i].y
                    pressure = if (i == lifting) 0f else 1f
                    size = 1f
                }
            }
            val event = MotionEvent.obtain(
                step.downTime, now, step.action, step.fingers.size, properties, coords, 0, 0, 1f, 1f, 0, 0,
                InputDevice.SOURCE_TOUCHSCREEN, 0,
            )
            try {
                send(display, event)
            } finally {
                event.recycle()
            }
        }

        private fun scroll(display: Int, x: Float, y: Float, dx: Float, dy: Float) {
            val now = SystemClock.uptimeMillis()
            val properties = arrayOf(MotionEvent.PointerProperties().apply { id = 0; toolType = MotionEvent.TOOL_TYPE_MOUSE })
            val coords = arrayOf(
                MotionEvent.PointerCoords().apply {
                    this.x = x
                    this.y = y
                    // Wheel down is a negative vertical scroll on Android.
                    setAxisValue(MotionEvent.AXIS_VSCROLL, -dy)
                    setAxisValue(MotionEvent.AXIS_HSCROLL, dx)
                },
            )
            val event = MotionEvent.obtain(
                now, now, MotionEvent.ACTION_SCROLL, 1, properties, coords, 0, 0, 1f, 1f, 0, 0, InputDevice.SOURCE_MOUSE, 0,
            )
            send(display, event)
            event.recycle()
        }

        /** Presses [code] on the phone's own screen, whatever else is being sent where. */
        fun pressKey(code: Int) = key(-1, code)

        private fun key(display: Int, code: Int) {
            // Injected, not through a virtual keyboard: adding one changes the phone's
            // configuration, which restarts apps that don't handle that (Snapchat).
            val now = SystemClock.uptimeMillis()
            for (action in intArrayOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP)) {
                send(display, KeyEvent(now, now, action, code, 0, 0, KeyCharacterMap.VIRTUAL_KEYBOARD, 0, 0, InputDevice.SOURCE_KEYBOARD))
            }
        }

        /**
         * A key with modifiers (`Y <code> <meta>`), Ctrl+A say. A helper from
         * before this ignores the line.
         */
        private fun shortcut(display: Int, code: Int, meta: Int) {
            val now = SystemClock.uptimeMillis()
            for (action in intArrayOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP)) {
                send(display, KeyEvent(now, now, action, code, 0, meta, KeyCharacterMap.VIRTUAL_KEYBOARD, 0, 0, InputDevice.SOURCE_KEYBOARD))
            }
        }

        private fun type(display: Int, text: String) {
            val map = KeyCharacterMap.load(KeyCharacterMap.VIRTUAL_KEYBOARD)
            // What the keyboard map can't type (most non-Latin letters, emoji) is skipped.
            for (c in text) {
                map.getEvents(charArrayOf(c))?.forEach { send(display, it) }
            }
        }

        /**
         * Forwards a PC gamepad state (`G <buttons> <lx> <ly> <rx> <ry> <lt> <rt>`)
         * through `/dev/uhid` when writable and injects Android gamepad/joystick
         * events (`SOURCE_GAMEPAD` + `SOURCE_JOYSTICK`).
         */
        private fun gamepad(display: Int, rest: String) {
            val tokens = rest.trim().split(' ')
            if (tokens.size < 7) return
            val buttons = tokens[0].toIntOrNull() ?: return
            val lx = tokens[1].toIntOrNull() ?: return
            val ly = tokens[2].toIntOrNull() ?: return
            val rx = tokens[3].toIntOrNull() ?: return
            val ry = tokens[4].toIntOrNull() ?: return
            val lt = tokens[5].toIntOrNull() ?: return
            val rt = tokens[6].toIntOrNull() ?: return

            if (display < 0 && UhidBridge.sendGamepadReport(buttons, lx, ly, rx, ry, lt, rt)) {
                lastGamepadButtons = buttons
                return
            }

            val now = SystemClock.uptimeMillis()
            val changed = buttons xor lastGamepadButtons
            lastGamepadButtons = buttons

            for ((mask, keyCode) in GamepadMapping.KEYCODES) {
                if ((changed and mask) != 0) {
                    val action = if ((buttons and mask) != 0) KeyEvent.ACTION_DOWN else KeyEvent.ACTION_UP
                    send(
                        display,
                        KeyEvent(
                            now,
                            now,
                            action,
                            keyCode,
                            0,
                            0,
                            KeyCharacterMap.VIRTUAL_KEYBOARD,
                            0,
                            0,
                            InputDevice.SOURCE_GAMEPAD or InputDevice.SOURCE_DPAD,
                        ),
                    )
                }
            }

            fun normAxis(v: Int): Float = (v.coerceIn(-32767, 32767) / 32767f)
            fun normTrigger(v: Int): Float = (v.coerceIn(0, 255) / 255f)
            val (hatX, hatY) = GamepadMapping.hatAxes(buttons)

            val properties = arrayOf(
                MotionEvent.PointerProperties().apply {
                    id = 0
                    toolType = MotionEvent.TOOL_TYPE_UNKNOWN
                },
            )
            val coords = arrayOf(
                MotionEvent.PointerCoords().apply {
                    setAxisValue(MotionEvent.AXIS_X, normAxis(lx))
                    setAxisValue(MotionEvent.AXIS_Y, normAxis(GamepadMapping.stickY(ly)))
                    setAxisValue(MotionEvent.AXIS_Z, normAxis(rx))
                    setAxisValue(MotionEvent.AXIS_RZ, normAxis(GamepadMapping.stickY(ry)))
                    setAxisValue(MotionEvent.AXIS_LTRIGGER, normTrigger(lt))
                    setAxisValue(MotionEvent.AXIS_RTRIGGER, normTrigger(rt))
                    setAxisValue(MotionEvent.AXIS_HAT_X, hatX.toFloat())
                    setAxisValue(MotionEvent.AXIS_HAT_Y, hatY.toFloat())
                },
            )
            val motion = MotionEvent.obtain(
                now,
                now,
                MotionEvent.ACTION_MOVE,
                1,
                properties,
                coords,
                0,
                0,
                1f,
                1f,
                0,
                0,
                InputDevice.SOURCE_JOYSTICK or InputDevice.SOURCE_GAMEPAD,
                0,
            )
            send(display, motion)
            motion.recycle()
        }

        /**
         * Runs the commands [build] makes (from the mode the SMS write app-op had) as the one
         * change the phone's messages take from the shell. The phone's messages only take writes
         * from the default SMS app, and drop the shell's silently while its SMS write app-op is
         * `ignore` (the default): allowed for the one change, then back to the mode it had, even
         * when a command fails. One at a time. False when a command couldn't be run.
         */
        private fun writeSms(build: (String) -> List<Array<String>>): Boolean = synchronized(smsReadLock) {
            // A mode that can't be read is put back as `default`, as it
            // is unless something changed it.
            val previous = capture(arrayOf("appops", "get", "com.android.shell", "WRITE_SMS"))?.let(::parseAppOpMode) ?: "default"
            val commands = build(previous)
            var ran = true
            try {
                for (cmd in commands.dropLast(1)) {
                    ran = runCatching { Runtime.getRuntime().exec(cmd).waitFor() }.isSuccess && ran
                }
            } finally {
                runCatching { Runtime.getRuntime().exec(commands.last()).waitFor() }
            }
            ran
        }

        /** What a command prints (errors too), or null when it can't be run. */
        private fun capture(cmd: Array<String>): String? = runCatching {
            val proc = ProcessBuilder(*cmd).redirectErrorStream(true).start()
            val out = proc.inputStream.bufferedReader().readText()
            proc.waitFor()
            out
        }.getOrNull()

        /**
         * Marks a conversation's received texts read, off this thread, which carries input.
         */
        private fun markSmsRead(thread: Long) {
            Thread { writeSms { previous -> smsReadCommands(thread, previous) } }.start()
        }

        /**
         * Marks one received message unread, and tells the app how it went (`SW <seq> ok|fail`):
         * ok only when the message reads back unread, because the phone's messages ignore a
         * write they don't take without saying so.
         */
        private fun markSmsUnread(seq: Long, mms: Boolean, id: Long) {
            Thread {
                val ok = writeSms { previous -> smsUnreadCommands(mms, id, previous) } &&
                    capture(smsUnreadCheck(mms, id))?.let(::parseReadFlag) == 0
                reply("SW $seq ${if (ok) "ok" else "fail"}")
            }.start()
        }

        /**
         * Deletes a conversation up to a date, or some of its messages, and tells the app how it
         * went (`SW <seq> ok|fail`): ok only when nothing of it reads back.
         */
        private fun deleteSms(seq: Long, thread: Long, target: SmsDeleteTarget) {
            Thread {
                val ok = writeSms { previous -> smsDeleteCommands(thread, target, previous) } &&
                    smsDeleteChecks(thread, target).all { capture(it)?.let(::parseRowCount) == 0 }
                reply("SW $seq ${if (ok) "ok" else "fail"}")
            }.start()
        }

    }

    /**
     * Kernel `/dev/uhid` bridge for registering a virtual USB HID gamepad in
     * the `shell` user context (which belongs to GID `uhid` / `input` on stock
     * Android). Falls back gracefully to
     * `InputManager.injectInputEvent` if `/dev/uhid` is restricted by SELinux.
     */
    private object UhidBridge {
        private const val UHID_DESTROY = 1
        private const val UHID_CREATE2 = 11
        private const val UHID_INPUT2 = 12
        private const val UHID_EVENT_SIZE = 4380
        private const val BUS_USB = 0x03
        private const val GAMEPAD_UNUSED_MS = 60_000L
        private const val GAMEPAD_CHECK_MS = 10_000L

        // 13-byte HID gamepad report (see GamepadMapping for the button order):
        // [buttonsLo, buttonsHi, hat (low 4 bits), lxLo, lxHi, lyLo, lyHi, rxLo, rxHi, ryLo, ryHi, lt, rt]
        private val GAMEPAD_RD = byteArrayOf(
            0x05, 0x01, // Usage Page (Generic Desktop)
            0x09, 0x05, // Usage (Game Pad)
            0xA1.toByte(), 0x01, // Collection (Application)
            0x05, 0x09, //   Usage Page (Button)
            0x19, 0x01, //   Usage Minimum (Button 1)
            0x29, 0x10, //   Usage Maximum (Button 16)
            0x15, 0x00, //   Logical Minimum (0)
            0x25, 0x01, //   Logical Maximum (1)
            0x75, 0x01, //   Report Size (1)
            0x95.toByte(), 0x10, //   Report Count (16)
            0x81.toByte(), 0x02, //   Input (Data, Variable, Absolute)
            0x05, 0x01, //   Usage Page (Generic Desktop)
            0x09, 0x39, //   Usage (Hat switch)
            0x15, 0x00, //   Logical Minimum (0)
            0x25, 0x07, //   Logical Maximum (7)
            0x35, 0x00, //   Physical Minimum (0)
            0x46, 0x3B, 0x01, // Physical Maximum (315)
            0x65, 0x14, //   Unit (degrees)
            0x75, 0x04, //   Report Size (4)
            0x95.toByte(), 0x01, //   Report Count (1)
            0x81.toByte(), 0x42, //   Input (Data, Variable, Absolute, Null state)
            0x65, 0x00, //   Unit (none)
            0x45, 0x00, //   Physical Maximum (0)
            0x75, 0x04, //   Report Size (4)
            0x95.toByte(), 0x01, //   Report Count (1)
            0x81.toByte(), 0x03, //   Input (Constant): padding
            0x09, 0x30, //   Usage (X)
            0x09, 0x31, //   Usage (Y)
            0x09, 0x32, //   Usage (Z)
            0x09, 0x35, //   Usage (Rz)
            0x16, 0x01, 0x80.toByte(), // Logical Minimum (-32767)
            0x26, 0xFF.toByte(), 0x7F, // Logical Maximum (32767)
            0x75, 0x10, //   Report Size (16)
            0x95.toByte(), 0x04, //   Report Count (4)
            0x81.toByte(), 0x02, //   Input (Data, Variable, Absolute)
            0x05, 0x02, //   Usage Page (Simulation Controls)
            0x09, 0xC5.toByte(), // Usage (Brake / LT)
            0x09, 0xC4.toByte(), // Usage (Accelerator / RT)
            0x15, 0x00, //   Logical Minimum (0)
            0x26, 0xFF.toByte(), 0x00, // Logical Maximum (255)
            0x75, 0x08, //   Report Size (8)
            0x95.toByte(), 0x02, //   Report Count (2)
            0x81.toByte(), 0x02, //   Input (Data, Variable, Absolute)
            0xC0.toByte(), // End Collection
        )

        @Volatile private var gamepadFd: java.io.RandomAccessFile? = null
        @Volatile private var gamepadAttempted = false
        /** When the last state came, and whether it had nothing held or tilted. */
        private var lastReportAt = 0L
        private var atRest = true

        private fun openDevice(name: String, product: Int, rd: ByteArray): java.io.RandomAccessFile? = runCatching {
            val raf = java.io.RandomAccessFile("/dev/uhid", "rw")
            val buf = java.nio.ByteBuffer.allocate(UHID_EVENT_SIZE).order(java.nio.ByteOrder.LITTLE_ENDIAN)
            buf.putInt(UHID_CREATE2)
            val nameBytes = name.toByteArray(Charsets.UTF_8)
            buf.position(4)
            buf.put(nameBytes, 0, minOf(nameBytes.size, 127))
            val physBytes = "nectarlink/uhid".toByteArray(Charsets.UTF_8)
            buf.position(4 + 128)
            buf.put(physBytes, 0, minOf(physBytes.size, 63))
            val uniqBytes = "nectarlink-$product".toByteArray(Charsets.UTF_8)
            buf.position(4 + 128 + 64)
            buf.put(uniqBytes, 0, minOf(uniqBytes.size, 63))
            buf.position(4 + 128 + 64 + 64)
            buf.putShort(rd.size.toShort())
            buf.putShort(BUS_USB.toShort())
            buf.putInt(0x18D1) // Google vendor ID
            buf.putInt(product)
            buf.putInt(1)
            buf.putInt(0)
            buf.put(rd)
            raf.write(buf.array())
            raf
        }.getOrNull()

        private fun writeInputReport(raf: java.io.RandomAccessFile, report: ByteArray): Boolean = runCatching {
            val buf = java.nio.ByteBuffer.allocate(4 + 2 + report.size).order(java.nio.ByteOrder.LITTLE_ENDIAN)
            buf.putInt(UHID_INPUT2)
            buf.putShort(report.size.toShort())
            buf.put(report)
            raf.write(buf.array())
            true
        }.getOrDefault(false)

        private fun destroy(fd: java.io.RandomAccessFile) {
            runCatching {
                val buf = java.nio.ByteBuffer.allocate(4).order(java.nio.ByteOrder.LITTLE_ENDIAN)
                buf.putInt(UHID_DESTROY)
                fd.write(buf.array())
                fd.close()
            }
        }

        @Synchronized
        fun sendGamepadReport(buttons: Int, lx: Int, ly: Int, rx: Int, ry: Int, lt: Int, rt: Int): Boolean {
            if (!gamepadAttempted) {
                gamepadAttempted = true
                gamepadFd = openDevice("NectarLink Virtual Gamepad", 0x4EE8, GAMEPAD_RD)
                if (gamepadFd != null) removeWhenUnused()
            }
            val fd = gamepadFd ?: return false
            val report = java.nio.ByteBuffer.allocate(13).order(java.nio.ByteOrder.LITTLE_ENDIAN).apply {
                putShort(GamepadMapping.hidButtons(buttons).toShort())
                put(GamepadMapping.hat(buttons).toByte())
                putShort(lx.coerceIn(-32767, 32767).toShort())
                putShort(GamepadMapping.stickY(ly).toShort())
                putShort(rx.coerceIn(-32767, 32767).toShort())
                putShort(GamepadMapping.stickY(ry).toShort())
                put(lt.coerceIn(0, 255).toByte())
                put(rt.coerceIn(0, 255).toByte())
            }.array()
            lastReportAt = SystemClock.uptimeMillis()
            atRest = buttons == 0 && lx == 0 && ly == 0 && rx == 0 && ry == 0 && lt == 0 && rt == 0
            return writeInputReport(fd, report)
        }

        /**
         * Takes the gamepad off the phone after a minute without use, or games go on
         * showing a controller's buttons. The next state from the PC adds it again.
         */
        private fun removeWhenUnused() {
            lastReportAt = SystemClock.uptimeMillis()
            val mine = gamepadFd
            thread(isDaemon = true, name = "gamepad-unused") {
                while (true) {
                    Thread.sleep(GAMEPAD_CHECK_MS)
                    synchronized(this@UhidBridge) {
                        if (gamepadFd !== mine) return@thread
                        if (atRest && SystemClock.uptimeMillis() - lastReportAt >= GAMEPAD_UNUSED_MS) {
                            closeGamepad()
                            return@thread
                        }
                    }
                }
            }
        }

        private fun closeGamepad() {
            gamepadFd?.let(::destroy)
            gamepadFd = null
            // The app comes back, or the PC's gamepad is used again: tried again then.
            gamepadAttempted = false
        }

        @Synchronized
        fun closeAll() {
            closeGamepad()
            closeMouse()
        }

        // 4-byte relative mouse: [buttons (3 bits), dx, dy, wheel].
        private val MOUSE_RD = byteArrayOf(
            0x05, 0x01, // Usage Page (Generic Desktop)
            0x09, 0x02, // Usage (Mouse)
            0xA1.toByte(), 0x01, // Collection (Application)
            0x09, 0x01, //   Usage (Pointer)
            0xA1.toByte(), 0x00, //   Collection (Physical)
            0x05, 0x09, //     Usage Page (Button)
            0x19, 0x01, //     Usage Minimum (1)
            0x29, 0x03, //     Usage Maximum (3)
            0x15, 0x00, //     Logical Minimum (0)
            0x25, 0x01, //     Logical Maximum (1)
            0x95.toByte(), 0x03, //     Report Count (3)
            0x75, 0x01, //     Report Size (1)
            0x81.toByte(), 0x02, //     Input (Data, Variable, Absolute)
            0x95.toByte(), 0x01, //     Report Count (1)
            0x75, 0x05, //     Report Size (5)
            0x81.toByte(), 0x03, //     Input (Constant)
            0x05, 0x01, //     Usage Page (Generic Desktop)
            0x09, 0x30, //     Usage (X)
            0x09, 0x31, //     Usage (Y)
            0x09, 0x38, //     Usage (Wheel)
            0x15, 0x81.toByte(), //     Logical Minimum (-127)
            0x25, 0x7F, //     Logical Maximum (127)
            0x75, 0x08, //     Report Size (8)
            0x95.toByte(), 0x03, //     Report Count (3)
            0x81.toByte(), 0x06, //     Input (Data, Variable, Relative)
            0xC0.toByte(), //   End Collection
            0xC0.toByte(), // End Collection
        )

        /** The device name, to find its pointer in `dumpsys input`. */
        const val MOUSE_NAME = "NectarLink Virtual Mouse"

        @Volatile private var mouseFd: java.io.RandomAccessFile? = null

        /** Whether the virtual mouse is there already. */
        val hasMouse: Boolean get() = mouseFd != null

        @Synchronized
        fun openMouse(): Boolean {
            if (mouseFd == null) mouseFd = openDevice(MOUSE_NAME, 0x4EE9, MOUSE_RD)
            return mouseFd != null
        }

        /** Paces the virtual mouse's reports so none are dropped on the way to Android. */
        private val mousePacer = ReportPacer()

        /** Moves by ([dx], [dy]) counts with [buttons] held, in reports of at most 127 each way. */
        @Synchronized
        fun mouse(dx: Int, dy: Int, buttons: Int, wheel: Int): Boolean {
            val fd = mouseFd ?: return false
            var x = dx
            var y = dy
            var w = wheel
            do {
                val sx = x.coerceIn(-127, 127)
                val sy = y.coerceIn(-127, 127)
                val sw = w.coerceIn(-127, 127)
                val report = byteArrayOf((buttons and 0x07).toByte(), sx.toByte(), sy.toByte(), sw.toByte())
                val wait = mousePacer.delayFor(System.nanoTime())
                if (wait > 0) Thread.sleep(wait / 1_000_000, (wait % 1_000_000).toInt())
                if (!writeInputReport(fd, report)) return false
                mousePacer.wrote(System.nanoTime())
                x -= sx
                y -= sy
                w -= sw
            } while (x != 0 || y != 0 || w != 0)
            return true
        }

        @Synchronized
        fun closeMouse() {
            mouseFd?.let(::destroy)
            mouseFd = null
        }
    }
    /**
     * The PC's mouse on the phone (#107): a virtual USB mouse, so Android
     * draws its own pointer. Android speeds a mouse up with how fast it moves,
     * so the PC couldn't tell where the pointer is; while the PC's mouse is
     * here, pointer acceleration is off (Android 16+'s
     * `mouse_pointer_acceleration_enabled`, given back after, also after the
     * helper stopped), and a count then moves the pointer a fixed distance,
     * measured once at the start. Android 15 has no such switch: there
     * [MouseBallistics] sends fewer counts as Android speeds them up (#1225).
     *
     * Lines: `FS <left|right|top|bottom> <0..1 along it>` starts, answered `FI <width> <height>
     * <pixels per count>` (zeros if it couldn't); `FM <dx> <dy> <buttons>
     * <wheel>` moves; `FW` is answered `FP <x> <y>` (-1 when unknown); `FX`
     * stops.
     */
    private object PointerFlow {
        private const val ACCELERATION = "mouse_pointer_acceleration_enabled"
        private val saved = java.io.File("/data/local/tmp/nectarlink-pointer-acceleration")
        // The main display's viewport: input devices without a display list
        // empty frames first.
        private val FRAME = Regex("""displayId=0,[^\n]*?logicalFrame=\[0, 0, (\d+), (\d+)\]""")

        /** Android 15's speeding up, undone while the PC's mouse is here; null elsewhere. */
        private var ballistics: MouseBallistics? = null
        /** Counts at rest the pointer still owes the PC, short of a whole count. */
        private var owedX = 0f
        private var owedY = 0f
        private var buttonsSent = 0

        /** Reports one move may send at most; past that, the rest is dropped rather than lag. */
        private const val MAX_REPORTS = 64
        /** Longer still than this, Android takes the pointer to have stopped: its next count moves at rest. */
        private const val AT_REST_MS = 45L
        /** Time for Android to take the last reports in before `dumpsys input` says where the pointer is. */
        private const val SETTLE_MS = 40L
        /** A new device may miss its first reports while Android adds it: it gets this long, or until it's listed. */
        private const val ADD_MS = 400L
        private const val ADD_CHECK_MS = 20L
        /** Android 14 and older have no switch for the acceleration, so there's nothing to turn off or give back. */
        private val HAS_ACCELERATION_SWITCH =
            android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.VANILLA_ICE_CREAM

        /**
         * What the last start measured, for a screen of [width] by [height]
         * at `pointer_speed` [speed]: pixels a count, Android 15's curve, and
         * whether the phone can say where its pointer is. With these known,
         * the pointer goes straight to where the PC's mouse came in.
         */
        private data class Measured(
            val speed: Int,
            val width: Int,
            val height: Int,
            val scale: Float,
            val curve: MouseBallistics.Curve?,
            val canSay: Boolean,
        )

        /** How long a single `dumpsys input` call may run before it is aborted. */
        private const val DUMP_INPUT_TIMEOUT_MS = 2_000L

        @Volatile private var measured: Measured? = null
        /** The number Android gave the last virtual mouse it listed. */
        private var lastMouseId: String? = null
        private val whereExecutor = java.util.concurrent.Executors.newSingleThreadExecutor { r ->
            Thread(r, "pointer-where").apply { isDaemon = true }
        }
        private val whereRunner = PointerWhereRunner(::where, whereExecutor)

        @Synchronized
        fun start(edge: String, y: Float): String {
            val facing = FacingEdge.parse(edge) ?: return "FI 0 0 0"
            whereRunner.cancel()
            ballistics = null
            owedX = 0f
            owedY = 0f
            buttonsSent = 0
            // Each of these runs a program, slow on some phones, so they run
            // while Android adds the mouse: the PC waits for the answer (#1411).
            var speed = 0
            val reading = thread(name = "pointer-settings") {
                if (HAS_ACCELERATION_SWITCH) {
                    saveAcceleration()
                    settings("put", ACCELERATION, "0")
                }
                speed = pointerSpeed()
            }
            val added = !UhidBridge.hasMouse
            if (!UhidBridge.openMouse()) {
                reading.join()
                restoreAcceleration()
                return "FI 0 0 0"
            }
            val size = screenOnceAdded(added)
            reading.join()
            if (size == null) {
                stop()
                return "FI 0 0 0"
            }
            // Android takes the device and the setting in just after it says so.
            Thread.sleep(SETTLE_MS)
            val (width, height) = size
            // The screen as that edge has it: across it, and along it.
            val across = facing.across(width, height)
            val length = facing.along(width, height)
            val target = PointerEntry.targetY(y, length)
            val top = PointerEntry.fromTop(target, length)
            val known = measured?.takeIf { it.speed == speed && it.width == width && it.height == height }
            // Into the corner of the edge facing the PC nearest where its
            // mouse came in, so the pointer first shows on that edge and
            // where it is is known without asking. (Not via the far corner:
            // the pointer would cross the screen before every handoff.)
            val corner = PointerEntry.toCorner(facing.first, top, across, length, known?.scale)
            val (cx, cy) = facing.turn(corner.first, corner.second)
            UhidBridge.mouse(cx, cy, 0, 0)
            // Where along the edge the pointer is now: in the corner, or at
            // the end of the probe the first time.
            val (m, from) = known?.let { it to PointerEntry.cornerY(top, length) }
                ?: measure(facing, speed, width, height, top)
                ?: run {
                    stop()
                    return "FI 0 0 0"
                }
            measured = m
            val evened = m.curve?.let(::MouseBallistics)
            // Along the edge to where the PC's mouse came in.
            along(facing.turn(0, PointerEntry.countsTo(from, target, m.scale)), evened)
            // Checked where Android can say: a report the phone lost, or a
            // count Android sped up, would leave the PC's reckoning off from
            // the first move.
            if (m.canSay) {
                Thread.sleep(SETTLE_MS)
                position()?.let { (px, py) ->
                    val (off, at) = facing.turn(px, py)
                    val (out, on) = PointerEntry.correction(off, at, facing.first, across, target, m.scale)
                    if (out != 0 || on != 0) along(facing.turn(out, on), evened)
                }
            }
            ballistics = evened
            return "FI $width $height ${m.scale}"
        }

        /**
         * Pixels a count moves the pointer, from a probe along the edge out of
         * the corner it was pushed into, and how far along it the pointer is after
         * it; null if it didn't move (the phone isn't taking the virtual mouse).
         */
        private fun measure(facing: FacingEdge, speed: Int, width: Int, height: Int, top: Boolean): Pair<Measured, Float>? {
            val length = facing.along(width, height)
            // At rest first: Android 15 tells its curves apart by a count at rest.
            Thread.sleep(80)
            val before = position()
            val probe = PointerEntry.probeCounts(top, length)
            val (probeX, probeY) = facing.turn(0, probe)
            UhidBridge.mouse(probeX, probeY, 0, 0)
            Thread.sleep(150)
            val after = position()
            // Android 13 and older list no mouse position in `dumpsys input`
            // (#107): there the scale is what the pointer speed setting gives,
            // and `FW` answers unknown, so the PC trusts its own count.
            if (after == null) {
                val scale = speedScale(speed)
                val at = PointerEntry.cornerY(top, length) + probe * scale
                return Measured(speed, width, height, scale, null, canSay = false) to at
            }
            val from = before?.let { facing.turn(it.first, it.second).second } ?: PointerEntry.cornerY(top, length)
            val at = facing.turn(after.first, after.second).second
            val scale = PointerEntry.scaleFrom(from, at, probe) ?: return null
            // Android 15 speeds the pointer up with no way to turn it off
            // (#1225): moves are evened out here instead, when its pointer
            // moved as one of its own curves says a count at rest does.
            val android15 = android.os.Build.VERSION.SDK_INT == android.os.Build.VERSION_CODES.VANILLA_ICE_CREAM
            val curve = if (android15) MouseBallistics.detect(scale, speed) else null
            return Measured(speed, width, height, scale, curve, canSay = true) to at
        }

        /** Moves by [counts], on Android 15 a report at a time at rest, so it goes exactly as far. */
        private fun along(counts: Pair<Int, Int>, evened: MouseBallistics?) {
            val (dx, dy) = counts
            if (evened == null) {
                UhidBridge.mouse(dx, dy, 0, 0)
                return
            }
            var x = dx
            var y = dy
            while (x != 0 || y != 0) {
                Thread.sleep(AT_REST_MS)
                val sx = x.coerceIn(-MouseBallistics.MAX_COUNTS, MouseBallistics.MAX_COUNTS)
                val sy = y.coerceIn(-MouseBallistics.MAX_COUNTS, MouseBallistics.MAX_COUNTS)
                UhidBridge.mouse(sx, sy, 0, 0)
                evened.sent(System.nanoTime(), sx, sy)
                x -= sx
                y -= sy
            }
        }

        @Synchronized
        fun move(dx: Int, dy: Int, buttons: Int, wheel: Int) {
            val evened = ballistics
            if (evened == null) {
                UhidBridge.mouse(dx, dy, buttons, wheel)
                return
            }
            owedX += dx
            owedY += dy
            var reports = 0
            while (reports < MAX_REPORTS) {
                val report = evened.next(System.nanoTime(), owedX, owedY) ?: break
                if (!UhidBridge.mouse(report.dx, report.dy, buttons, 0)) break
                owedX -= report.movedX
                owedY -= report.movedY
                reports++
            }
            if (reports == MAX_REPORTS) {
                owedX = 0f
                owedY = 0f
            }
            if (wheel != 0 || (reports == 0 && buttons != buttonsSent)) UhidBridge.mouse(0, 0, buttons, wheel)
            buttonsSent = buttons
        }

        fun where(): String = position()?.let { (x, y) -> "FP $x $y" } ?: PointerWhereRunner.UNKNOWN

        /** Answers a `FW` query off the input-injection thread so `FM` moves never stall (#1455). */
        fun whereAsync(reply: (String) -> Unit) {
            if (measured?.canSay == false) {
                reply(PointerWhereRunner.UNKNOWN)
                return
            }
            whereRunner.request(reply)
        }

        /**
         * Pixels per count from `pointer_speed` (-7 to 7), as Android's input
         * reader scales a mouse: 2^(speed / 4).
         */
        private fun speedScale(speed: Int): Float = Math.pow(2.0, speed / 4.0).toFloat()

        /** The pointer speed setting, -7 to 7. */
        private fun pointerSpeed(): Int = runCatching {
            val proc = Runtime.getRuntime().exec(arrayOf("settings", "get", "system", "pointer_speed"))
            proc.inputStream.bufferedReader().use { it.readText().trim() }.also { proc.waitFor() }.toInt()
        }.getOrDefault(0).coerceIn(-7, 7)

        @Synchronized
        fun stop() {
            whereRunner.cancel()
            ballistics = null
            UhidBridge.closeMouse()
            restoreAcceleration()
        }

        private fun saveAcceleration() {
            if (saved.exists()) return
            val now = runCatching {
                val proc = Runtime.getRuntime().exec(arrayOf("settings", "get", "system", ACCELERATION))
                proc.inputStream.bufferedReader().use { it.readText().trim() }.also { proc.waitFor() }
            }.getOrDefault("null")
            runCatching { saved.writeText(now) }
        }

        /** Gives the user's acceleration setting back, if it was changed. */
        fun restoreAcceleration() {
            val was = runCatching { saved.readText().trim() }.getOrNull() ?: return
            if (was == "null" || was.isEmpty()) settings("delete", ACCELERATION) else settings("put", ACCELERATION, was)
            saved.delete()
        }

        private fun settings(vararg args: String) {
            runCatching { Runtime.getRuntime().exec(arrayOf("settings", args[0], "system") + args.drop(1)).waitFor() }
        }

        private fun dumpInput(): String? = runCatching {
            val proc = ProcessBuilder("dumpsys", "input").redirectErrorStream(true).start()
            var output = ""
            val reader = thread(isDaemon = true, name = "dumpsys-input") {
                output = runCatching {
                    proc.inputStream.bufferedReader().use { it.readText() }
                }.getOrDefault("")
            }
            if (!proc.waitFor(DUMP_INPUT_TIMEOUT_MS, java.util.concurrent.TimeUnit.MILLISECONDS)) {
                proc.destroyForcibly()
                return@runCatching null
            }
            reader.join(500)
            if (proc.exitValue() == 0) output else null
        }.getOrNull()

        /**
         * The screen's size, once Android lists the virtual mouse ([added] just
         * now), so its reports are read. After [ADD_MS] it goes on without:
         * some phones may list it another way.
         */
        private fun screenOnceAdded(added: Boolean): Pair<Int, Int>? {
            val until = SystemClock.uptimeMillis() + ADD_MS
            var size: Pair<Int, Int>? = null
            var listed = false
            while (true) {
                val dump = dumpInput()
                if (dump != null) {
                    size = screen(dump) ?: size
                    val id = PointerPositionParser.deviceIds(dump, UhidBridge.MOUSE_NAME)
                        .lastOrNull { !added || it != lastMouseId }
                    if (id != null) {
                        lastMouseId = id
                        listed = true
                    }
                    if (listed && size != null) return size
                }
                val left = until - SystemClock.uptimeMillis()
                if (left <= 0) return size
                Thread.sleep(minOf(left, ADD_CHECK_MS))
            }
        }

        /** The screen's size as the pointer sees it (turned with the phone). */
        private fun screen(dump: String): Pair<Int, Int>? =
            FRAME.findAll(dump)
                .map { it.groupValues[1].toInt() to it.groupValues[2].toInt() }
                .firstOrNull { (w, h) -> w > 0 && h > 0 }

        /** Where the virtual mouse's pointer is, from `dumpsys input`. */
        private fun position(): Pair<Float, Float>? {
            val dump = dumpInput() ?: return null
            return PointerPositionParser.parse(dump, UhidBridge.MOUSE_NAME)
        }
    }
}
