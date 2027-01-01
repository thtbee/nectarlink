// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.content.ComponentName
import android.content.Context
import android.content.ServiceConnection
import android.content.pm.PackageManager
import android.os.Binder
import android.os.Build
import android.os.IBinder
import android.os.Parcel
import android.util.Log
import androidx.annotation.StringRes
import app.nectarlink.android.R
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import rikka.shizuku.Shizuku
import java.security.MessageDigest
import java.util.Locale
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread
import kotlin.system.exitProcess

/**
 * Starting Elevated through [Shizuku](https://shizuku.rikka.app/) (#110),
 * for phones where it already runs: Shizuku keeps a process with the
 * shell's permissions alive after it's started once, so Elevated needn't
 * hold Wireless debugging itself, and keeps working away from Wi-Fi.
 *
 * Shizuku starts [ShizukuShell] in a process of its own, as its own user,
 * and hands NectarLink a Binder to it. Through that it runs the same grants
 * and starts the same [InputServer] as the other ways do. The helper always
 * runs as the shell user: that's who Shizuku is when it was started through
 * Wireless debugging or a PC, and when it runs as root, [RootToShell] starts
 * the helper as the shell user from there. The helper outlives the app's
 * process, see [ShizukuShell].
 */
object ShizukuElevated {
    /**
     * An app whose service can start the helper: the one Settings names, and opens where the
     * service isn't running. Shevery (#1865) is a Shizuku under a package name and a
     * permission of its own, and answers the same calls.
     */
    enum class App(val packageName: String, @param:StringRes val label: Int) {
        Shizuku("moe.shizuku.privileged.api", R.string.elevated_method_shizuku),
        Shevery("com.hamondev.shevery", R.string.elevated_method_shevery),
    }

    /** SHA-256 of the certificate Shevery's releases are signed with, the same since 14.6.2. */
    private const val SHEVERY_CERTIFICATE = "f1673c7e4ecdbaecc134dae9ffd7f8ce0815d58deb4d590d8770f7ed8cd61670"

    private const val TAG = "Elevated"
    /** Shizuku 13 passes the service a Context, which [ShizukuShell] needs to know who may call it. */
    private const val MIN_SERVER_VERSION = 13
    private const val PERMISSION_REQUEST = 0x5A71
    private const val BIND_MS = 15_000L
    private const val PERMISSION_MS = 120_000L

    /**
     * Why starting through Shizuku didn't work. [Root]: Shizuku runs as root (or as someone else
     * who isn't the shell), and the helper couldn't be started as the shell user from there.
     */
    enum class Problem { NotRunning, Denied, Root }

    /**
     * The app Elevated may offer, or null when there's none: Shizuku's own, Shevery, or a
     * fork under another name whose service is already answering (#452), which goes by
     * Shizuku's name.
     *
     * Another app could take Shevery's package name, so it counts only with Shevery's
     * certificate. Its service needs no such check, whatever its name: only the shell and
     * root can hand NectarLink one (the provider's permission in the manifest).
     */
    fun app(context: Context): App? {
        val pm = context.packageManager
        return which(
            shizukuOpens = pm.getLaunchIntentForPackage(App.Shizuku.packageName) != null,
            shizukuInstalled = runCatching { pm.getPackageInfo(App.Shizuku.packageName, 0) }.isSuccess,
            shevery = signedWith(pm, App.Shevery.packageName, SHEVERY_CERTIFICATE),
            running = running(),
        )
    }

    /**
     * [app] by what's there. Shevery can install a stand-in under Shizuku's package name for
     * apps that look for that; it can't be opened, so Shevery is the one to name then.
     */
    internal fun which(shizukuOpens: Boolean, shizukuInstalled: Boolean, shevery: Boolean, running: Boolean): App? = when {
        shizukuOpens -> App.Shizuku
        shevery -> App.Shevery
        shizukuInstalled || running -> App.Shizuku
        else -> null
    }

    /** Whether [packageName] is installed and signed with the one certificate whose SHA-256 is [sha256]. */
    internal fun signedWith(pm: PackageManager, packageName: String, sha256: String): Boolean = runCatching {
        val signers = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            pm.getPackageInfo(packageName, PackageManager.GET_SIGNING_CERTIFICATES).signingInfo?.apkContentsSigners
        } else {
            @Suppress("DEPRECATION")
            pm.getPackageInfo(packageName, PackageManager.GET_SIGNATURES).signatures
        }
        val signer = signers?.singleOrNull() ?: return@runCatching false
        val digest = MessageDigest.getInstance("SHA-256").digest(signer.toByteArray())
        digest.joinToString("") { "%02x".format(Locale.ROOT, it) } == sha256
    }.getOrDefault(false)

    /** Whether Shizuku's service is running and answering. */
    fun running(): Boolean = runCatching { Shizuku.pingBinder() }.getOrDefault(false)

    /** Whether Shizuku is running, new enough, and lets NectarLink use it. */
    fun allowed(): Boolean = running() && runCatching {
        !Shizuku.isPreV11() && Shizuku.getVersion() >= MIN_SERVER_VERSION &&
            Shizuku.checkSelfPermission() == PackageManager.PERMISSION_GRANTED
    }.getOrDefault(false)

    /** Calls [onRunning] whenever Shizuku's service (re)appears. */
    fun watch(onRunning: () -> Unit) {
        Shizuku.addBinderReceivedListenerSticky { onRunning() }
    }

    /**
     * Asks Shizuku to let NectarLink use it, if it hasn't yet; Shizuku shows
     * its own dialog. Null when Shizuku isn't usable at all.
     */
    suspend fun requestPermission(): Problem? {
        if (!running()) return Problem.NotRunning
        if (runCatching { Shizuku.isPreV11() || Shizuku.getVersion() < MIN_SERVER_VERSION }.getOrDefault(true)) {
            return Problem.Denied
        }
        if (allowed()) return null
        val answer = CompletableDeferred<Boolean>()
        val listener = Shizuku.OnRequestPermissionResultListener { code, result ->
            if (code == PERMISSION_REQUEST) answer.complete(result == PackageManager.PERMISSION_GRANTED)
        }
        Shizuku.addRequestPermissionResultListener(listener)
        return try {
            Shizuku.requestPermission(PERMISSION_REQUEST)
            if (withTimeoutOrNull(PERMISSION_MS) { answer.await() } == true) null else Problem.Denied
        } catch (e: RuntimeException) {
            Log.i(TAG, "Shizuku's permission request failed", e)
            Problem.Denied
        } finally {
            Shizuku.removeRequestPermissionResultListener(listener)
        }
    }

    private var connection: ServiceConnection? = null
    @Volatile private var service: IBinder? = null

    /**
     * The helper's service, the same in every process of this install, so a
     * NectarLink started again binds the one already running.
     */
    private fun serviceArgs(context: Context) =
        Shizuku.UserServiceArgs(ComponentName(context.packageName, ShizukuShell::class.java.name))
            .processNameSuffix("elevated")
            .tag("elevated")
            .version(ShizukuShellRules.serviceVersion(context))
            .debuggable(app.nectarlink.android.BuildConfig.DEBUG)
            // Outlives NectarLink's process (#1246): Android may end the app in
            // the background, and Shizuku won't tell the app started again that
            // it runs until it comes to the front. Elevated ends it when it stops.
            .daemon(true)

    /**
     * The service's Binder, binding it first if needed. Null if Shizuku won't.
     * A service this process didn't bind is ended first: its helper is one the
     * app gave up on, and a new one is starting.
     */
    private suspend fun bind(context: Context): IBinder? {
        service?.takeIf { it.pingBinder() }?.let { return it }
        stop(context)
        val bound = CompletableDeferred<IBinder?>()
        val serviceArgs = serviceArgs(context)
        val conn = object : ServiceConnection {
            override fun onServiceConnected(name: ComponentName?, service: IBinder?) {
                bound.complete(service?.takeIf { it.pingBinder() })
            }

            override fun onServiceDisconnected(name: ComponentName?) {
                service = null
                bound.complete(null)
            }
        }
        withContext(Dispatchers.Main) {
            runCatching { Shizuku.bindUserService(serviceArgs, conn) }
                .onFailure { Log.i(TAG, "Shizuku didn't bind the helper's service", it) }
        }
        connection = conn
        return withTimeoutOrNull(BIND_MS) { bound.await() }.also { service = it }
    }

    /**
     * Runs the grants and starts [InputServer] with [token] through Shizuku.
     * Returns the port it listens on, or why it couldn't; the service, which may be root's,
     * ends then too, rather than wait for the next try.
     */
    suspend fun startHelper(context: Context, grants: List<String>, token: String): Result<Int> {
        if (!running()) return Result.failure(ShizukuProblem(Problem.NotRunning))
        if (!allowed()) return Result.failure(ShizukuProblem(Problem.Denied))
        val binder = bind(context) ?: run {
            // It may still come after this.
            stop(context)
            return Result.failure(ShizukuProblem(Problem.Denied))
        }
        return withContext(Dispatchers.IO) {
            runCatching {
                val uid = transact(binder, ShizukuShell.UID) { reply -> reply.readInt() }
                if (uid != ShizukuShell.SHELL_UID && uid != ShizukuShell.ROOT_UID) {
                    Log.i(TAG, "Shizuku runs as $uid, neither the shell nor root; not using it")
                    throw ShizukuProblem(Problem.Root)
                }
                grants.forEach { grant ->
                    transact(binder, ShizukuShell.RUN, { it.writeString(grant) }) { reply -> reply.readInt() }
                }
                val (port, said) = transact(binder, ShizukuShell.START, { it.writeString(token) }) { reply ->
                    reply.readInt() to reply.readString().orEmpty()
                }
                if (uid == ShizukuShell.ROOT_UID) {
                    said.lines().forEach { Log.i(TAG, "Shizuku runs as root: $it") }
                    if (port <= 0) throw ShizukuProblem(Problem.Root)
                }
                check(port > 0) { "the helper said ${said.ifEmpty { "nothing" }}" }
                port
            }.onFailure { stop(context) }
        }
    }

    /**
     * The app reached the helper [startHelper] started. A service that runs as root isn't needed
     * any more then and ends; the helper goes on without it.
     */
    fun helperReached() {
        val binder = service ?: return
        runCatching { transact(binder, ShizukuShell.REACHED) { reply -> reply.readInt() } }
            .onFailure { Log.i(TAG, "the helper's service didn't hear the helper was reached", it) }
    }

    /**
     * Stops the helper and has Shizuku end the service's process, also one an
     * earlier process of NectarLink started. Only while Shizuku answers: the
     * helper itself is told to stop first ([InputServer.QUIT]).
     */
    fun stop(context: Context) {
        val conn = connection
        connection = null
        service = null
        if (!running()) return
        runCatching { Shizuku.unbindUserService(serviceArgs(context), conn, true) }
            .onFailure { Log.i(TAG, "Shizuku didn't unbind the helper's service", it) }
    }

    private fun <T> transact(binder: IBinder, code: Int, write: (Parcel) -> Unit = {}, read: (Parcel) -> T): T {
        val data = Parcel.obtain()
        val reply = Parcel.obtain()
        try {
            data.writeInterfaceToken(ShizukuShell.DESCRIPTOR)
            write(data)
            check(binder.transact(code, data, reply, 0)) { "the helper's service refused call $code" }
            reply.readException()
            return read(reply)
        } finally {
            data.recycle()
            reply.recycle()
        }
    }

    class ShizukuProblem(val problem: Problem) : Exception("Shizuku: $problem")
}

/**
 * Runs in the process Shizuku starts for NectarLink (as Shizuku's user,
 * the shell or root), not in the app. Answers only NectarLink itself and
 * Shizuku, and only to: say which user it runs as, run a grant from
 * [ShizukuShellRules.isGrant], and start [InputServer] from NectarLink's own
 * APK with a token. Nothing it's given ends up in a shell command line.
 *
 * It runs as a daemon (#1246): when Android ends NectarLink in the
 * background, Shizuku keeps this process and the helper going, and the app
 * started again reconnects to the helper ([ShizukuShellRules.KeptHelper])
 * without waiting for Shizuku, which only reaches an app when it comes to
 * the front. Turning Elevated off ends both ([ShizukuElevated.stop]); an
 * update or reinstall changes [ShizukuShellRules.serviceVersion], and Shizuku
 * replaces the old process then. As root it stays only until the app reached
 * the helper ([REACHED]): the helper, which runs as the shell user, needs
 * nothing from it.
 */
class ShizukuShell(context: Context) : Binder() {
    private val appUid = context.applicationInfo.uid
    private val apk = context.applicationInfo.sourceDir
    @Volatile private var helper: Process? = null

    override fun onTransact(code: Int, data: Parcel, reply: Parcel?, flags: Int): Boolean {
        val caller = getCallingUid()
        if (caller != appUid && caller != android.os.Process.myUid()) return false
        if (code == DESTROY) {
            stopHelper()
            exitProcess(0)
        }
        if (code !in UID..REACHED) return super.onTransact(code, data, reply, flags)
        data.enforceInterface(DESCRIPTOR)
        val out = reply ?: return false
        when (code) {
            UID -> {
                out.writeNoException()
                out.writeInt(android.os.Process.myUid())
            }
            RUN -> {
                val grant = data.readString().orEmpty()
                out.writeNoException()
                out.writeInt(if (ShizukuShellRules.isGrant(grant)) run(ShizukuShellRules.words(grant)) else -1)
            }
            START -> {
                val token = data.readString().orEmpty()
                val (port, said) = if (ShizukuShellRules.isToken(token)) startHelper(token) else -1 to "bad token"
                out.writeNoException()
                out.writeInt(port)
                out.writeString(said)
            }
            REACHED -> {
                out.writeNoException()
                out.writeInt(android.os.Process.myUid())
                if (android.os.Process.myUid() == ROOT_UID && helper != null) {
                    helper = null
                    // After the answer has left.
                    thread(name = "elevated-done") {
                        Thread.sleep(LEAVE_MS)
                        exitProcess(0)
                    }
                }
            }
        }
        return true
    }

    /** Runs one grant to its end (they print next to nothing); its exit code, or -1. */
    private fun run(words: List<String>): Int = runCatching {
        val process = ProcessBuilder(words).redirectErrorStream(true).redirectOutput(ProcessBuilder.Redirect.to(java.io.File("/dev/null"))).start()
        if (process.waitFor(RUN_S, TimeUnit.SECONDS)) process.exitValue() else -1.also { process.destroyForcibly() }
    }.getOrDefault(-1)

    /** Starts [InputServer] as the shell user; its port, or -1, and what there is to say about it. */
    private fun startHelper(token: String): Pair<Int, String> {
        stopHelper()
        if (android.os.Process.myUid() == ROOT_UID) return startHelperFromRoot(token)
        // Stays when the app's connection ends, as this process does (#1246).
        return launch(listOf(APP_PROCESS, "/system/bin", InputServer::class.java.name, token, InputServer.STAY), apk)
    }

    /** [startHelper] where this process is root, which the helper never is ([RootToShell]). */
    private fun startHelperFromRoot(token: String): Pair<Int, String> {
        val binaries = RootShell.binaries { runCatching { java.io.File(it).exists() }.getOrDefault(false) }
        val (found, said) = RootToShell.find(RootToShell.ways(binaries, apk), ::answer)
        if (found == null) return -1 to said.joinToString("\n")
        // The shell's own context first, then the one the way leaves it in.
        val starts = listOf(found, found.copy(inContext = false)).distinct()
        val failed = mutableListOf<String>()
        for (start in starts) {
            val command = runCatching { RootToShell.helperCommand(start, apk, token) }.getOrElse { return -1 to it.toString() }
            val (port, last) = launch(start.way.args + listOf("-c", command), null)
            if (port > 0) return port to (said + failed).joinToString("\n")
            failed += "the helper said ${last.ifEmpty { "nothing" }}"
        }
        return -1 to (said + failed).joinToString("\n")
    }

    /** What [command] run with [args] gave back, or null when they couldn't be run. */
    private fun answer(args: List<String>, command: String): RootShell.Answer? {
        val process = runCatching { ProcessBuilder(args + listOf("-c", command)).start() }.getOrNull() ?: return null
        return runCatching {
            process.outputStream.close()
            val pool = Executors.newFixedThreadPool(2)
            try {
                val out = pool.submit<String> { process.inputStream.bufferedReader().readText() }
                val err = pool.submit<String> { process.errorStream.bufferedReader().readText() }
                if (!process.waitFor(ASK_S, TimeUnit.SECONDS)) return@runCatching RootShell.Answer(null, "", "")
                RootShell.Answer(process.exitValue(), out.get(1, TimeUnit.SECONDS), err.get(1, TimeUnit.SECONDS))
            } finally {
                process.destroyForcibly()
                pool.shutdownNow()
            }
        }.getOrElse { RootShell.Answer(null, "", it.toString()) }
    }

    /** Runs [command], which becomes the helper; its port, or -1 and what it said. */
    private fun launch(command: List<String>, classPath: String?): Pair<Int, String> {
        val process = runCatching {
            ProcessBuilder(command)
                .redirectErrorStream(true)
                .apply { if (classPath != null) environment()["CLASSPATH"] = classPath }
                .start()
        }.getOrElse { return -1 to "can't start app_process: $it" }
        val output = process.inputStream.bufferedReader()
        val reader = Executors.newSingleThreadExecutor()
        // A warning may come before "ready <port>": of `su`, or of the helper putting something back.
        val said = java.util.Collections.synchronizedList(mutableListOf<String>())
        val port = runCatching {
            reader.submit<Int?> {
                generateSequence { output.readLine() }.take(SAID_LINES)
                    .firstNotNullOfOrNull { line -> ShizukuShellRules.readyPort(line).also { if (it == null) said.add(line) } }
            }.get(READY_S, TimeUnit.SECONDS)
        }.getOrNull()
        reader.shutdownNow()
        if (port == null) {
            process.destroyForcibly()
            return -1 to synchronized(said) { said.lastOrNull { it.isNotBlank() }.orEmpty() }
        }
        helper = process
        thread(name = "elevated-helper-log") {
            runCatching { output.lineSequence().forEach { Log.d("Elevated", "shizuku-helper: $it") } }
        }
        return port to ""
    }

    private fun stopHelper() {
        helper?.let { proc ->
            runCatching {
                if (!proc.waitFor(250, TimeUnit.MILLISECONDS)) {
                    proc.destroyForcibly()
                }
            }
        }
        helper = null
    }

    companion object {
        const val DESCRIPTOR = "app.nectarlink.android.elevated.ShizukuShell"
        const val UID = FIRST_CALL_TRANSACTION
        const val RUN = FIRST_CALL_TRANSACTION + 1
        const val START = FIRST_CALL_TRANSACTION + 2
        /** The app is connected to the helper [START] started. */
        const val REACHED = FIRST_CALL_TRANSACTION + 3
        /** What Shizuku sends when it ends the service (`USER_SERVICE_TRANSACTION_destroy`). */
        const val DESTROY = 16777115
        const val SHELL_UID = 2000
        const val ROOT_UID = 0
        private const val APP_PROCESS = "/system/bin/app_process"
        private const val RUN_S = 30L
        private const val READY_S = 15L
        /** How long one way to the shell user may take to say who it is. */
        private const val ASK_S = 10L
        private const val LEAVE_MS = 500L
        /** How much a starting helper may say before it's ready. */
        private const val SAID_LINES = 50
    }
}

/** What [ShizukuShell] accepts, as plain functions so they're unit-tested. */
object ShizukuShellRules {
    private val TOKEN = Regex("[0-9a-f]{48}")
    private val PACKAGE = Regex("[A-Za-z][A-Za-z0-9_]*(\\.[A-Za-z][A-Za-z0-9_]*)+")
    private val OP = Regex("[A-Z][A-Z0-9_]*")
    private val PERMISSION = Regex("android\\.permission\\.[A-Z][A-Z0-9_]*")
    private val USER = Regex("[0-9]{1,5}")
    private val COMPONENT = Regex("${PACKAGE.pattern}/${PACKAGE.pattern}")

    /** A token [Elevated] makes: 24 random bytes in hex. */
    fun isToken(token: String) = TOKEN.matches(token)

    /**
     * One of the grants [Elevated] runs before the helper starts, for
     * NectarLink's own package and nothing else: `pm grant`, `appops set …
     * allow` and `cmd notification allow_listener|allow_dnd`.
     */
    fun isGrant(command: String): Boolean {
        val w = words(command)
        val own = app.nectarlink.android.BuildConfig.APPLICATION_ID
        return when {
            w.size == 4 && w[0] == "pm" && w[1] == "grant" -> w[2] == own && PERMISSION.matches(w[3])
            w.size == 6 && w[0] == "pm" && w[1] == "grant" && w[2] == "--user" ->
                USER.matches(w[3]) && w[4] == own && PERMISSION.matches(w[5])
            w.size == 5 && w[0] == "appops" && w[1] == "set" && w[4] == "allow" -> w[2] == own && OP.matches(w[3])
            w.size == 4 && w[0] == "cmd" && w[1] == "notification" && w[2] == "allow_dnd" -> w[3] == own
            w.size == 4 && w[0] == "cmd" && w[1] == "notification" && w[2] == "allow_listener" ->
                COMPONENT.matches(w[3]) && w[3].substringBefore('/') == own
            else -> false
        }
    }

    fun words(command: String): List<String> = command.trim().split(Regex("\\s+")).filter(String::isNotEmpty)

    /** The port in the helper's first line (`ready <port>`), if that's what it said. */
    fun readyPort(line: String): Int? =
        line.takeIf { it.startsWith("ready ") }?.removePrefix("ready ")?.trim()?.toIntOrNull()?.takeIf { it in 1..65535 }

    /**
     * The helper service's version for this install: the app's [versionCode]
     * and where its [apk] is, which changes with every update or reinstall
     * (also one with the same version code), so Shizuku replaces a service
     * left running by the install before, whose APK is gone.
     */
    fun serviceVersion(versionCode: Int, apk: String): Int = (31 * versionCode + apk.hashCode()) and Int.MAX_VALUE

    fun serviceVersion(context: Context): Int =
        serviceVersion(app.nectarlink.android.BuildConfig.VERSION_CODE, context.applicationInfo.sourceDir.orEmpty())

    /**
     * The helper Shizuku keeps running, as the app saves it so a process of
     * NectarLink started later reconnects to it (#1246): the [version] of the
     * service that started it, where it listens, and its token.
     */
    data class KeptHelper(val version: Int, val port: Int, val token: String) {
        fun encode() = "$version $port $token"

        /** Whether it's from this install's service ([serviceVersion]); one from an earlier install is stopped, not used. */
        fun isFrom(version: Int) = this.version == version

        companion object {
            /** What [encode] saved, or null when it isn't (an older or damaged value). */
            fun decode(saved: String?): KeptHelper? {
                val parts = saved?.split(' ')?.takeIf { it.size == 3 } ?: return null
                val version = parts[0].toIntOrNull()?.takeIf { it >= 0 } ?: return null
                val port = parts[1].toIntOrNull()?.takeIf { it in 1..65535 } ?: return null
                val token = parts[2].takeIf { isToken(it) } ?: return null
                return KeptHelper(version, port, token)
            }
        }
    }
}
