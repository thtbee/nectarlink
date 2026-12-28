// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import java.io.File
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread
import kotlin.system.exitProcess

/**
 * Looks up the built-in panels' tokens in `DisplayControl` in a child process
 * first ([PanelPower.Probe]). On ColorOS 16 (#1314) the lookup ends the
 * process asking with SIGKILL, which no `runCatching` can catch: the helper
 * itself went with it, and the mirror with the helper. A child that survives
 * says the helper can do it too; one that's killed keeps the helper from ever
 * trying, for the rest of the phone's boot ([RECORD]).
 *
 * Started as `app_process /system/bin app.nectarlink.android.elevated.PanelProbe`
 * by the helper, with the helper's own `CLASSPATH`, as the same user.
 */
internal object PanelProbe {
    /** The probe's outcome for this boot, readable by root and shell helpers both. */
    const val RECORD = "/data/local/tmp/.nectarlink-trial-panel-probe"

    /** The phone's boot, a new value each time it starts. */
    const val BOOT_ID = "/proc/sys/kernel/random/boot_id"

    /** The child: finds the tokens, says how many, and ends. */
    @JvmStatic
    fun main(@Suppress("UNUSED_PARAMETER") args: Array<String>) {
        val count = runCatching { displayTokens(loadDisplayControl()).size }.getOrElse {
            println("no panel tokens: $it")
            System.out.flush()
            exitProcess(1)
        }
        println("${PanelPower.PROBE_OK} $count")
        System.out.flush()
        exitProcess(if (count > 0) 0 else 1)
    }

    @Volatile private var known: PanelPower.Probe? = null

    /**
     * Whether the helper may look up the panels' tokens itself on Android
     * [sdk]: what this boot's probe said, or a probe in a child now. Once per
     * helper, and once per boot when [RECORD] can be kept.
     */
    @Synchronized
    fun probe(sdk: Int): PanelPower.Probe {
        known?.let { return it }
        val bootId = readText(BOOT_ID)?.trim()
        val record = File(RECORD)
        PanelPower.parseProbeRecord(readText(RECORD), bootId, sdk)?.let {
            System.err.println("DisplayControl: this boot's probe said $it")
            known = it
            return it
        }
        val apk = System.getenv("CLASSPATH").orEmpty()
        val (exit, output) = runChild(
            listOf(APP_PROCESS, "/system/bin", PanelProbe::class.java.name),
            mapOf("CLASSPATH" to apk),
            PanelPower.PROBE_TIMEOUT_MS,
        )
        val result = PanelPower.probeResult(exit, output)
        System.err.println(
            when (result) {
                PanelPower.Probe.SAFE -> "DisplayControl: a probe found the panels"
                PanelPower.Probe.KILLED ->
                    "DisplayControl: looking up the panels ended a probe (exit ${exit ?: "none, it hung"}): " +
                        "not trying it in the helper this boot"
                PanelPower.Probe.FAILED -> "DisplayControl: a probe couldn't find the panels: ${output.trim().take(200)}"
            },
        )
        if (bootId != null && bootId.isNotBlank()) {
            // Another user's record from an earlier boot can't be written over, but can go.
            runCatching {
                record.delete()
                record.writeText(PanelPower.probeRecord(bootId, sdk, result))
            }
                .onFailure { System.err.println("can't keep the DisplayControl probe: $it") }
        }
        known = result
        return result
    }

    /**
     * Runs [command] with [env] added, and waits up to [timeoutMs] for it:
     * its exit code (null when it didn't end in time and was stopped) and what
     * it printed.
     */
    fun runChild(command: List<String>, env: Map<String, String>, timeoutMs: Long): Pair<Int?, String> {
        val process = runCatching {
            ProcessBuilder(command).redirectErrorStream(true).apply { environment().putAll(env) }.start()
        }.getOrElse { return 1 to "can't start: $it" }
        val output = StringBuilder()
        // Read to the end, so the child never waits on a full pipe.
        val reader = thread(isDaemon = true, name = "panel-probe") {
            runCatching {
                process.inputStream.bufferedReader().useLines { lines ->
                    lines.forEach { line -> synchronized(output) { if (output.length < MAX_OUTPUT) output.appendLine(line) } }
                }
            }
        }
        val ended = process.waitFor(timeoutMs, TimeUnit.MILLISECONDS)
        if (!ended) process.destroyForcibly()
        reader.join(READ_WAIT_MS)
        return (if (ended) process.exitValue() else null) to synchronized(output) { output.toString() }
    }

    /**
     * `DisplayControl`, a class of the system server whose native half lives
     * in `libandroid_servers`, from the system server's class path
     * ([PanelPower.displayControlClasspath]), with the library loaded for it.
     */
    @android.annotation.SuppressLint("PrivateApi", "DiscouragedPrivateApi", "BlockedPrivateApi")
    fun loadDisplayControl(): Class<*> {
        val factory = Class.forName("com.android.internal.os.ClassLoaderFactory")
        val create = factory.getDeclaredMethod(
            "createClassLoader",
            String::class.java, String::class.java, String::class.java, ClassLoader::class.java,
            Int::class.javaPrimitiveType, Boolean::class.javaPrimitiveType, String::class.java,
        )
        val classpath = PanelPower.displayControlClasspath(System.getenv("SYSTEMSERVERCLASSPATH"))
        val loader = create.invoke(
            null, classpath, null, null, ClassLoader.getSystemClassLoader(), 0, true, null,
        ) as ClassLoader
        val dc = loader.loadClass("com.android.server.display.DisplayControl")
        Runtime::class.java.getDeclaredMethod("loadLibrary0", Class::class.java, String::class.java)
            .apply { isAccessible = true }
            .invoke(Runtime.getRuntime(), dc, "android_servers")
        return dc
    }

    /** Each built-in panel's token, from `DisplayControl` ([dc]). */
    fun displayTokens(dc: Class<*>): List<android.os.IBinder> {
        val ids = dc.getMethod("getPhysicalDisplayIds").invoke(null) as? LongArray ?: LongArray(0)
        val token = dc.getMethod("getPhysicalDisplayToken", Long::class.javaPrimitiveType)
        return buildList { for (id in ids) (token.invoke(null, id) as? android.os.IBinder)?.let(::add) }
    }

    private fun readText(path: String): String? = runCatching { File(path).readText() }.getOrNull()

    private const val APP_PROCESS = "/system/bin/app_process"
    private const val MAX_OUTPUT = 4_096
    private const val READ_WAIT_MS = 1_000L
}
