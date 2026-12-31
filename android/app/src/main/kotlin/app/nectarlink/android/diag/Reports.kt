// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.diag

import android.Manifest
import android.app.usage.UsageStatsManager
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.os.PowerManager
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.core.Device
import app.nectarlink.android.core.LocalNetwork
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.mirror.InputService
import app.nectarlink.core.Link
import app.nectarlink.core.CountInstall
import app.nectarlink.core.CrashCard
import app.nectarlink.core.OutgoingReport
import app.nectarlink.core.ReportDevice
import app.nectarlink.core.ReportOutcome
import app.nectarlink.core.ReportPair
import app.nectarlink.core.crashCardFixedIn
import app.nectarlink.core.dailyCountDue
import app.nectarlink.core.dailyCountForget
import app.nectarlink.core.knownCrashesUrl
import app.nectarlink.core.dailyCountSent
import app.nectarlink.core.reportAnswer
import app.nectarlink.core.reportFollowed
import app.nectarlink.core.reportIssueAnswer
import app.nectarlink.core.reportOutgoing
import app.nectarlink.core.reportPending
import app.nectarlink.core.reportPrepare
import app.nectarlink.core.reportQueued
import app.nectarlink.core.reportQueuedAnswer
import app.nectarlink.core.reportServices
import app.nectarlink.core.ReportAnswer
import app.nectarlink.core.ReportConversation
import app.nectarlink.core.ReportReplyOutcome
import app.nectarlink.core.reportConversations
import app.nectarlink.core.reportLatestAnswer
import app.nectarlink.core.reportReplyAnswer
import app.nectarlink.core.reportReplyRequest
import app.nectarlink.core.reportReplySent
import app.nectarlink.core.reportStart
import app.nectarlink.core.reportThread
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.atomic.AtomicInteger

/**
 * Report a problem on the phone: what the phone says about itself, its
 * checks, and sending a report to the report service
 * (`nectarlink_core::diag::send`). The report itself is built in the core.
 */
object Reports {
    private const val MAX_ANSWER = 16 * 1024
    /** A report's answers on GitHub can be long. */
    private const val MAX_THREAD = 1024 * 1024

    /**
     * Picks which report-service address to try first and remembers whichever
     * one answered for the rest of this app run, so a network that blocks one
     * host doesn't pay its timeout twice.
     */
    internal class ServicePool(private val hosts: () -> List<String>) {
        private val preferred = AtomicInteger(0)

        fun preferredIndex(): Int = preferred.get()

        /**
         * Calls [path] against the remembered host first, falling back to the
         * other address only on [IOException] (DNS, connect/TLS error, timeout),
         * never on an HTTP response (including 4xx/5xx).
         */
        fun call(path: String, send: (String) -> Pair<UShort, ByteArray>): Pair<UShort, ByteArray> {
            val all = hosts()
            check(all.isNotEmpty()) { "no report service addresses" }
            val start = preferred.get().coerceIn(0, all.lastIndex)
            var lastError: IOException? = null
            for (offset in all.indices) {
                val idx = (start + offset) % all.size
                try {
                    val response = send("${all[idx]}$path")
                    preferred.set(idx)
                    return response
                } catch (e: IOException) {
                    lastError = e
                }
            }
            throw lastError!!
        }
    }

    private val service = ServicePool { reportServices() }

    /** This phone, with the checks that explain most connection trouble. */
    fun phone(context: Context): ReportDevice {
        val power = context.getSystemService(PowerManager::class.java)
        val checks = buildList {
            add(pair("notification_access", onOff(NotificationManagerCompat.getEnabledListenerPackages(context).contains(context.packageName))))
            // Off, NectarLink connects only while it's open (#1691).
            add(pair("run_in_background", onOff(app.nectarlink.android.ui.Preferences.isBackgroundServiceEnabled(context))))
            add(pair("battery_unrestricted", onOff(power?.isIgnoringBatteryOptimizations(context.packageName) == true)))
            for ((name, permission) in permissionChecks(Build.VERSION.SDK_INT)) {
                add(pair(name, granted(context, permission)))
            }
            // Android 17: without it no PC on the network can be reached (#1204).
            if (LocalNetwork.needed()) add(pair("local_network", granted(context, LocalNetwork.PERMISSION)))
            add(pair("background_kills", Crashes.backgroundKills(context).toString()))
            // How the PC's taps reach the phone: without either, a mirror only shows the
            // screen, and most "it takes no clicks" reports turn on this (#696).
            add(pair("assist", onOff(InputService.enabled(context))))
            add(pair("elevated", elevatedName(Elevated.state.value)))
        }
        val extra = buildList {
            // What the HarmonyOS check read (#541), on HarmonyOS and Huawei phones.
            app.nectarlink.android.core.HarmonyOs.reportValue(
                app.nectarlink.android.core.HarmonyOs.detected(),
                Build.MANUFACTURER.orEmpty(),
            )?.let { add(pair("harmonyos", it)) }
            (context.applicationContext as? app.nectarlink.android.NectarlinkApplication)?.core?.startTook?.let { add(pair("last start", it)) }
            add(pair("battery saver", onOff(power?.isPowerSaveMode == true)))
            // Whether Android lists Assist while it's off (#931, #892); the Play build always does.
            if (!BuildConfig.PLAY) {
                add(
                    pair(
                        "assist listing",
                        when {
                            app.nectarlink.android.mirror.AssistListing.isAlwaysListed(context) -> "always"
                            app.nectarlink.android.mirror.AssistListing.hidden(context) -> "hidden"
                            else -> "listed"
                        },
                    ),
                )
            }
            if (Build.VERSION.SDK_INT >= 28) {
                val bucket = context.getSystemService(UsageStatsManager::class.java)?.appStandbyBucket
                add(pair("standby bucket", bucketName(bucket)))
            }
        }
        val version = BuildConfig.VERSION_NAME
        return ReportDevice(
            role = "Phone",
            appVersion = version,
            channel = if ("-nightly." in version) "nightly" else "stable",
            install = if (BuildConfig.DEBUG) "debug ${installName()}" else installName(),
            os = "Android ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT})",
            arch = Build.SUPPORTED_ABIS.firstOrNull().orEmpty(),
            hardware = listOf("${Build.MANUFACTURER} ${Build.MODEL}".trim()),
            extra = extra,
            checks = checks,
        )
    }

    /**
     * The runtime permissions a report says are granted or not on Android [sdk], by check
     * name. Only ones the app declares: Android never grants one it doesn't, so a check
     * of it would say "denied" on every phone.
     */
    internal fun permissionChecks(sdk: Int): List<Pair<String, String>> = buildList {
        if (sdk >= 33) add("post_notifications" to Manifest.permission.POST_NOTIFICATIONS)
    }

    /** A paired PC as far as the phone knows it: what it shared when pairing. */
    fun other(device: Device): ReportDevice = ReportDevice(
        id = device.id,
        role = if (device.isAndroid) "Phone" else "PC",
        appVersion = "",
        channel = "",
        install = "",
        os = device.os,
        arch = "",
        hardware = listOfNotNull(device.model),
        extra = listOf(pair("link", linkName(device.link))),
        checks = emptyList(),
    )

    /**
     * Sends a crash report for [card]: the crash, versions, checks and feature health, never
     * the log. True once it's sent or kept to send later. Blocking.
     */
    fun sendCrash(context: Context, card: CrashCard, devices: List<Device>): Boolean {
        // Nothing a PC sent for an earlier report.
        reportStart()
        reportPrepare(card.area, "", "", false, 15, phone(context), devices.map(::other))
        val outgoing = reportOutgoing(card.sig) ?: return false
        return when (deliver(outgoing, follow = true)) {
            is ReportOutcome.Filed, ReportOutcome.Queued, ReportOutcome.Later -> true
            ReportOutcome.Limited, ReportOutcome.Failed -> false
        }
    }

    /** The version that fixes the crash card's crash, if a newer one does. Blocking. */
    fun knownFix(): String? {
        val (status, body) = request(knownCrashesUrl(), follow = true)
        return if (status.toInt() == 200) crashCardFixedIn(body) else null
    }

    /** Posts [outgoing] and says what became of it. Blocking: call it off the main thread. */
    fun deliver(outgoing: OutgoingReport, follow: Boolean = true): ReportOutcome {
        val (status, body) = try {
            serviceRequest("/v1/report", outgoing.body, outgoing.proof)
        } catch (_: IOException) {
            0.toUShort() to ByteArray(0)
        }
        return reportAnswer(outgoing, status, body, follow)
    }

    /**
     * At an update check: sends the report that couldn't go before, and asks
     * which issue queued ones became. Blocking.
     */
    fun followUp(context: Context) {
        dailyCount(context)
        reportPending()?.let { deliver(it) }
        // Replies and closed reports: one GET per followed report, then the
        // answers on one that has news, so the notification can say what.
        val conversations = reportConversations()
        for (followed in reportFollowed()) {
            runCatching {
                val (status, body) = request(followed.url)
                val notice = reportIssueAnswer(followed.rid, status, body) ?: return@runCatching
                val conversation = conversations.firstOrNull { it.rid == followed.rid }
                val answers = conversation?.commentsUrl?.let { url ->
                    runCatching { request(url, null, null, MAX_THREAD) }.getOrNull()
                }
                // A reply the person sent from another device of theirs isn't news.
                val ownReply = answers != null && notice is app.nectarlink.core.ReportNotice.Replied &&
                    reportThread(followed.rid, answers.first, answers.second)?.lastOrNull()?.who == "you"
                if (ownReply) return@runCatching
                // Only an answer that wasn't there at the last check is a reply;
                // a closing comes with the newest one there is.
                val seen = if (notice is app.nectarlink.core.ReportNotice.Replied) followed.comments else 0uL
                val latest = answers?.let { (s, b) -> reportLatestAnswer(followed.rid, s, b, seen) }
                // A comment from someone outside the project isn't announced:
                // its text never shows in the app.
                if (notice is app.nectarlink.core.ReportNotice.Replied && answers?.first?.toInt() == 200 && latest == null) return@runCatching
                ReportNotices.show(context, notice, followed.rid, latest, conversation?.canReply == true)
            }
        }
        for (rid in reportQueued()) {
            runCatching {
                val (status, body) = serviceRequest("/v1/report/$rid")
                reportQueuedAnswer(rid, status, body)
            }
        }
    }

    internal const val PREFS = "reports"
    internal const val KEY_DAILY_COUNT = "daily_count"
    /** Legacy UTC-day marker, retired when the choice is saved. */
    private const val KEY_DAILY_COUNT_STARTED = "daily_count_started"
    private const val KEY_COUNT_ENABLED_AT = "daily_count_enabled_at"
    private const val KEY_PLAY_COUNT_CHOICE = "play_count_choice"

    /** Where this build came from, for a report: GitHub's APK, Google Play or F-Droid. */
    internal fun installName(store: String = BuildConfig.STORE): String = when (store) {
        "play" -> "play"
        "fdroid" -> "fdroid"
        else -> "apk"
    }

    /**
     * Google Play build: off until the user switches it on, on setup's last page or in Settings.
     * A default-on install from GitHub doesn't count as a yes.
     */
    private fun dailyCountUnanswered(context: Context): Boolean = BuildConfig.PLAY &&
        !context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).contains(KEY_PLAY_COUNT_CHOICE)

    fun dailyCountOn(context: Context): Boolean = !dailyCountUnanswered(context) &&
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(KEY_DAILY_COUNT, BuildConfig.DAILY_COUNT_DEFAULT)

    fun setDailyCount(context: Context, on: Boolean) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().apply {
            putBoolean(KEY_DAILY_COUNT, on)
            remove(KEY_DAILY_COUNT_STARTED)
            if (BuildConfig.PLAY) putBoolean(KEY_PLAY_COUNT_CHOICE, true)
            if (on) putLong(KEY_COUNT_ENABLED_AT, System.currentTimeMillis()) else remove(KEY_COUNT_ENABLED_AT)
        }.apply()
        // Off: the install's count ID goes, so turning it on again makes a new one.
        if (!on) runCatching { dailyCountForget() }
    }

    /**
     * Sends today's count (`nectarlink_core::diag::usage`) once a day: version, Android version
     * and phone model, how features did yesterday, and the install's count ID: random, made
     * the first time a count goes (only while it's on), and sent nowhere else. Blocking.
     */
    private fun dailyCount(context: Context) {
        // Debug builds and test runs aren't installs.
        if (BuildConfig.DEBUG) return
        if (!dailyCountOn(context)) {
            // Off (the F-Droid build's default): no count ID is kept.
            runCatching { dailyCountForget() }
            return
        }
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val installed = context.packageManager.getPackageInfo(context.packageName, 0).firstInstallTime
        val enabledAt = maxOf(installed, prefs.getLong(KEY_COUNT_ENABLED_AT, 0L))
        if (!FollowUpSchedule.firstCountDue(enabledAt, System.currentTimeMillis())) return
        val version = BuildConfig.VERSION_NAME
        val install = CountInstall(
            app = version,
            channel = if ("-nightly." in version) "nightly" else "stable",
            platform = "android",
            os = "Android ${Build.VERSION.RELEASE}",
            hardware = "${Build.MANUFACTURER} ${Build.MODEL}".trim(),
        )
        val count = dailyCountDue(install) ?: return
        val (status, _) = try {
            serviceRequest("/v1/ping", count.body, count.proof)
        } catch (_: IOException) {
            return
        }
        // Counted, or refused for good: either way, not again today.
        if (status.toInt() < 500 && status.toInt() != 429) dailyCountSent()
    }

    private fun serviceRequest(
        path: String,
        body: String? = null,
        proof: String? = null,
        maxBytes: Int = MAX_ANSWER,
    ): Pair<UShort, ByteArray> = service.call(path) { url -> request(url, body, proof, maxBytes) }

    /** [follow]: the repository may have another address by now. Never off https (HttpURLConnection keeps to the protocol). */
    private fun request(
        url: String,
        body: String? = null,
        proof: String? = null,
        maxBytes: Int = MAX_ANSWER,
        follow: Boolean = false,
    ): Pair<UShort, ByteArray> {
        if (!url.startsWith("https://")) throw IOException("only https")
        val connection = (URL(url).openConnection() as HttpURLConnection).apply {
            connectTimeout = 8_000
            readTimeout = 15_000
            instanceFollowRedirects = follow
            setRequestProperty("User-Agent", "Nectarlink/${BuildConfig.VERSION_NAME} (Android)")
            setRequestProperty("Accept", "application/json")
        }
        try {
            if (body != null) {
                val bytes = body.toByteArray(Charsets.UTF_8)
                connection.requestMethod = "POST"
                connection.doOutput = true
                connection.setFixedLengthStreamingMode(bytes.size)
                connection.setRequestProperty("Content-Type", "application/json")
                connection.setRequestProperty("X-Proof", proof.orEmpty())
                connection.outputStream.use { it.write(bytes) }
            }
            val status = connection.responseCode
            if (status < 100) throw IOException("no status")
            val stream = if (status >= 400) connection.errorStream else connection.inputStream
            val body = stream?.use { input ->
                val out = ByteArrayOutputStream()
                val buffer = ByteArray(4096)
                while (out.size() <= maxBytes) {
                    val read = input.read(buffer)
                    if (read < 0) break
                    out.write(buffer, 0, read)
                }
                out.toByteArray()
            } ?: ByteArray(0)
            return status.toUShort() to body
        } finally {
            connection.disconnect()
        }
    }

    /** The reports this phone sent and still follows, newest first. */
    fun conversations(): List<ReportConversation> = reportConversations()

    /** The answers on [conversation], or null when GitHub couldn't be reached. Blocking. */
    fun thread(conversation: ReportConversation): List<ReportAnswer>? {
        val url = conversation.commentsUrl ?: return null
        return try {
            val (status, body) = request(url, null, null, MAX_THREAD)
            reportThread(conversation.rid, status, body)
        } catch (_: IOException) {
            null
        }
    }

    /** Sends the person's reply to report [rid]. Blocking: proving it takes about a second. */
    fun reply(rid: String, text: String): ReportReplyOutcome {
        val request = reportReplyRequest(rid, text) ?: return ReportReplyOutcome.REFUSED
        val status = try {
            serviceRequest(request.path, request.body, request.proof).first
        } catch (_: IOException) {
            0.toUShort()
        }
        val outcome = reportReplyAnswer(status)
        if (outcome == ReportReplyOutcome.SENT) reportReplySent(rid)
        return outcome
    }

    private fun pair(name: String, value: String) = ReportPair(name, value)

    private fun onOff(on: Boolean) = if (on) "on" else "off"

    private fun granted(context: Context, permission: String) =
        if (ContextCompat.checkSelfPermission(context, permission) == PackageManager.PERMISSION_GRANTED) "granted" else "denied"

    internal fun elevatedName(state: Elevated.State): String = when (state) {
        Elevated.State.NotSetUp -> "not_set_up"
        Elevated.State.Waiting -> "waiting"
        Elevated.State.Starting -> "starting"
        Elevated.State.Running -> "running"
        is Elevated.State.Failed -> "failed_" + state.reason.name.replace(Regex("(?<=[a-z])(?=[A-Z])"), "_").lowercase()
    }

    internal fun bucketName(bucket: Int?): String = when (bucket) {
        UsageStatsManager.STANDBY_BUCKET_ACTIVE -> "active"
        UsageStatsManager.STANDBY_BUCKET_WORKING_SET -> "working_set"
        UsageStatsManager.STANDBY_BUCKET_FREQUENT -> "frequent"
        UsageStatsManager.STANDBY_BUCKET_RARE -> "rare"
        45 -> "restricted"
        null -> "unknown"
        else -> "other"
    }

    private fun linkName(link: Link): String = when (link) {
        is Link.Online -> "online"
        else -> link.javaClass.simpleName.lowercase()
    }
}
