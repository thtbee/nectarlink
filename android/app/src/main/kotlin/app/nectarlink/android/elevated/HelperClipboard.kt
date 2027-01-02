// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.os.SystemClock
import app.nectarlink.android.elevated.InputServer.PKG
import app.nectarlink.android.elevated.InputServer.controlOut
import app.nectarlink.android.elevated.InputServer.digitsToLong
import java.lang.reflect.Method
import kotlin.concurrent.thread

/**
 * The phone's clipboard and those of its app windows, as the shell: watching what's
 * copied, reading it once, setting and clearing it, and the pictures copied there (#1499).
 */
internal object HelperClipboard {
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
     * `<seq> <what B takes>`: the number of a clipboard write the app waits on, and the rest as
     * `B` reads it. Null when it's anything else.
     */
    internal fun parseClipboardWrite(rest: String): Pair<Long, String>? {
        val (seq, clip) = rest.split(' ', limit = 2).takeIf { it.size == 2 && it[1].isNotEmpty() } ?: return null
        return (digitsToLong(seq) ?: return null) to clip
    }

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
    internal fun watchClipboard(on: Boolean) = synchronized(clipWatchLock) {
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
    @Volatile private var clipDescribe: Method? = null

    /**
     * Whether what's on the phone's clipboard is a copy NectarLink put there. Goes by its
     * description alone: reading the clip itself makes Android say "Shell pasted from your
     * clipboard" when the app set it and not the shell, as with a received file (#1955).
     * Null when that can't be told.
     */
    internal fun ownClipThere(clipboard: Any, describe: Method?): Boolean? {
        if (describe == null) return null
        val description = runCatching {
            describe.invoke(clipboard, *buildClipboardArgs(describe.parameterTypes, null, null)) as? android.content.ClipDescription
        }.getOrNull()
        return description?.let(::isOwnClip)
    }

    /** Empties the clipboard if the text (base64) is still what's on it. */
    internal fun clearClipboard(rest: String) {
        val (service, set) = clipService ?: return
        val get = clipGet ?: return
        runCatching {
            // Something else was copied since: nothing to clear, and nothing to read.
            if (ownClipThere(service, clipDescribe) == false) return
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
    internal fun setClipboard(rest: String, deviceId: Int = 0): Boolean {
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
    internal fun startClipboardWatcher() {
        runCatching {
            val sm = Class.forName("android.os.ServiceManager")
            val binder = sm.getMethod("getService", String::class.java).invoke(null, "clipboard") as? android.os.IBinder ?: return
            val stub = Class.forName("android.content.IClipboard\$Stub")
            val clipboard = stub.getMethod("asInterface", android.os.IBinder::class.java).invoke(null, binder) ?: return
            clipManager = clipboard
            val getMethod = clipboard.javaClass.methods.firstOrNull { it.name == "getPrimaryClip" } ?: return
            clipGet = getMethod
            clipDescribe = clipboard.javaClass.methods.firstOrNull { it.name == "getPrimaryClipDescription" }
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

    internal fun clearPendingClipImage() = synchronized(pendingClipImageLock) {
        pendingClipImage = null
    }

    /** Sends the pending copied image for [reqSeq] as a 4-byte big-endian length + raw bytes (#1499). */
    internal fun servePendingClipImage(out: java.io.OutputStream, reqSeq: Long?) {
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

    internal fun readClipboardOnce(seq: Long) {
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
                if (ownClipThere(clipboard, clipDescribe) == true) {
                    lastSentClipKey = null
                    return@runCatching
                }
                val clip = getMethod.invoke(clipboard, *buildClipboardArgs(getMethod.parameterTypes, null, null))
                    as? android.content.ClipData ?: return@runCatching
                // It can have changed since its description was looked at.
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
}
