// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.diag

import android.app.ActivityManager
import android.app.ApplicationExitInfo
import android.content.Context
import android.content.SharedPreferences
import android.os.Build
import android.os.Debug
import androidx.annotation.RequiresApi
import app.nectarlink.android.BuildConfig
import app.nectarlink.core.countHealth
import app.nectarlink.core.recordCrash
import org.json.JSONObject
import java.io.File
import java.security.MessageDigest
import java.util.Locale

/**
 * The phone's crash records, kept with the core's in `diag/crashes`
 * (`nectarlink_core::diag::crash`): where a crash happened in NectarLink's
 * code and what kind it was, never the values it was working on.
 *
 * - [install] keeps a record of a Java or Kotlin crash as it happens.
 * - [noteExits] reads, once per start, how Android ended the app's earlier
 *   runs: a native crash or "not responding" becomes a record, and being
 *   ended in the background to save memory or battery is counted, since
 *   that's what phone makers' battery savers do. That count is of runs whose
 *   connection service wasn't up; the phone closing the app under a running
 *   one is kept only on the phone, to offer the maker's setting ([closedOften]).
 * - [fatal] keeps the record of a `VirtualMachineError` (running out of
 *   memory, mostly) thrown in one of the core's calls into the phone, which
 *   goes back to the core rather than to [install]'s handler.
 *
 * Running out of memory adds how memory looked ([memoryNow]) to the record.
 */
object Crashes {
    private const val KEEP = 5
    private const val MAX_TEXT = 200
    private const val PREFS = "diag"
    private const val LAST_EXIT_SEEN = "last_exit_seen"
    private const val BACKGROUND_KILLS = "background_kills"
    private const val CLOSED_AT = "closed_at"

    /** Where the diagnostics live: never backed up, never shared. */
    fun dir(context: Context): File = context.noBackupFilesDir.resolve("diag")

    /** Keeps a record of any uncaught exception, then lets it crash the app as before. */
    fun install(context: Context) {
        val crashes = dir(context).resolve("crashes")
        val previous = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, error ->
            try {
                saveUncaught(crashes, thread, error)
            } catch (_: Throwable) {
                // Out of memory while recording: the crash goes on as before.
            }
            previous?.uncaughtException(thread, error)
        }
    }

    private fun saveUncaught(crashes: File, thread: Thread, error: Throwable) {
        // Read first, before the record's own strings take what's left.
        val memory = if (outOfMemory(error)) memoryNow() else null
        if (systemDying(error) || inChain(error, recordedFatal)) return
        val record = exceptionRecord(error, thread.name, BuildConfig.VERSION_NAME, now(), BuildConfig.VERSION_CODE.toLong())
        // [fatal] couldn't record it: its breadcrumb still says which call.
        val method = fatalMethod.takeIf { inChain(error, fatalError) }
        save(
            crashes,
            record.copy(
                location = if (method == null) record.location else fatalLocation(method, record.location),
                memory = memory,
            ),
        )
    }

    /** Formats [method] ahead of [location], prefixing `Platform.` for unqualified Platform methods. */
    private fun fatalLocation(method: String, location: String): String {
        val prefix = if ('.' in method) method else "Platform.$method"
        return cut("$prefix < $location")
    }

    /** The breadcrumb [fatal] leaves: the `Platform` method and its error, kept without allocating. */
    @Volatile private var fatalMethod: String? = null
    @Volatile private var fatalError: Throwable? = null

    /** The last error [fatal] managed to record, so [install]'s handler doesn't record it twice. */
    @Volatile private var recordedFatal: Throwable? = null

    /**
     * Keeps a record of [error], a `VirtualMachineError` thrown in the
     * core's call to [method] (`Platform.` is prefixed when unqualified) and
     * about to be thrown on to the core, which can't say where it came from.
     * [method] must be a constant. Never throws: the heap may be full.
     */
    fun fatal(context: Context, method: String, error: VirtualMachineError) {
        // The breadcrumb first: two field writes, nothing allocated.
        fatalMethod = method
        fatalError = error
        // Android throws one ready-made error once the heap can't hold a new
        // one: kept once, so it doesn't push the other records out.
        if (error === recordedFatal) return
        try {
            val memory = if (outOfMemory(error)) memoryNow() else null
            val record = exceptionRecord(
                error, Thread.currentThread().name, BuildConfig.VERSION_NAME, now(), BuildConfig.VERSION_CODE.toLong(),
            )
            save(
                dir(context).resolve("crashes"),
                record.copy(location = fatalLocation(method, record.location), memory = memory),
            )
            recordedFatal = error
        } catch (_: Throwable) {
            // Out of memory again, most likely: the handler in [install] tries once more.
        }
    }

    /** Whether [target] is [error] or one of its causes. */
    private fun inChain(error: Throwable, target: Throwable?): Boolean =
        target != null && generateSequence(error) { it.cause }.take(16).any { it === target }

    /** Whether [error], or one of its causes, is running out of memory. */
    internal fun outOfMemory(error: Throwable): Boolean =
        generateSequence(error) { it.cause }.take(16).any { it is OutOfMemoryError }

    /**
     * How memory looks now, for an out-of-memory record; null if it can't be
     * read. Primitives first and one short string after, since the heap is
     * nearly full: never throws.
     */
    internal fun memoryNow(): String? = try {
        val runtime = Runtime.getRuntime()
        val max = runtime.maxMemory()
        val total = runtime.totalMemory()
        val free = runtime.freeMemory()
        // Each on its own: some phone makers' builds throw from these.
        val native = try { Debug.getNativeHeapAllocatedSize() } catch (_: Throwable) { -1L }
        val binder = try { Debug.getBinderProxyObjectCount() } catch (_: Throwable) { -1 }
        val threads = try { liveThreads() } catch (_: Throwable) { -1 }
        memoryFacts(max, total, free, native, binder, threads)
    } catch (_: Throwable) {
        null
    }

    /** The app's live threads, counted from the root thread group. */
    private fun liveThreads(): Int {
        var group = Thread.currentThread().threadGroup ?: return -1
        while (true) {
            group = group.parent ?: break
        }
        return group.activeCount()
    }

    /**
     * [memoryNow]'s text, from sizes in bytes and counts: whole MB, rounded
     * down, and a negative value (couldn't be read) left out. Numbers only,
     * nothing personal.
     */
    internal fun memoryFacts(max: Long, total: Long, free: Long, native: Long, binderProxies: Int, threads: Int): String {
        val out = StringBuilder(112)
        fact(out, "max", max, " MB")
        fact(out, "total", total, " MB")
        fact(out, "free", free, " MB")
        fact(out, "native", native, " MB")
        fact(out, "binder proxies", binderProxies.toLong(), "")
        fact(out, "threads", threads.toLong(), "")
        return out.toString()
    }

    /** Appends `name value` to [out] (in MB when [unit] is set), unless [value] is negative. */
    private fun fact(out: StringBuilder, name: String, value: Long, unit: String) {
        if (value < 0) return
        if (out.isNotEmpty()) out.append(", ")
        out.append(name).append(' ').append(if (unit.isEmpty()) value else value / MB).append(unit)
    }

    private const val MB = 1024L * 1024L

    /**
     * Keeps a record of [error], caught in [where] and survived: the same
     * record as a crash's (kind `caught`), so a report says what failed even
     * though nothing closed.
     */
    fun caught(context: Context, where: String, error: Throwable) {
        val frames = error.stackTrace.take(20).joinToString("\n") { "  at $it" }
        android.util.Log.w("NectarLink", "caught in $where: ${error.javaClass.name}\n$frames")
        if (systemDying(error)) return
        runCatching {
            val record = exceptionRecord(
                error, Thread.currentThread().name, BuildConfig.VERSION_NAME, now(), BuildConfig.VERSION_CODE.toLong(),
            )
            save(
                dir(context).resolve("crashes"),
                record.copy(kind = "caught", location = cut("$where < ${record.location}")),
            )
        }
    }

    /**
     * Whether [error] came from Android's own system process dying: every
     * app's calls fail at that moment and the phone restarts its system, so
     * it says nothing about NectarLink and isn't kept.
     */
    internal fun systemDying(error: Throwable, dead: String = "android.os.DeadSystemException"): Boolean =
        generateSequence(error) { it.cause }.take(16).any { it.javaClass.name == dead }

    /**
     * A crash record, as the core writes it. [frames] is [location] with line
     * numbers and [cause] the root cause's top frames in any code: with the
     * version's mapping file they say which code ran, where R8 merged
     * classes. [build] is the version code. [memory] is how memory looked
     * when the app ran out ([memoryFacts]). None of them is in [sig].
     */
    internal data class Record(
        val kind: String,
        val location: String,
        val message: String,
        val thread: String?,
        val version: String,
        val at: Long,
        val frames: String? = null,
        val cause: String? = null,
        val build: Long? = null,
        val memory: String? = null,
    ) {
        val sig: String get() = signature(kind, location, message)
    }

    /**
     * The record of [error]: where (the top three frames in NectarLink's own
     * code, without line numbers, so a moved line is still the same bug)
     * and what (the exception's class; its message is left out, since it
     * may hold anything).
     */
    internal fun exceptionRecord(
        error: Throwable,
        thread: String?,
        version: String,
        at: Long,
        build: Long? = null,
        timeoutClass: String = FGS_TIMEOUT_EXCEPTION,
    ): Record {
        val root = generateSequence(error) { it.cause }.last()
        val ours = (error.stackTrace.asSequence() + root.stackTrace.asSequence())
            .filter { it.className.startsWith("app.nectarlink.") }
            .distinctBy { "${it.className}.${it.methodName}" }
            .take(3)
            .toList()
            .ifEmpty { error.stackTrace.take(1) }
        val location = ours.joinToString(" < ") { "${it.className}.${it.methodName}" }.ifEmpty { "<unknown>" }
        val message = if (root === error) error.javaClass.name else "${error.javaClass.name} from ${root.javaClass.name}"
        val baseFrames = framesWithLines(ours)
        val timedOutService = foregroundTimeoutService(error, timeoutClass)
        val frames = if (timedOutService != null && ours.none { it.className.startsWith("app.nectarlink.") }) {
            cut(if (baseFrames == null) "service:$timedOutService" else "service:$timedOutService < $baseFrames")
        } else {
            baseFrames
        }
        return Record(
            "exception", cut(location), cut(message), thread?.let(::cut), version, at,
            frames = frames,
            cause = framesWithLines(root.stackTrace.asList()),
            build = build,
        )
    }

    private const val FGS_TIMEOUT_EXCEPTION =
        "android.app.RemoteServiceException\$ForegroundServiceDidNotStartInTimeException"

    /** Our own foreground services: fixed names only, so an exception message never leaks values. */
    private val FOREGROUND_SERVICES = listOf(
        "ConnectionService",
        "MirrorService",
        "CallAudioService",
        "MicService",
        "PhoneScreenService",
        "RecorderService",
        "WebcamService",
    )

    /**
     * Which of our foreground services Android named in a
     * `ForegroundServiceDidNotStartInTimeException` message, when it did; null
     * otherwise. Matches only fixed names in [FOREGROUND_SERVICES] (#1111, #1364).
     */
    internal fun foregroundTimeoutService(error: Throwable, timeoutClass: String = FGS_TIMEOUT_EXCEPTION): String? {
        val hit = generateSequence(error) { it.cause }.take(16).firstOrNull { it.javaClass.name == timeoutClass }
            ?: return null
        val text = hit.message ?: return null
        return FOREGROUND_SERVICES.firstOrNull { name ->
            text.contains(".$name") || text.contains("/$name") || text.contains(" $name")
        }
    }

    /**
     * Up to three of [frames] as `class.method:line`, whole frames only, as
     * many as fit in a record's text. Names from code and line numbers: no values.
     */
    internal fun framesWithLines(frames: List<StackTraceElement>): String? {
        val shown = frames.take(3).map { frame ->
            val line = if (frame.lineNumber >= 0) ":${frame.lineNumber}" else ""
            "${frame.className}.${frame.methodName}$line"
        }
        if (shown.isEmpty()) return null
        var text = shown.first()
        for (frame in shown.drop(1)) {
            val longer = "$text < $frame"
            if (longer.length > MAX_TEXT) break
            text = longer
        }
        return cut(text)
    }

    /** 12 hex digits of SHA-256 over [parts], each ended by a zero byte: the core's `signature`. */
    internal fun signature(vararg parts: String): String {
        val digest = MessageDigest.getInstance("SHA-256")
        for (part in parts) {
            digest.update(part.toByteArray(Charsets.UTF_8))
            digest.update(0)
        }
        return digest.digest().take(6).joinToString("") { "%02x".format(Locale.ROOT, it) }
    }

    /**
     * Parses the leading decimal timestamp from a crash record filename (`<at>-<sig>.json`),
     * accepting localized Unicode decimal digits (such as Arabic-Indic) from earlier builds.
     * Returns null if the filename has no valid decimal prefix before `-`.
     */
    internal fun recordTimestamp(name: String): Long? {
        val dash = name.indexOf('-')
        if (dash <= 0) return null
        var value = 0L
        for (i in 0 until dash) {
            val digit = Character.digit(name[i], 10)
            if (digit < 0) return null
            if (value > (Long.MAX_VALUE - digit) / 10L) return null
            value = value * 10L + digit
        }
        return value
    }

    private val NEWEST_FIRST = compareByDescending<File> { recordTimestamp(it.name) != null }
        .thenByDescending { recordTimestamp(it.name) ?: Long.MIN_VALUE }
        .thenByDescending { it.name }

    internal fun save(crashes: File, record: Record) {
        crashes.mkdirs()
        val json = JSONObject()
            .put("sig", record.sig)
            .put("kind", record.kind)
            .put("location", record.location)
            .put("message", record.message)
            .put("version", record.version)
            .put("at", record.at)
        record.thread?.let { json.put("thread", it) }
        record.frames?.let { json.put("frames", it) }
        record.cause?.let { json.put("cause", it) }
        record.build?.let { json.put("build", it) }
        record.memory?.let { json.put("memory", it) }
        crashes.resolve("%011d-%s.json".format(Locale.ROOT, record.at, record.sig)).writeText(json.toString())
        crashes.listFiles { f -> f.name.endsWith(".json") }
            ?.sortedWith(NEWEST_FIRST)
            ?.drop(KEEP)
            ?.forEach { it.delete() }
    }

    /**
     * Reads how Android ended this app's runs since last time (Android 11+;
     * older phones don't say). Call once per start, after the core's
     * logging is set up, off the main thread.
     */
    fun noteExits(context: Context) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
        runCatching { noteExitsNow(context) }
    }

    @RequiresApi(Build.VERSION_CODES.R)
    private fun noteExitsNow(context: Context) {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val seen = prefs.getLong(LAST_EXIT_SEEN, 0)
        val activities = context.getSystemService(ActivityManager::class.java) ?: return
        val exits = activities.getHistoricalProcessExitReasons(context.packageName, 0, 16)
            .filter { it.timestamp > seen && it.processName == context.packageName }
        if (exits.isEmpty()) return
        var killed = prefs.getInt(BACKGROUND_KILLS, 0)
        val cuts = exits.filter { cutConnection(it.reason, it.importance, it.status) }.map { it.timestamp }
        for (exit in exits) {
            when (val outcome = outcome(exit.reason, exit.importance, exit.status)) {
                is Outcome.Crash -> {
                    // A native crash says where from its tombstone, and "not
                    // responding" from its stack dump, when Android kept one.
                    var location = outcome.location
                    var message = outcome.message
                    when (exit.reason) {
                        ApplicationExitInfo.REASON_CRASH_NATIVE -> location = nativeLocation(exit) ?: location
                        ApplicationExitInfo.REASON_ANR -> {
                            val dump = anrDump(exit)
                            dump?.let { AnrTrace.location(it.frames) }?.let { location = cut(it) }
                            message = AnrTrace.message(AnrTrace.kind(exit.description, dump?.subject))
                        }
                    }
                    recordCrash(outcome.kind, location, message, null, (exit.timestamp / 1000).toULong())
                }
                Outcome.Counted -> countHealth("crash", "ok")
                Outcome.BackgroundKill -> {
                    killed++
                    countHealth("background_kill", "ok")
                }
                Outcome.Nothing -> {}
            }
        }
        prefs.edit()
            .putLong(LAST_EXIT_SEEN, exits.maxOf { it.timestamp })
            .putInt(BACKGROUND_KILLS, killed)
            .putString(CLOSED_AT, recentClosings(closings(prefs) + cuts, System.currentTimeMillis()).joinToString(","))
            .apply()
    }

    /**
     * The crashing thread's top frames from a native crash's tombstone
     * (Android 12+), as `library!function < ...`; null when there's none.
     */
    @RequiresApi(Build.VERSION_CODES.R)
    private fun nativeLocation(exit: ApplicationExitInfo): String? {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return null
        val bytes = runCatching {
            exit.traceInputStream?.use { input ->
                val out = java.io.ByteArrayOutputStream()
                val buffer = ByteArray(64 * 1024)
                while (out.size() < MAX_TOMBSTONE) {
                    val n = input.read(buffer)
                    if (n < 0) break
                    out.write(buffer, 0, n)
                }
                out.toByteArray()
            }
        }.getOrNull() ?: return null
        return NativeTombstone.frames(bytes).takeIf { it.isNotEmpty() }?.let { cut(it.joinToString(" < ")) }
    }

    /** Enough for the threads' frames; memory dumps make some tombstones larger, and a cut-off field is skipped. */
    private const val MAX_TOMBSTONE = 4 * 1024 * 1024

    /** The stack dump Android kept when the app stopped responding; null when there's none. */
    @RequiresApi(Build.VERSION_CODES.R)
    private fun anrDump(exit: ApplicationExitInfo): AnrTrace.Dump? = runCatching {
        exit.traceInputStream?.bufferedReader()?.use { AnrTrace.read(it.lineSequence().take(MAX_ANR_LINES)) }
    }.getOrNull()

    /** The main thread comes first in a dump; past this many lines, it isn't there. */
    private const val MAX_ANR_LINES = 20_000

    /** How many times Android has ended the app in the background to save memory or battery. */
    fun backgroundKills(context: Context): Int =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getInt(BACKGROUND_KILLS, 0)

    /**
     * Whether the phone closed the app under its running connection service several times
     * lately: unrestricted battery isn't enough there, the maker has a setting of its own.
     */
    fun closedOften(context: Context): Boolean {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        return recentClosings(closings(prefs), System.currentTimeMillis()).size >= OFTEN
    }

    /** The user went to the maker's setting: only what happens from now on counts. */
    fun forgetClosings(context: Context) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().remove(CLOSED_AT).apply()
    }

    private fun closings(prefs: SharedPreferences): List<Long> =
        prefs.getString(CLOSED_AT, null).orEmpty().split(',').mapNotNull(String::toLongOrNull)

    /** The newest of [at] from the last week, [OFTEN] at most. */
    internal fun recentClosings(at: List<Long>, now: Long): List<Long> =
        at.filter { now - it in 0..CLOSED_FOR_MS }.sorted().takeLast(OFTEN)

    internal const val OFTEN = 3
    private const val CLOSED_FOR_MS = 7L * 24 * 3600 * 1000

    /**
     * Whether an exit is the phone ending the app while its connection service was in the
     * foreground and it wasn't on screen. Many makers' savers just kill it (`SIGKILL`). A stop
     * by the user (Force stop) isn't one, though some phones record their own the same way.
     */
    internal fun cutConnection(reason: Int, importance: Int, status: Int): Boolean {
        val inService = importance > ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND &&
            importance <= ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND_SERVICE
        if (!inService) return false
        return when (reason) {
            ApplicationExitInfo.REASON_SIGNALED -> status == SIGKILL
            ApplicationExitInfo.REASON_LOW_MEMORY,
            ApplicationExitInfo.REASON_EXCESSIVE_RESOURCE_USAGE,
            REASON_FREEZER,
            ApplicationExitInfo.REASON_OTHER,
            -> true
            else -> false
        }
    }

    private const val SIGKILL = 9

    internal sealed interface Outcome {
        data class Crash(val kind: String, val location: String, val message: String) : Outcome
        /** A crash already recorded as it happened: only counted. */
        data object Counted : Outcome
        data object BackgroundKill : Outcome
        data object Nothing : Outcome
    }

    /** What one of Android's exit records means for us. */
    internal fun outcome(reason: Int, importance: Int, status: Int): Outcome = when (reason) {
        // Already recorded as it happened, by [install].
        ApplicationExitInfo.REASON_CRASH -> Outcome.Counted
        ApplicationExitInfo.REASON_CRASH_NATIVE -> Outcome.Crash("native", "<native>", "signal $status")
        ApplicationExitInfo.REASON_ANR -> Outcome.Crash("anr", "<main>", "not responding")
        ApplicationExitInfo.REASON_LOW_MEMORY,
        ApplicationExitInfo.REASON_EXCESSIVE_RESOURCE_USAGE,
        REASON_FREEZER,
        ApplicationExitInfo.REASON_OTHER,
        -> if (importance > ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND_SERVICE) {
            Outcome.BackgroundKill
        } else {
            Outcome.Nothing
        }
        else -> Outcome.Nothing
    }

    /** `ApplicationExitInfo.REASON_FREEZER` (Android 14), which older SDK stubs lack. */
    private const val REASON_FREEZER = 14

    private fun cut(text: String) = if (text.length <= MAX_TEXT) text else text.take(MAX_TEXT) + "…"

    private fun now() = System.currentTimeMillis() / 1000
}
