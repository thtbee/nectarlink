// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.annotation.SuppressLint
import android.os.Build
import android.os.Bundle
import android.os.IBinder
import android.os.Parcel
import android.os.ParcelFileDescriptor
import android.os.ResultReceiver
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.core.OemBrand
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.thread
import kotlin.concurrent.withLock

/** Asks Android not to freeze NectarLink ([ShellFreezer]). */
internal interface Freezer {
    /** Keeps the app's process [pid] unfrozen; false when Android didn't take it. */
    fun keep(pid: Int): Boolean

    /** Leaves process [pid] to Android's freezer again. */
    fun letGo(pid: Int): Boolean
}

/**
 * Keeps NectarLink running with the screen off on phones by Transsion (TECNO, Infinix, itel).
 *
 * HiOS has a second freezer (`Hiber/sceneManager`, `ff_freeze`) that freezes apps some 14 seconds
 * after the screen goes off, a foreground service and a widget or not, and thaws them when it comes
 * on (#1784). A frozen NectarLink answers nothing, so its PC shows it as disconnected. `am unfreeze
 * --sticky` every 10 seconds kept a TECNO KL6 connected; the helper, which isn't frozen itself,
 * asks for the same.
 *
 * In Android's own code `--sticky` marks the process, for as long as it lives, as one its freezer
 * leaves alone. The same command thaws only what Android itself has noted as frozen, and in the
 * first Android 14 not even that. So the app is marked as soon as it connects, before
 * anything can freeze it, not once a freeze is seen. What HiOS makes of the mark isn't known: it's
 * set again every [KEEP_EVERY_MS] while the screen is off, as in the test that worked.
 *
 * It holds no wake lock and sets no alarm. While the phone sleeps this sleeps too, and looks again
 * within [LOOK_OFF_MS] of the phone being awake for something else, such as the PC's packet.
 */
internal class KeepUnfrozen(
    private val freezer: Freezer,
    /** Whether the phone's screen is on; null when it can't say, which counts as off. */
    private val screenOn: () -> Boolean?,
    /** Counts sleep too (`elapsedRealtime`). */
    private val now: () -> Long,
    private val log: (String) -> Unit,
) {
    private val lock = ReentrantLock()
    private val changed = lock.newCondition()
    private var worker: Thread? = null

    /** The app's process to keep unfrozen; 0 for none. */
    @Volatile internal var wanted = 0

    // Only for the thread that looks.
    private var kept = 0
    private var marked = false
    private var lastTry = 0L
    private var misses = 0

    /** Keeps the app's process [pid] unfrozen from now on, or (0) no longer. */
    fun want(pid: Int) {
        lock.withLock {
            if (wanted == pid) return
            wanted = pid
            if (worker == null) {
                if (pid == 0) return
                worker = thread(isDaemon = true, name = "keep-unfrozen") { run() }
            }
            changed.signalAll()
        }
    }

    private fun run() {
        while (true) {
            val seen = wanted
            val pause = runCatching { look() }.getOrElse {
                log("keeping NectarLink unfrozen failed: $it")
                LOOK_ON_MS
            }
            lock.withLock {
                when {
                    wanted != seen -> {}
                    pause == null -> changed.await()
                    else -> changed.await(pause, TimeUnit.MILLISECONDS)
                }
            }
        }
    }

    /** One look, which asks Android if it's time to. How long until the next, null: not before [want] changes. */
    internal fun look(): Long? {
        val pid = wanted
        if (pid != kept) {
            // Another process has no mark yet, and an old one took its own with it.
            if (pid == 0 && marked) freezer.letGo(kept)
            kept = pid
            marked = false
            misses = 0
        }
        if (pid == 0 || misses >= MAX_MISSES) return null
        val on = screenOn() == true
        val at = now()
        val first = !marked && misses == 0
        if (first || (misses > 0 || !on) && at - lastTry >= KEEP_EVERY_MS) {
            lastTry = at
            if (freezer.keep(pid)) {
                if (!marked) log("asked Android to keep NectarLink unfrozen")
                marked = true
                misses = 0
            } else if (++misses >= MAX_MISSES) {
                log("this phone can't keep NectarLink unfrozen")
                return null
            }
        }
        return if (on) LOOK_ON_MS else LOOK_OFF_MS
    }

    companion object {
        /**
         * How often Android is asked while the screen is off: what the test on a TECNO KL6 did,
         * sooner than the 11.5 s at the earliest after which a PC takes a silent phone for gone.
         */
        const val KEEP_EVERY_MS = 10_000L

        /** How often it looks whether that's due, so little of a short time awake is lost. */
        const val LOOK_OFF_MS = 2_000L

        /** How often it looks whether the screen went off, well within HiOS's 14 s. */
        const val LOOK_ON_MS = 5_000L

        /** Tries in a row Android didn't take before it's left at that, until the app connects again. */
        const val MAX_MISSES = 3

        /**
         * Whether this phone needs it: only Transsion's, as other phones leave a foreground service
         * alone or aren't known to heed this, from Android 14, the first with `am unfreeze`.
         */
        fun phoneNeedsIt(maker: OemBrand, sdk: Int): Boolean =
            maker == OemBrand.TRANSSION && sdk >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE
    }
}

/**
 * `am unfreeze` through the activity service's shell command, as `am` does it, without starting a
 * process each time. There's no other call for it: the command's own code is inside the system.
 */
internal object ShellFreezer : Freezer {
    private const val ANSWER_MS = 3_000L

    /** `IBinder.SHELL_COMMAND_TRANSACTION`: `_CMD`. */
    private const val SHELL_COMMAND = ('_'.code shl 24) or ('C'.code shl 16) or ('M'.code shl 8) or 'D'.code

    /**
     * The command's arguments for [process]: by name, or by its number where there's a second
     * NectarLink (an app clone), which Android 15 and later don't tell apart by name.
     */
    internal fun arguments(process: String, sticky: Boolean): Array<String> =
        listOfNotNull("unfreeze", "--sticky".takeIf { sticky }, process).toTypedArray()

    override fun keep(pid: Int): Boolean = unfreeze(pid, sticky = true)

    override fun letGo(pid: Int): Boolean = unfreeze(pid, sticky = false)

    private fun unfreeze(pid: Int, sticky: Boolean): Boolean =
        run(arguments(BuildConfig.APPLICATION_ID, sticky)) || run(arguments(pid.toString(), sticky))

    /** Runs `am` with [args]; whether it said it worked. */
    @SuppressLint("PrivateApi", "DiscouragedPrivateApi")
    private fun run(args: Array<String>): Boolean = runCatching {
        val activity = Class.forName("android.os.ServiceManager")
            .getMethod("getService", String::class.java)
            .invoke(null, "activity") as? IBinder ?: return false
        val answered = CountDownLatch(1)
        var result = -1
        val receiver = object : ResultReceiver(null) {
            override fun onReceiveResult(resultCode: Int, resultData: Bundle?) {
                result = resultCode
                answered.countDown()
            }
        }
        val data = Parcel.obtain()
        val reply = Parcel.obtain()
        try {
            ParcelFileDescriptor.open(File("/dev/null"), ParcelFileDescriptor.MODE_READ_WRITE).use { none ->
                // What `IBinder.shellCommand` writes: in, out, err, the arguments, no callback, the result.
                repeat(3) { data.writeFileDescriptor(none.fileDescriptor) }
                data.writeStringArray(args)
                data.writeStrongBinder(null)
                receiver.writeToParcel(data, 0)
                if (!activity.transact(SHELL_COMMAND, data, reply, 0)) return false
                reply.readException()
            }
        } finally {
            data.recycle()
            reply.recycle()
        }
        answered.await(ANSWER_MS, TimeUnit.MILLISECONDS) && result == 0
    }.getOrElse {
        System.err.println("am ${args.joinToString(" ")}: $it")
        false
    }
}
