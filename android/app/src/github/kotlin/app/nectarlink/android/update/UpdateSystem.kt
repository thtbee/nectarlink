// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.update

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.Build
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.calls.CallAudioService
import app.nectarlink.android.diag.Reports
import app.nectarlink.android.mic.MicService
import app.nectarlink.android.mirror.AppWindows
import app.nectarlink.android.mirror.MirrorService
import app.nectarlink.android.mirror.PhoneScreenShare
import app.nectarlink.android.recorder.RecorderService
import app.nectarlink.android.webcam.WebcamService
import app.nectarlink.core.FfiQueueStatus
import app.nectarlink.core.TransferStatus
import app.nectarlink.core.openSignedFeed
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL

/**
 * The network a download would use now. [Unchecked]: there's one, but Android didn't reach the
 * internet through it. That's also so on a working network that blocks the address Android asks.
 */
internal enum class UpdateNetwork { None, Unchecked, Metered, Unmetered }

/** What [AppUpdater] needs from the phone, the network and the rest of the app; tests give their own. */
internal interface UpdateSystem {
    /** Where the updater's own work runs. */
    val main: CoroutineDispatcher

    /** Whether this build updates itself. */
    val enabled: Boolean

    /** The processors this phone runs code for, its own first (`arm64-v8a`). */
    val abis: List<String>

    /** The wall clock, in ms. */
    fun now(): Long
    suspend fun pause(ms: Long)

    /**
     * A connection for `url`, asking for the bytes from `from` on when that's past 0,
     * and only if it changed from `etag` when there's one (a 304 answers otherwise).
     * [direct]: for the project's own address, whose redirects aren't followed. It gives up on
     * connecting sooner, as GitHub has the same.
     */
    fun connect(url: String, from: Long = 0, etag: String? = null, direct: Boolean = false): HttpURLConnection

    /** The feed inside a signed one, or null when its signatures don't hold. */
    fun openFeed(signed: ByteArray): String?
    fun network(): UpdateNetwork

    /** Whether replacing the app now would close it in front of the user or cut something off. */
    fun inUse(): Boolean

    /** Whether this app may install apps (the user allows it once, in Settings). */
    fun canInstall(): Boolean

    /** Hands a checked APK to Android's installer, which answers [AppUpdater.InstallResult]. */
    fun commit(apk: File)

    /** Sends a report that's waiting, and asks about the ones sent. */
    suspend fun followUp()
}

internal class AndroidUpdateSystem(private val context: Context) : UpdateSystem {
    override val main: CoroutineDispatcher get() = Dispatchers.Main.immediate
    override val enabled: Boolean get() = !BuildConfig.DEBUG
    override val abis: List<String> get() = Build.SUPPORTED_ABIS.toList()
    override fun now(): Long = System.currentTimeMillis()
    override suspend fun pause(ms: Long) = delay(ms)

    override fun connect(url: String, from: Long, etag: String?, direct: Boolean): HttpURLConnection {
        if (!url.startsWith("https://")) throw IOException("only https")
        return (URL(url).openConnection() as HttpURLConnection).apply {
            connectTimeout = if (direct) 8_000 else 15_000
            // A stalled connection fails soon, so the download resumes on a fresh one.
            readTimeout = 20_000
            instanceFollowRedirects = !direct
            setRequestProperty("User-Agent", "Nectarlink/${BuildConfig.VERSION_NAME} (Android)")
            setRequestProperty("Accept", "application/vnd.github+json, application/octet-stream")
            if (from > 0) setRequestProperty("Range", "bytes=$from-")
            if (etag != null && etag.length <= 200 && '\r' !in etag && '\n' !in etag) {
                setRequestProperty("If-None-Match", etag)
            }
            // Redirects stay on https (HttpURLConnection never follows one to another
            // protocol); checked again in case that ever changes.
            responseCode
            if (this.url.protocol != "https") throw IOException("only https")
        }
    }

    override fun openFeed(signed: ByteArray): String? = openSignedFeed(signed)

    override fun network(): UpdateNetwork {
        val manager = context.getSystemService(ConnectivityManager::class.java) ?: return UpdateNetwork.None
        val caps = manager.getNetworkCapabilities(manager.activeNetwork) ?: return UpdateNetwork.None
        return when {
            !caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) -> UpdateNetwork.None
            !caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED) -> UpdateNetwork.Unchecked
            caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED) -> UpdateNetwork.Unmetered
            else -> UpdateNetwork.Metered
        }
    }

    override fun inUse(): Boolean {
        if (ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)) return true
        if (MirrorService.session.value.active || AppWindows.anyOpen() || MicService.streaming.value != null) return true
        // Another phone or tablet sees this one's screen: after an update somebody would have to allow it again.
        if (PhoneScreenShare.state.value.shown != null) return true
        if (WebcamService.session.value.let { it.active || it.connecting }) return true
        if (RecorderService.session.value.active || CallAudioService.isCarrying()) return true
        // Not `core.busy`: that also counts what waits for a PC that's off, which can be days.
        val state = (context as NectarlinkApplication).coreIfInitialized()?.state?.value ?: return false
        return state.pcSpeakerRelayOn ||
            state.transfers.any { it.status is TransferStatus.Running || it.status is TransferStatus.Requested } ||
            state.sendQueue.any { it.status is FfiQueueStatus.Sending }
    }

    override fun canInstall(): Boolean = context.packageManager.canRequestPackageInstalls()

    override fun commit(apk: File) {
        val installer = context.packageManager.packageInstaller
        // Earlier tries that Android still waits on: each holds a copy of its APK. What
        // Android says about them from here on is no news.
        InstallSessions.current = InstallSessions.NONE
        installer.mySessions.forEach { old -> runCatching { installer.abandonSession(old.sessionId) } }
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(context.packageName)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
            }
        }
        val id = installer.createSession(params)
        InstallSessions.current = id
        try {
            installer.openSession(id).use { session ->
                apk.inputStream().use { input ->
                    session.openWrite("base.apk", 0, apk.length()).use { output ->
                        input.copyTo(output)
                        session.fsync(output)
                    }
                }
                val done = PendingIntent.getBroadcast(
                    context,
                    id,
                    Intent(context, AppUpdater.InstallResult::class.java),
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE,
                )
                session.commit(done.intentSender)
            }
        } catch (e: Exception) {
            runCatching { installer.abandonSession(id) }
            throw e
        }
    }

    override suspend fun followUp() = Reports.followUp(context)
}

/** Which of Android's install sessions is this process's latest. */
internal object InstallSessions {
    /** No session's ID. */
    const val NONE = Int.MIN_VALUE

    @Volatile var current: Int? = null

    /** Whether an answer about [id] counts: after a restart of the app, any does. */
    fun isCurrent(id: Int): Boolean = current == null || current == id
}
