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
 * on (#1784). A frozen NectarLink answers nothing, so its PC shows it as disconnected. The helper,
 * which isn't frozen itself, asks that freezer to leave NectarLink alone ([HiberMode]): when the
 * app connects, and each time the screen goes off, in case the phone forgot.
 *
 * Where the phone doesn't confirm that, `am unfreeze --sticky` every 10 seconds is what's left. It
 * kept a TECNO KL6 connected in one test and didn't in Nightly 10 (#1851).
 *
 * In Android's own code `--sticky` marks the process, for as long as it lives, as one its freezer
 * leaves alone. The same command thaws only what Android itself has noted as frozen, and in the
 * first Android 14 not even that. So the app is marked as soon as it connects, before
 * anything can freeze it, not once a freeze is seen. Hiber keeps its own count and doesn't look at
 * the mark, so it's set again every [KEEP_EVERY_MS] while the screen is off, as in that test.
 *
 * It holds no wake lock and sets no alarm. While the phone sleeps this sleeps too, and looks again
 * within [LOOK_OFF_MS] of the phone being awake for something else, such as the PC's packet.
 */
internal class KeepUnfrozen(
    private val freezer: Freezer,
    private val hiber: Hiber,
    /** Whether the phone's screen is on; null when it can't say, which counts as off. */
    private val screenOn: () -> Boolean?,
    /** Counts sleep too (`elapsedRealtime`). */
    private val now: () -> Long,
    /** Told what became of it, once for each change. */
    private val tell: (State) -> Unit,
    private val log: (String) -> Unit,
) {
    /** What became of keeping NectarLink unfrozen: [word] for the activity log a report shows. */
    enum class State(val word: String) {
        HIBER_SET("hiber_set"),
        HIBER_ALREADY("hiber_already"),
        HIBER_NONE("hiber_none"),
        HIBER_GIVEN_BACK("hiber_given_back"),
        HIBER_KEPT("hiber_not_given_back"),
        ANDROID_ASKED("android_asked"),
        ANDROID_REFUSED("android_refused"),
        ;

        companion object {
            fun of(word: String): State? = entries.firstOrNull { it.word == word }
        }
    }

    private val lock = ReentrantLock()
    private val changed = lock.newCondition()
    private var worker: Thread? = null

    /** The app's process to keep unfrozen; 0 for none. */
    @Volatile internal var wanted = 0

    /** The app said it's no longer wanted: Hiber gets it back. */
    @Volatile internal var backDue = false

    /** Hiber is asked by one thread at a time, and not for a process no longer wanted. */
    private val hiberLock = Any()

    // Only for the thread that looks.
    private var kept = 0
    private var marked = false
    private var lastTry = 0L
    private var misses = 0
    private var exempt = false
    private var hiberDue = false
    private var hiberMisses = 0
    private var wasOn = false

    /** Keeps the app's process [pid] unfrozen from now on, or (0) no longer: the app says so. */
    fun want(pid: Int) = change(pid, back = pid == 0)

    /** The app's connection ended. It's meant to come back, so Hiber goes on leaving it alone. */
    fun appGone() = change(0, back = false)

    /** Leaves NectarLink to Hiber again, now: Elevated is being turned off. Whether that's done. */
    fun giveBackNow(): Boolean {
        appGone()
        return giveBack()
    }

    private fun change(pid: Int, back: Boolean) {
        lock.withLock {
            // An earlier helper may have left something to give back.
            val due = back && (wanted != 0 || hiber.ours)
            if (wanted == pid && !due) return
            wanted = pid
            if (due) backDue = true else if (pid != 0) backDue = false
            if (worker == null) {
                if (pid == 0 && !due) return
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
                    wanted != seen || backDue -> {}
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
            exempt = false
            hiberDue = pid != 0
            hiberMisses = 0
        }
        if (pid == 0) {
            if (backDue) {
                backDue = false
                giveBack()
            }
            return null
        }
        val on = screenOn() == true
        if (wasOn && !on) hiberDue = true
        wasOn = on
        ask(pid, on)
        if (hiberDue) {
            hiberDue = false
            if (hiberMisses < MAX_MISSES) askHiber(pid)
        }
        return when {
            exempt -> LOOK_ON_MS
            misses >= MAX_MISSES -> null
            on -> LOOK_ON_MS
            else -> LOOK_OFF_MS
        }
    }

    /** Asks Android, if it's time to: once for a process, and again and again only where Hiber isn't known to heed. */
    private fun ask(pid: Int, on: Boolean) {
        if (misses >= MAX_MISSES) return
        val at = now()
        val first = !marked && misses == 0
        if (first || !exempt && (misses > 0 || !on) && at - lastTry >= KEEP_EVERY_MS) {
            lastTry = at
            if (freezer.keep(pid)) {
                if (!marked) tell(State.ANDROID_ASKED)
                marked = true
                misses = 0
            } else if (++misses >= MAX_MISSES) {
                tell(State.ANDROID_REFUSED)
            }
        }
    }

    private fun askHiber(pid: Int) {
        val answer = synchronized(hiberLock) {
            if (wanted != pid) return
            runCatching { hiber.exempt() }.getOrElse {
                log("asking Hiber failed: $it")
                Hiber.Answer.NONE
            }
        }
        val was = exempt
        exempt = answer != Hiber.Answer.NONE
        when (answer) {
            Hiber.Answer.SET -> tell(State.HIBER_SET)
            Hiber.Answer.ALREADY -> if (!was) tell(State.HIBER_ALREADY)
            Hiber.Answer.NONE -> if (was || hiberMisses == 0) tell(State.HIBER_NONE)
        }
        hiberMisses = if (exempt) 0 else hiberMisses + 1
    }

    private fun giveBack(): Boolean = synchronized(hiberLock) {
        // Wanted again meanwhile.
        if (wanted != 0) return false
        if (!hiber.ours) return true
        hiber.giveBack().also { tell(if (it) State.HIBER_GIVEN_BACK else State.HIBER_KEPT) }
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

        /** What the app sends as a command it waits on (`CW`) for [giveBackNow]. */
        const val GIVE_BACK = "unfrozen-back"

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
