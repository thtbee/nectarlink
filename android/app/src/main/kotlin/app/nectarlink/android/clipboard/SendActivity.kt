// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.clipboard

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Process
import android.text.Html
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.IntentCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.lifecycleScope
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.core.CoreStatus
import app.nectarlink.android.core.Device
import app.nectarlink.android.core.whole
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.files.ANY_FILE
import app.nectarlink.android.files.OutgoingFiles
import app.nectarlink.android.files.pick
import app.nectarlink.android.ui.Preferences
import app.nectarlink.android.ui.finishOverlay
import app.nectarlink.android.ui.theme.NectarlinkTheme
import java.security.MessageDigest
import java.security.SecureRandom
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Sends to the connected PCs: files or text shared from another app, or the
 * clipboard (from the Quick Settings tile or the connection notification).
 * Files go the moment they're shared. A shared link, map location or text
 * asks first, showing what goes where: any app can open this screen, not only
 * the share sheet, and those open a page or replace the PC's clipboard. With
 * several PCs online, the user picks one in the same sheet. File progress
 * and the confirmation are notifications.
 */
class SendActivity : ComponentActivity() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private var sent = false
    private val pickFilesLauncher = registerForActivityResult(
        androidx.activity.result.contract.ActivityResultContracts.OpenMultipleDocuments(),
    ) { uris ->
        if (uris.isNullOrEmpty()) {
            closeActivity()
        } else {
            runWhenCoreReady { sendFiles(uris, fromApp = false) }
        }
    }

    private fun pickFiles() {
        if (!pickFilesLauncher.pick(this, ANY_FILE)) closeActivity()
    }

    internal enum class CoreReadyOutcome {
        Ready,
        Failed,
        TimedOut,
    }

    private sealed interface SharePayload {
        data class Files(val uris: List<Uri>) : SharePayload

        data class Link(val url: String, val text: String) : SharePayload

        data class Text(val text: String, val html: String?) : SharePayload
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val intent = intent ?: return closeActivity()
        if (intent.action == ACTION_SEND_CLIPBOARD) {
            if (!isTrustedInternalCall(intent)) {
                closeActivity()
                return
            }
            (application as NectarlinkApplication).core.start()
            // The clipboard is read in onWindowFocusChanged.
            return
        }
        if (intent.action == ACTION_SEND_FILES) {
            if (!isTrustedInternalCall(intent)) {
                closeActivity()
                return
            }
            (application as NectarlinkApplication).core.start()
            if (savedInstanceState == null) pickFiles()
            return
        }
        val payload = parseSharePayload(intent)
        if (payload == null && isEmptySendToPc(intent)) {
            // A PC tapped in the app icon's menu: nothing to share yet, so pick files for it.
            (application as NectarlinkApplication).core.start()
            if (savedInstanceState == null) pickFiles()
            return
        }
        if (payload == null) {
            val msg = if (intent.action == Intent.ACTION_SEND_MULTIPLE) {
                getString(R.string.transfer_nothing)
            } else {
                getString(R.string.clip_nothing_shared)
            }
            finishWith(msg)
            return
        }

        runWhenCoreReady { dispatchImmediate(payload) }
    }

    private fun isEmptySendToPc(intent: Intent): Boolean =
        intent.action == Intent.ACTION_SEND && !intent.getStringExtra(EXTRA_PC_ID).isNullOrBlank() &&
            !intent.hasExtra(Intent.EXTRA_STREAM) && !intent.hasExtra(Intent.EXTRA_TEXT)

    private fun isTrustedInternalCall(intent: Intent): Boolean {
        if (!isValidInternalToken(internalToken(this), intent.getStringExtra(EXTRA_INTERNAL_TOKEN))) {
            return false
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            val uid = launchedFromUid
            if (uid != Process.myUid() && uid != Process.SYSTEM_UID && !isSystemUid(uid)) {
                return false
            }
        }
        return true
    }

    // The token is what keeps other apps out: it's random and only in this app's
    // private preferences. The uid only narrows it further. A caller that doesn't
    // share its identity reports -1, and launchers starting our own pinned and
    // Direct Share shortcuts are such callers, so -1 passes here.
    private fun isSystemUid(uid: Int): Boolean {
        if (uid <= 0 || uid == Process.SYSTEM_UID) return true
        val pkgs = runCatching { packageManager.getPackagesForUid(uid) }.getOrNull().orEmpty()
        return pkgs.any { pkg ->
            val info = runCatching { packageManager.getApplicationInfo(pkg, 0) }.getOrNull()
            info != null && (info.flags and (ApplicationInfo.FLAG_SYSTEM or ApplicationInfo.FLAG_UPDATED_SYSTEM_APP)) != 0
        }
    }

    private fun grantedUrisInIntent(intent: Intent): Set<Uri> = buildSet {
        intent.data?.let { add(it) }
        val clip = intent.clipData
        if (clip != null) {
            for (i in 0 until clip.itemCount) {
                clip.getItemAt(i)?.uri?.let { add(it) }
            }
        }
    }

    /**
     * Only streams the sharing app granted us (Android adds the grant and the
     * ClipData for every shared stream), and never from providers holding
     * messages, contacts or settings, or our own: so another app can't make
     * us send what it couldn't read itself. No check of the sharer's own
     * access: MediaProvider enforces that inside, so Android can't answer it
     * for a gallery sharing its photos, and refusing those would break the
     * share sheet.
     */
    private fun allowedIncomingStreams(intent: Intent, raw: List<Uri>): List<Uri> {
        val hasGrantFlag = (intent.flags and Intent.FLAG_GRANT_READ_URI_PERMISSION) != 0
        return filterGrantedStreamUris(
            hasReadGrantFlag = hasGrantFlag,
            streams = raw,
            clipUris = grantedUrisInIntent(intent),
            schemeOf = { it.scheme },
            authorityOf = { it.authority },
            appPackage = packageName,
        )
    }

    private fun parseSharePayload(intent: Intent): SharePayload? = when (intent.action) {
        Intent.ACTION_VIEW -> {
            val uri = intent.data
            if (uri != null && uri.scheme?.lowercase() == "geo") {
                val geo = uri.toString()
                SharePayload.Link(url = geo, text = geo)
            } else {
                null
            }
        }
        Intent.ACTION_SEND -> {
            val stream = IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java)
            val validStreams = if (stream != null) allowedIncomingStreams(intent, listOf(stream)) else emptyList()
            val text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString()?.whole()
            val html = intent.getStringExtra(Intent.EXTRA_HTML_TEXT)?.takeIf(String::isNotBlank)?.whole()
            val link = text?.let(::handoffUrl)
            when {
                validStreams.isNotEmpty() -> SharePayload.Files(uris = validStreams)
                stream != null -> null
                !text.isNullOrBlank() && link != null -> SharePayload.Link(url = link, text = text)
                !text.isNullOrBlank() -> SharePayload.Text(text = text, html = html?.takeIf { readsAs(it, text) })
                else -> null
            }
        }
        Intent.ACTION_SEND_MULTIPLE -> {
            val streams = IntentCompat.getParcelableArrayListExtra(intent, Intent.EXTRA_STREAM, Uri::class.java)
            val validStreams = if (streams.isNullOrEmpty()) emptyList() else allowedIncomingStreams(intent, streams)
            if (validStreams.isEmpty()) {
                null
            } else {
                SharePayload.Files(uris = validStreams)
            }
        }
        else -> null
    }

    /**
     * Ensures [Core] has finished loading paired PCs before dispatching a share:
     * on a cold process start, `core.state` begins as [CoreStatus.Starting]
     * with an empty device list until startup finishes on a background thread.
     */
    private fun runWhenCoreReady(action: () -> Unit) {
        val core = (application as NectarlinkApplication).core
        if (core.state.value.status is CoreStatus.Ready) {
            action()
            return
        }
        scope.launch {
            val (outcome, failure) = awaitCoreReadyOutcome(
                statuses = core.state.map { it.status },
                start = { core.start() },
            )
            if (isFinishing || isDestroyed) return@launch
            if (!lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)) {
                closeActivity()
                return@launch
            }
            when (outcome) {
                CoreReadyOutcome.Ready -> action()
                CoreReadyOutcome.Failed -> finishWith(getString(R.string.core_failed, failure.orEmpty()))
                CoreReadyOutcome.TimedOut -> finishWith(getString(R.string.clip_no_pc))
            }
        }
    }

    private fun dispatchImmediate(payload: SharePayload) {
        when (payload) {
            is SharePayload.Files -> sendFiles(payload.uris, fromApp = true)
            is SharePayload.Link -> sendLink(payload.url, payload.text)
            is SharePayload.Text -> confirmText(payload.text, payload.html)
        }
    }

    /** What's asked now, or null while something is on its way or there was nothing to ask. */
    private var asking by mutableStateOf<ShareAsk?>(null)
    private var sheetSet = false

    /** Shows [ask] in a sheet. A tap on a device there sends; closing it sends nothing. */
    private fun ask(ask: ShareAsk) {
        sent = true
        asking = ask.copy(
            preview = ask.preview?.let(::sharePreview),
            onPick = { device ->
                asking = null
                ask.onPick(device)
            },
        )
        if (sheetSet) return
        sheetSet = true
        enableEdgeToEdge()
        val preferences = Preferences(this)
        setContent {
            val appearance by preferences.appearance.collectAsStateWithLifecycle()
            NectarlinkTheme(appearance = appearance) {
                asking?.let { SendSheet(it, onDismiss = ::closeActivity) }
            }
        }
    }

    /**
     * Shared text goes to a PC's clipboard once the user says so. With several PCs they pick
     * one, or all of them.
     */
    private fun confirmText(text: String, html: String?) {
        val core = (application as NectarlinkApplication).core
        val explicit = targetPcId()
        val all = core.state.value.devices
        val targets = if (explicit != null) {
            all.filter { it.id == explicit }
        } else {
            all.filter { it.online }.ifEmpty { all }
        }
        if (targets.isEmpty()) {
            finishWith(getString(R.string.clip_no_pc))
            return
        }
        ask(
            ShareAsk(
                title = targets.singleOrNull()?.let { getString(R.string.share_confirm_text, it.name) } ?: getString(R.string.share_pick_text),
                preview = text,
                action = getString(R.string.share_confirm_send),
                targets = targets,
                toAll = targets.size > 1,
                onPick = { device -> send(text, html, device?.id) },
            ),
        )
    }

    /** A link opens on one of [pcs] once the user says so. */
    private fun confirmLink(pcs: List<Device>, url: String) {
        val core = (application as NectarlinkApplication).core
        ask(
            ShareAsk(
                title = pcs.singleOrNull()?.let { getString(R.string.share_confirm_link, it.name) } ?: getString(R.string.link_pick_pc),
                preview = url,
                action = getString(R.string.clip_action_open),
                targets = pcs,
                onPick = { device ->
                    if (device == null) closeActivity() else scope.launch { finishWith(core.openLinkOnPc(device.id, url)) }
                },
            ),
        )
    }

    private fun targetPcId(): String? {
        val explicit = intent?.getStringExtra(EXTRA_PC_ID)?.takeIf { it.isNotBlank() }
        if (explicit != null) return explicit
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            val shortcutId = intent?.getStringExtra(Intent.EXTRA_SHORTCUT_ID)
            DirectShareTargets.pcIdFromShortcutId(shortcutId)?.let { return it }
        }
        return null
    }

    /**
     * Files go to one PC: the connected one, or the one the user picks (queueing if offline).
     * [fromApp]: another app handed them over, so the PC only saves them.
     */
    private fun sendFiles(uris: List<Uri>, fromApp: Boolean) {
        sent = true
        val core = (application as NectarlinkApplication).core
        val allPcs = core.state.value.devices
        val named = targetPcId()
        if (named != null) {
            val chosen = allPcs.find { it.id == named }
            // A shortcut on the home screen outlives its PC: never send to another one instead.
            if (chosen == null) finishWith(getString(R.string.error_not_paired)) else sendFilesTo(chosen, uris, fromApp)
            return
        }
        val pcs = allPcs.filter { it.online }.ifEmpty { allPcs }
        when (pcs.size) {
            0 -> finishWith(getString(R.string.clip_no_pc))
            1 -> sendFilesTo(pcs[0], uris, fromApp)
            else -> ask(
                ShareAsk(
                    title = getString(R.string.transfer_pick_pc),
                    preview = null,
                    action = getString(R.string.share_confirm_send),
                    targets = pcs,
                    onPick = { pc -> if (pc == null) closeActivity() else sendFilesTo(pc, uris, fromApp) },
                ),
            )
        }
    }

    /**
     * Starts the transfer and closes once every URI has been opened: finishing
     * earlier lets Android revoke this screen's temporary read URI grants
     * before [OutgoingFiles.open] finishes opening every item in a multi-file
     * share. A connected PC's progress and the confirmation show as
     * notifications; an offline one queues, and says so.
     */
    private fun sendFilesTo(pc: Device, uris: List<Uri>, fromApp: Boolean) {
        val core = (application as NectarlinkApplication).core
        val close = {
            if (!isFinishing && !isDestroyed) {
                closeActivity()
            }
        }
        // A provider that never answers mustn't leave this see-through screen
        // over the app, taking its touches: past the wait it closes anyway.
        scope.launch {
            delay(OPEN_WAIT_MS)
            close()
        }
        core.sendFiles(pc.id, uris, fromApp, showOfflineToast = true) { runOnUiThread(close) }
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        val currentIntent = intent ?: return
        if (!hasFocus || sent || currentIntent.action != ACTION_SEND_CLIPBOARD) return
        if (!isTrustedInternalCall(currentIntent)) {
            closeActivity()
            return
        }
        sent = true
        sendCurrentClipboard(this, scope, targetPcId()) { closeActivity() }
    }

    /**
     * A shared link, video with timestamp, or map location opens on the PC
     * (the one that takes links; the user picks when there are several).
     * With no such PC, it goes to the clipboard like other text.
     */
    private fun sendLink(url: String, text: String) {
        sent = true
        val core = (application as NectarlinkApplication).core
        when (val target = linkTarget(core.state.value.devices, targetPcId())) {
            LinkTarget.NotPaired -> finishWith(getString(R.string.error_not_paired))
            LinkTarget.AsText -> confirmText(text, null)
            is LinkTarget.OpenOn -> confirmLink(target.pcs, url)
        }
    }

    private fun send(text: String, html: String?, pcId: String?) {
        val core = (application as NectarlinkApplication).core
        scope.launch { finishWith(core.sendClipboard(text, pcId, html)) }
    }

    private fun finishWith(message: String) {
        sent = true
        Toast.makeText(applicationContext, message, Toast.LENGTH_SHORT).show()
        closeActivity()
    }

    /**
     * Removes our standalone task from Recents when launched with [Intent.FLAG_ACTIVITY_NEW_TASK]
     * (MIUI/HyperOS otherwise keeps a blank "Send with NectarLink" card, #1146), while leaving
     * another app's task intact when started from the system share sheet.
     */
    private fun closeActivity() {
        finishOverlay()
    }

    /**
     * Left without an answer: it closes, and nothing is sent. Kept, Android would bring this
     * one back for the next text shared straight to it, and Send would send the old text.
     */
    override fun onStop() {
        super.onStop()
        if (asking != null && !isChangingConfigurations) closeActivity()
    }

    override fun onDestroy() {
        scope.cancel()
        super.onDestroy()
    }

    internal sealed interface LinkTarget {
        data object NotPaired : LinkTarget
        data object AsText : LinkTarget
        data class OpenOn(val pcs: List<Device>) : LinkTarget
    }

    companion object {
        /**
         * Where a shared link goes: never another PC when a shortcut or caller
         * named one that is no longer paired.
         */
        internal fun linkTarget(devices: List<Device>, chosenPcId: String?): LinkTarget {
            if (chosenPcId != null) {
                val pc = devices.find { it.id == chosenPcId } ?: return LinkTarget.NotPaired
                return if (!pc.online || pc.has("device.links_to_pc")) {
                    LinkTarget.OpenOn(listOf(pc))
                } else {
                    LinkTarget.AsText
                }
            }
            val onlineLinkPcs = devices.filter { it.online && it.has("device.links_to_pc") }
            val pcs = onlineLinkPcs.ifEmpty {
                if (devices.none { it.online }) devices else emptyList()
            }
            return if (pcs.isEmpty()) LinkTarget.AsText else LinkTarget.OpenOn(pcs)
        }

        /**
         * The longest a cold-started share waits for [Core] to load paired PCs
         * before dispatching, matching [app.nectarlink.android.service.StartupReceiver].
         */
        private const val START_WAIT_MS = 8_000L

        internal suspend fun awaitCoreReadyOutcome(
            statuses: Flow<CoreStatus>,
            start: () -> Unit = {},
            timeoutMs: Long = START_WAIT_MS,
        ): Pair<CoreReadyOutcome, String?> {
            start()
            val status = withTimeoutOrNull(timeoutMs) {
                statuses.first { it !is CoreStatus.Starting }
            }
            return when (status) {
                is CoreStatus.Ready -> CoreReadyOutcome.Ready to null
                is CoreStatus.Failed -> CoreReadyOutcome.Failed to status.message
                CoreStatus.Starting, null -> CoreReadyOutcome.TimedOut to null
            }
        }

        /**
         * The longest [sendFilesTo] keeps the screen while shared files open.
         * A gallery opens in milliseconds; a cloud file that has to download
         * first can take longer, and past this its grant may go with the screen.
         */
        private const val OPEN_WAIT_MS = 10_000L

        /** The most of a shared text or link the confirmation shows: a few pages, which it scrolls. */
        internal const val PREVIEW_CHARS = 10_000

        /** What the confirmation shows of [text]: trimmed, and cut short when long. */
        internal fun sharePreview(text: String): String {
            val trimmed = text.trim()
            if (trimmed.length <= PREVIEW_CHARS) return trimmed
            var end = PREVIEW_CHARS
            // Never between the two halves of a surrogate pair.
            if (Character.isHighSurrogate(trimmed[end - 1])) end--
            return trimmed.substring(0, end).trimEnd() + "…"
        }

        /** What a list's items start with, in text made from one. */
        private val BULLETS = Regex("(?m)^[ \\t\\u00a0]*[•◦▪‣*-][ \\t\\u00a0]+")
        private val SPACES = Regex("[\\s\\u00a0]+")

        /** The most HTML that's compared, as it holds up the question; more than that stays here. */
        internal const val COMPARED_CHARS = 200_000

        /**
         * Whether [html] says what [text] does, apart from its formatting. The confirmation
         * only shows the text, while a rich text editor on the PC pastes the HTML: one that
         * says something else, or holds a picture, isn't what the user agreed to send.
         */
        internal fun readsAs(html: String, text: String): Boolean {
            if (html.length > COMPARED_CHARS || text.length > COMPARED_CHARS) return false
            fun words(s: String) = s.replace(BULLETS, "").replace(SPACES, " ").trim()
            // Another app wrote it: what Android can't read isn't sent either.
            return runCatching {
                words(Html.fromHtml(html, Html.FROM_HTML_MODE_LEGACY).toString()) == words(text)
            }.getOrDefault(false)
        }

        /** The text as a web link, if it's one (apps often share "Title https://…"). */
        fun webLink(text: String): String? {
            // Only a link alone or after a short title. Don't split a whole shared document.
            val trimmed = text.trim()
            var start = 0
            var words = 1
            for (space in Regex("\\s+").findAll(trimmed)) {
                if (++words > 12) return null
                start = space.range.last + 1
            }
            if (trimmed.length - start !in 9..4096) return null
            return trimmed.substring(start).takeIf {
                it.startsWith("https://", ignoreCase = true) || it.startsWith("http://", ignoreCase = true)
            }
        }

        /**
         * Extracts a Handoff URL (web link, YouTube/video URL with timestamp,
         * `geo:` map URI, or street address converted to `geo:`) from shared text.
         */
        fun handoffUrl(text: String): String? {
            app.nectarlink.core.extractHandoffLink(text)?.let { return it.url }
            val suggestion = app.nectarlink.core.classifyClip(text)
            if (suggestion?.kind == app.nectarlink.core.ClipKind.STREET_ADDRESS) {
                return "geo:0,0?q=${Uri.encode(text.trim())}"
            }
            return webLink(text)
        }

        const val ACTION_SEND_CLIPBOARD = "app.nectarlink.action.SEND_CLIPBOARD"
        const val ACTION_SEND_FILES = "app.nectarlink.action.SEND_FILES"
        const val EXTRA_PC_ID = "app.nectarlink.extra.PC_ID"
        internal const val INTERNAL_LAUNCH_FLAGS =
            Intent.FLAG_ACTIVITY_NEW_TASK or
                Intent.FLAG_ACTIVITY_NO_ANIMATION or
                Intent.FLAG_ACTIVITY_EXCLUDE_FROM_RECENTS
        private const val EXTRA_INTERNAL_TOKEN = "app.nectarlink.extra.INTERNAL_TOKEN"
        private const val PREFS_INTERNAL = "send_activity_internal"
        private const val KEY_TOKEN = "token"

        internal fun isValidInternalToken(expected: String, given: String?): Boolean {
            if (expected.isEmpty() || given.isNullOrEmpty()) return false
            return MessageDigest.isEqual(
                expected.toByteArray(Charsets.UTF_8),
                given.toByteArray(Charsets.UTF_8),
            )
        }

        internal fun <U> filterGrantedStreamUris(
            hasReadGrantFlag: Boolean,
            streams: List<U>,
            clipUris: Set<U>,
            schemeOf: (U) -> String?,
            authorityOf: (U) -> String?,
            appPackage: String,
        ): List<U> {
            if (!hasReadGrantFlag) return emptyList()
            return streams.filter { u ->
                u in clipUris && OutgoingFiles.isAllowedShareUri(schemeOf(u), authorityOf(u), appPackage)
            }
        }

        @Synchronized
        private fun internalToken(context: Context): String {
            val prefs = context.applicationContext.getSharedPreferences(PREFS_INTERNAL, Context.MODE_PRIVATE)
            val existing = prefs.getString(KEY_TOKEN, null)
            if (!existing.isNullOrEmpty()) return existing
            val bytes = ByteArray(24)
            SecureRandom().nextBytes(bytes)
            val generated = bytes.joinToString("") { "%02x".format(it) }
            prefs.edit().putString(KEY_TOKEN, generated).commit()
            return generated
        }

        /**
         * Reads and sends the clipboard directly from an already-focused in-app screen
         * (e.g. Home) so tapping Send clipboard never flashes a translucent trampoline
         * activity or creates a second Recents task (#1146).
         */
        fun sendClipboardNow(context: Context, pcId: String? = null) {
            sendCurrentClipboard(context, ProcessLifecycleOwner.get().lifecycleScope, pcId) {}
        }

        private fun sendCurrentClipboard(
            context: Context,
            scope: CoroutineScope,
            pcId: String?,
            onDone: () -> Unit,
        ) {
            val app = context.applicationContext as NectarlinkApplication
            val done: (String) -> Unit = { message ->
                Toast.makeText(app, message, Toast.LENGTH_SHORT).show()
                onDone()
            }
            val directClip = PhoneClipboard.read(context)
            if (directClip == PhoneClipboard.Read.Empty && !Elevated.helperRunning) {
                done(context.getString(R.string.clip_empty))
                return
            }
            if (directClip == PhoneClipboard.Read.Private) {
                done(context.getString(R.string.clip_private))
                return
            }
            scope.launch {
                val clip = if (directClip == PhoneClipboard.Read.Empty) {
                    // Some phones (such as HyperOS) hide clips copied before the app opened
                    // from the app itself; fall back to the running Elevated helper (#1315).
                    PhoneClipboard.fromElevatedRead(
                        withContext(Dispatchers.IO) { Elevated.readClipboard() },
                        PhoneClipboard.syncPasswords(context),
                    )
                } else {
                    directClip
                }
                when (clip) {
                    is PhoneClipboard.Read.Text,
                    is PhoneClipboard.Read.Image,
                    is PhoneClipboard.Read.Sensitive,
                    -> {
                        // Read image bytes immediately while this window still holds the
                        // temporary clipboard URI grant, before awaiting cold Core startup.
                        val preloadedImage = if (clip is PhoneClipboard.Read.Image) {
                            when (val read = withContext(Dispatchers.IO) { PhoneClipboard.readImage(context, clip.uri) }) {
                                is PhoneClipboard.ImageResult.Ready -> read.image
                                PhoneClipboard.ImageResult.TooLarge -> {
                                    done(context.getString(R.string.clip_image_too_large))
                                    return@launch
                                }
                                PhoneClipboard.ImageResult.Unreadable -> {
                                    done(context.getString(R.string.clip_image_unreadable))
                                    return@launch
                                }
                            }
                        } else {
                            null
                        }
                        if (app.core.state.value.status !is CoreStatus.Ready) {
                            val (outcome, failure) = awaitCoreReadyOutcome(
                                statuses = app.core.state.map { it.status },
                                start = { app.core.start() },
                            )
                            when (outcome) {
                                CoreReadyOutcome.Ready -> {}
                                CoreReadyOutcome.Failed -> {
                                    done(context.getString(R.string.core_failed, failure.orEmpty()))
                                    return@launch
                                }
                                CoreReadyOutcome.TimedOut -> {
                                    done(context.getString(R.string.clip_no_pc))
                                    return@launch
                                }
                            }
                        }
                        val message = when (clip) {
                            is PhoneClipboard.Read.Text -> app.core.sendClipboard(clip.text, pcId, clip.html)
                            is PhoneClipboard.Read.Image -> app.core.sendClipboardImage(preloadedImage!!, pcId)
                            is PhoneClipboard.Read.Sensitive -> app.core.sendClipboardSensitive(clip.text, pcId)
                            else -> return@launch
                        }
                        done(message)
                    }
                    PhoneClipboard.Read.Private -> done(context.getString(R.string.clip_private))
                    PhoneClipboard.Read.Empty -> done(context.getString(R.string.clip_empty))
                }
            }
        }

        /**
         * What was dropped onto the app (#1237) as a share to this screen, so it
         * takes the share sheet's path: the same PC choice, the same question
         * before text or a link goes, and the same checks on the files. Files
         * carry their read grant from the drop; [pcId] sends to that device.
         */
        internal fun dropIntent(context: Context, plan: ShareDrops.Plan<Uri>, pcId: String?): Intent {
            val intent = Intent(context, SendActivity::class.java)
            when (plan) {
                is ShareDrops.Plan.Files -> {
                    val uris = plan.uris
                    if (uris.size == 1) {
                        intent.setAction(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, uris[0])
                    } else {
                        intent.setAction(Intent.ACTION_SEND_MULTIPLE)
                            .putParcelableArrayListExtra(Intent.EXTRA_STREAM, ArrayList(uris))
                    }
                    intent.type = "*/*"
                    intent.clipData = ClipData.newRawUri(null, uris[0]).apply {
                        uris.drop(1).forEach { addItem(ClipData.Item(it)) }
                    }
                    intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                }
                is ShareDrops.Plan.Text -> {
                    intent.setAction(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, plan.text)
                    plan.html?.let { intent.putExtra(Intent.EXTRA_HTML_TEXT, it) }
                }
            }
            if (!pcId.isNullOrEmpty()) intent.putExtra(EXTRA_PC_ID, pcId)
            return intent
        }

        fun sendClipboardIntent(context: Context, pcId: String? = null): Intent =
            Intent(context, SendActivity::class.java)
                .setAction(ACTION_SEND_CLIPBOARD)
                .putExtra(EXTRA_INTERNAL_TOKEN, internalToken(context))
                .addFlags(INTERNAL_LAUNCH_FLAGS)
                .apply {
                    if (!pcId.isNullOrEmpty()) putExtra(EXTRA_PC_ID, pcId)
                }

        fun sendFilesIntent(context: Context, pcId: String? = null): Intent =
            Intent(context, SendActivity::class.java)
                .setAction(ACTION_SEND_FILES)
                .putExtra(EXTRA_INTERNAL_TOKEN, internalToken(context))
                .addFlags(INTERNAL_LAUNCH_FLAGS)
                .apply {
                    if (!pcId.isNullOrEmpty()) putExtra(EXTRA_PC_ID, pcId)
                }
    }
}
