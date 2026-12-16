// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.files

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import android.provider.OpenableColumns
import android.system.Os
import android.system.OsConstants
import android.util.Log
import app.nectarlink.android.storage.PhoneStorage
import app.nectarlink.core.FileToSend
import java.io.File

/** Files the user picked or shared, as the core takes them: name and an open descriptor. */
internal object OutgoingFiles {
    /** Sensitive non-file system authorities that must never be exfiltrated via share or clipboard URIs. */
    private val BLOCKED_AUTHORITIES = setOf(
        "sms",
        "mms",
        "mms-sms",
        "telephony",
        "call_log",
        "contacts",
        "com.android.contacts",
        "com.android.blockednumber",
        "user_dictionary",
        "settings",
    )

    internal fun stripAuthorityUserInfo(authority: String?): String? =
        authority?.trim()?.lowercase()?.substringAfterLast('@')?.takeIf { it.isNotEmpty() }

    internal fun isAllowedShareUri(
        scheme: String?,
        authority: String?,
        appPackage: String,
        allowOwnAuthority: Boolean = false,
    ): Boolean {
        if (!scheme.equals("content", ignoreCase = true)) return false
        val cleanAuth = stripAuthorityUserInfo(authority) ?: return false
        if (cleanAuth in BLOCKED_AUTHORITIES) return false
        val ownPkg = appPackage.lowercase()
        if (cleanAuth == "$ownPkg.shizuku") return false
        if (!allowOwnAuthority && (cleanAuth == ownPkg || cleanAuth.startsWith("$ownPkg."))) {
            return false
        }
        return true
    }

    internal fun isAppPrivatePath(
        resolvedPath: String,
        privateDirs: List<File>,
        allowedSubdirs: List<File> = emptyList(),
        appPackage: String? = null,
    ): Boolean {
        val candPath = runCatching { File(resolvedPath).canonicalPath }.getOrDefault(File(resolvedPath).absolutePath)
        for (allowed in allowedSubdirs) {
            val ap = runCatching { allowed.canonicalPath }.getOrDefault(allowed.absolutePath)
            if (candPath == ap || candPath.startsWith("$ap${File.separator}")) {
                return false
            }
        }
        for (priv in privateDirs) {
            val pp = runCatching { priv.canonicalPath }.getOrDefault(priv.absolutePath)
            if (candPath == pp || candPath.startsWith("$pp${File.separator}")) {
                return true
            }
        }
        if (!appPackage.isNullOrEmpty() && matchesPackagePrivateAlias(candPath, appPackage)) {
            return true
        }
        return false
    }

    /**
     * Catches Android internal and external app-private storage aliases across
     * multi-user profiles, secondary volumes, and Android 11+ FUSE mount views
     * (`/data/media/...`, `/mnt/pass_through/...`, `/mnt/user/...`,
     * `/mnt/androidwritable/...`).
     */
    internal fun matchesPackagePrivateAlias(path: String, appPackage: String): Boolean {
        val rawNorm = path.replace('\\', '/')
        val norm = if (rawNorm.length >= 2 && rawNorm[1] == ':') rawNorm.substring(2) else rawNorm
        val pkg = appPackage.lowercase()
        val lower = norm.lowercase()
        if (lower == "/data/data/$pkg" || lower.startsWith("/data/data/$pkg/")) return true
        for (prefix in listOf("/data/user/", "/data/user_de/")) {
            if (lower.startsWith(prefix)) {
                val rest = lower.removePrefix(prefix)
                val slash = rest.indexOf('/')
                if (slash > 0 && rest.substring(0, slash).all(Char::isDigit)) {
                    val afterUser = rest.substring(slash + 1)
                    if (afterUser == pkg || afterUser.startsWith("$pkg/")) return true
                }
            }
        }
        val marker = "/android/data/$pkg"
        val idx = lower.indexOf(marker)
        if (idx >= 0) {
            val after = idx + marker.length
            if (after == lower.length || lower[after] == '/') return true
        }
        return false
    }

    internal fun appPrivateDirs(context: Context): List<File> = buildList {
        val pkg = context.packageName
        add(File("/data/data/$pkg"))
        add(File("/data/user/0/$pkg"))
        add(File("/data/user_de/0/$pkg"))
        context.dataDir?.let { add(it) }
        context.filesDir?.let { add(it) }
        context.noBackupFilesDir?.let { add(it) }
        context.cacheDir?.let { add(it) }
        context.codeCacheDir?.let { add(it) }
        context.externalCacheDir?.let { add(it) }
        context.externalCacheDirs?.filterNotNull()?.forEach { add(it) }
        context.getExternalFilesDir(null)?.let { add(it) }
        context.getExternalFilesDirs(null)?.filterNotNull()?.forEach { add(it) }
    }

    internal fun isSafeOpenedFd(
        context: Context,
        pfd: ParcelFileDescriptor,
        allowClipboardCache: Boolean = false,
    ): Boolean {
        // Fail closed when `/proc/self/fd` cannot be resolved.
        val target = runCatching { Os.readlink("/proc/self/fd/${pfd.fd}") }.getOrNull() ?: return false
        val allowed = if (allowClipboardCache) {
            listOf(File(context.cacheDir, "clipboard"))
        } else {
            emptyList()
        }
        return !isAppPrivatePath(
            resolvedPath = target,
            privateDirs = appPrivateDirs(context),
            allowedSubdirs = allowed,
            appPackage = context.packageName,
        )
    }

    /** Result of deciding whether a picked URI can be queued by reference or must be copied. */
    internal data class OpenDecision(
        val byReference: Boolean,
        val newlyPersistedGrant: Boolean,
    )

    /**
     * Prefers queuing regular seekable files by reference (`FileToSend.Uri`)
     * whenever a persistable read URI grant is held or obtained, falling back
     * to an open descriptor (`FileToSend.Fd`, which the core stages) when the
     * source cannot be re-opened later or isn't seekable.
     */
    internal fun decideFileSource(
        alreadyPersisted: Boolean,
        persistSucceeded: Boolean,
        isRegularSeekableFile: Boolean,
    ): OpenDecision {
        if (!isRegularSeekableFile) return OpenDecision(byReference = false, newlyPersistedGrant = false)
        return when {
            alreadyPersisted -> OpenDecision(byReference = true, newlyPersistedGrant = false)
            persistSucceeded -> OpenDecision(byReference = true, newlyPersistedGrant = true)
            else -> OpenDecision(byReference = false, newlyPersistedGrant = false)
        }
    }

    internal fun isRegularSeekableFile(pfd: ParcelFileDescriptor): Boolean =
        runCatching {
            val st = Os.fstat(pfd.fileDescriptor)
            OsConstants.S_ISREG(st.st_mode) && st.st_size >= 0L
        }.getOrDefault(false)

    /**
     * Re-opens a persisted content URI previously passed via [FileToSend.Uri]
     * as a detached readable descriptor, re-checking authority, private-path,
     * and regular-seekable-file rules every time. Returns `null` if gone or blocked.
     */
    fun openPersistedUri(context: Context, uriString: String): Int? {
        val uri = runCatching { Uri.parse(uriString) }.getOrNull() ?: return null
        if (!isAllowedShareUri(uri.scheme, uri.authority, context.packageName)) return null
        val pfd = runCatching { context.contentResolver.openFileDescriptor(uri, "r") }
            .onFailure { Log.w(TAG, "can't reopen queued URI (${it.javaClass.simpleName})") }
            .getOrNull() ?: return null
        if (!isSafeOpenedFd(context, pfd) || !isRegularSeekableFile(pfd)) {
            runCatching { pfd.close() }
            return null
        }
        return pfd.detachFd()
    }

    /** Result of opening picked files or a folder, with an optional in-flight grant hold token. */
    internal data class OpenedFiles(
        val files: List<FileToSend>,
        val holdToken: Long?,
    )

    /**
     * Synchronized in-memory hold table that keeps persisted URI grants alive
     * while an enqueue is in flight (between [open]/[openFolder] and SQLite
     * enqueue) and for the full lifetime of non-queued LocalSend transfers.
     */
    internal class GrantBookkeeping {
        private var nextToken = 1L
        private val inFlight = LinkedHashMap<Long, Set<String>>()
        private val transferHolds = LinkedHashMap<String, Set<String>>()
        private val finishedTransfers = ArrayDeque<String>()

        /**
         * Monotonic epoch bumped on every hold state transition so callers
         * that snapshot `send_queue` outside `grantsLock` detect stale
         * snapshots and skip pruning until a fresh snapshot is read.
         */
        var epoch: Long = 0L
            private set

        fun acquireInFlight(uris: Set<String>): Long? {
            if (uris.isEmpty()) return null
            val token = nextToken++
            inFlight[token] = uris.toSet()
            epoch++
            return token
        }

        fun releaseInFlight(token: Long?) {
            if (token != null && inFlight.remove(token) != null) {
                epoch++
            }
        }

        /**
         * Atomically replaces [oldToken] with a new hold for [uris] (or none if
         * empty) without leaving a window where the URIs are unheld.
         */
        fun replaceInFlight(oldToken: Long?, uris: Set<String>): Long? {
            val newToken = if (uris.isEmpty()) {
                null
            } else {
                val token = nextToken++
                inFlight[token] = uris.toSet()
                token
            }
            val removed = oldToken != null && inFlight.remove(oldToken) != null
            if (newToken != null || removed) {
                epoch++
            }
            return newToken
        }

        /**
         * Transfers an in-flight hold to a live transfer ID (used for LocalSend,
         * which does not insert into `send_queue`). If the transfer already
         * reached a terminal state before binding ran, releases the hold right away.
         */
        fun bindToTransfer(token: Long?, transferId: String): Boolean {
            if (token == null) return false
            val uris = inFlight.remove(token) ?: return false
            epoch++
            if (transferId in finishedTransfers) {
                return false
            }
            transferHolds[transferId] = uris
            return true
        }

        /**
         * Marks an outgoing transfer finished and releases any hold bound to it.
         * Returns `true` if a held grant set was released (so callers should prune).
         */
        fun onTransferFinished(transferId: String): Boolean {
            if (transferId !in finishedTransfers) {
                finishedTransfers.addLast(transferId)
                while (finishedTransfers.size > MAX_FINISHED_TRANSFERS) {
                    finishedTransfers.removeFirst()
                }
            }
            val removed = transferHolds.remove(transferId) != null
            if (removed) {
                epoch++
            }
            return removed
        }

        fun activeHeldUris(): Set<String> {
            if (inFlight.isEmpty() && transferHolds.isEmpty()) return emptySet()
            val out = LinkedHashSet<String>()
            inFlight.values.forEach(out::addAll)
            transferHolds.values.forEach(out::addAll)
            return out
        }

        /**
         * Returns `true` iff [snapshotEpoch] matches the current [epoch] (or is
         * `null`), meaning a `send_queue` snapshot taken at [snapshotEpoch] is
         * still consistent with current in-flight and live transfer holds.
         */
        fun canPruneForEpoch(snapshotEpoch: Long?): Boolean =
            snapshotEpoch == null || snapshotEpoch == epoch

        private companion object {
            const val MAX_FINISHED_TRANSFERS = 128
        }
    }

    private val grantsLock = Any()
    private val grantBookkeeping = GrantBookkeeping()

    /**
     * Maximum number of persisted URI grants we allow before reserving headroom
     * for `PhoneStorage` SAF folders (128 on Android <= 10, 512 on Android 11+).
     * Remaining files above this grant budget fall back to staged `FileToSend.Fd`.
     */
    internal fun maxPickFilesForApi(sdkInt: Int): Int {
        val osLimit = if (sdkInt >= Build.VERSION_CODES.R) 512 else 128
        return (osLimit - PERSISTED_GRANT_HEADROOM).coerceAtLeast(1)
    }

    /** Remaining persisted-URI grant slots available without eating into SAF headroom. */
    internal fun persistedGrantBudget(sdkInt: Int, existingPersistedCount: Int): Int =
        (maxPickFilesForApi(sdkInt) - existingPersistedCount).coerceAtLeast(0)

    /** Snapshot epoch for [pruneUnusedGrants] to detect concurrent hold changes. */
    fun currentGrantEpoch(): Long = synchronized(grantsLock) { grantBookkeeping.epoch }

    /**
     * Adopts a tree URI's read grant (e.g. after removing a `PhoneStorage` SAF
     * folder) into tracked grants so [pruneUnusedGrants] releases it as soon as
     * no active or queued transfer references it.
     */
    fun adoptGrantForPruning(context: Context, uriString: String) {
        if (uriString.isEmpty()) return
        synchronized(grantsLock) {
            recordTrackedGrantsLocked(context, setOf(uriString))
        }
    }

    fun releaseGrantHold(token: Long?) {
        if (token == null) return
        synchronized(grantsLock) {
            grantBookkeeping.releaseInFlight(token)
        }
    }

    fun bindGrantHoldToTransfer(token: Long?, transferId: String): Boolean {
        if (token == null) return false
        return synchronized(grantsLock) {
            grantBookkeeping.bindToTransfer(token, transferId)
        }
    }

    fun onOutgoingTransferFinished(transferId: String): Boolean =
        synchronized(grantsLock) {
            grantBookkeeping.onTransferFinished(transferId)
        }

    /** Closes detached file descriptors when a transfer is aborted before reaching the core. */
    fun closeAll(files: List<FileToSend>) {
        files.filterIsInstance<FileToSend.Fd>().forEach {
            runCatching { ParcelFileDescriptor.adoptFd(it.fd).close() }
        }
    }

    /**
     * Opens picked or shared URIs, preferring [FileToSend.Uri] (by reference,
     * zero copy) when a persistable read grant can be held and the descriptor
     * is a regular seekable file, and falling back to [FileToSend.Fd] otherwise.
     */
    fun open(context: Context, uris: List<Uri>): OpenedFiles {
        if (uris.size > maxFiles) throw TooManyFiles(limit = maxFiles)
        // Acquire a provisional in-flight hold BEFORE reading persisted permissions
        // so a concurrent `pruneUnusedGrants` cannot revoke an `alreadyPersisted`
        // grant mid-open.
        val candidateUris = uris.mapTo(linkedSetOf()) { it.toString() }
        var provisionalToken = synchronized(grantsLock) {
            grantBookkeeping.acquireInFlight(candidateUris)
        }
        val files = mutableListOf<FileToSend>()
        val newlyPersisted = mutableSetOf<String>()
        val referencedUris = mutableSetOf<String>()
        var skipped = 0
        try {
            val persistedAll = allPersistedPermissions(context)
            val persistedBefore = persistedAll.filter { it.isReadPermission }.mapTo(hashSetOf()) { it.uri }
            var remainingGrantSlots = persistedGrantBudget(Build.VERSION.SDK_INT, persistedAll.size)
            for (uri in uris) {
                if (!isAllowedShareUri(uri.scheme, uri.authority, context.packageName)) {
                    skipped++
                    continue
                }
                val fd = runCatching { context.contentResolver.openFileDescriptor(uri, "r") }
                    .onFailure { Log.w(TAG, "can't open shared file (${it.javaClass.simpleName})") }
                    .getOrNull()
                if (fd == null) {
                    skipped++
                    continue
                }
                if (!isSafeOpenedFd(context, fd)) {
                    runCatching { fd.close() }
                    skipped++
                    continue
                }
                val regular = isRegularSeekableFile(fd)
                val alreadyPersisted = uri in persistedBefore || uri.toString() in newlyPersisted
                val persistSucceeded = if (regular && !alreadyPersisted && remainingGrantSlots > 0) {
                    runCatching {
                        context.contentResolver.takePersistableUriPermission(
                            uri,
                            Intent.FLAG_GRANT_READ_URI_PERMISSION,
                        )
                    }.isSuccess.also { ok ->
                        if (ok) remainingGrantSlots--
                    }
                } else {
                    false
                }
                val decision = decideFileSource(alreadyPersisted, persistSucceeded, regular)
                val name = displayName(context, uri)
                if (decision.byReference) {
                    runCatching { fd.close() }
                    val uriStr = uri.toString()
                    files += FileToSend.Uri(name = name, uri = uriStr, folder = null)
                    referencedUris += uriStr
                    if (decision.newlyPersistedGrant) {
                        newlyPersisted += uriStr
                    }
                } else {
                    files += FileToSend.Fd(name = name, fd = fd.detachFd(), folder = null)
                }
            }
            val holdToken = synchronized(grantsLock) {
                if (newlyPersisted.isNotEmpty()) {
                    recordTrackedGrantsLocked(context, newlyPersisted)
                }
                val finalToken = grantBookkeeping.replaceInFlight(provisionalToken, referencedUris)
                provisionalToken = null
                finalToken
            }
            if (skipped > 0) {
                Log.w(TAG, "skipped $skipped of ${uris.size} outgoing files")
            }
            return OpenedFiles(files, holdToken)
        } catch (e: Exception) {
            closeAll(files)
            synchronized(grantsLock) {
                if (newlyPersisted.isNotEmpty()) {
                    recordTrackedGrantsLocked(context, newlyPersisted)
                }
                grantBookkeeping.releaseInFlight(provisionalToken)
                provisionalToken = null
            }
            throw e
        } finally {
            if (provisionalToken != null) {
                releaseGrantHold(provisionalToken)
            }
        }
    }

    /**
     * Opens outgoing files and notifies [onOpened] once opening finishes
     * (whether it opened files, hit [TooManyFiles], or threw), so a
     * short-lived screen like [app.nectarlink.android.clipboard.SendActivity]
     * can keep its temporary URI read grants alive until every descriptor is
     * detached and still always close afterward.
     */
    internal fun <T> openAndNotify(
        open: () -> List<T>,
        onTooMany: () -> Unit,
        onOpened: (() -> Unit)? = null,
    ): List<T>? = openResultAndNotify(
        open = open,
        onTooMany = { onTooMany() },
        onOpened = onOpened,
    )

    internal fun <T> openResultAndNotify(
        open: () -> T,
        onTooMany: (TooManyFiles) -> Unit,
        onOpened: (() -> Unit)? = null,
    ): T? = try {
        open()
    } catch (e: TooManyFiles) {
        onTooMany(e)
        null
    } finally {
        runCatching { onOpened?.invoke() }
    }

    /** Why a pick or folder can't be sent. */
    class TooManyFiles(val limit: Int? = null) : Exception("too many files")

    /**
     * Everything in a folder the user picked (`OpenDocumentTree`), with
     * where each file is in it. Empty folders are left out. Persists the tree
     * read grant when possible so files are queued by reference without copying
     * or holding thousands of descriptors open.
     */
    fun openFolder(context: Context, tree: Uri): OpenedFiles {
        if (!isAllowedShareUri(tree.scheme, tree.authority, context.packageName)) {
            return OpenedFiles(emptyList(), null)
        }
        val treeStr = tree.toString()
        // Acquire a provisional hold BEFORE checking persisted permissions or
        // walking up to 5,000 files so a concurrent prune cannot revoke the tree.
        var provisionalToken = synchronized(grantsLock) {
            grantBookkeeping.acquireInFlight(setOf(treeStr))
        }
        var alreadyPersisted = false
        var persistSucceeded = false
        val files = mutableListOf<FileToSend>()
        try {
            val persistedAll = allPersistedPermissions(context)
            val persistedBefore = persistedAll.filter { it.isReadPermission }.mapTo(hashSetOf()) { it.uri }
            val remainingGrantSlots = persistedGrantBudget(Build.VERSION.SDK_INT, persistedAll.size)
            alreadyPersisted = tree in persistedBefore
            persistSucceeded = if (!alreadyPersisted && remainingGrantSlots > 0) {
                runCatching {
                    context.contentResolver.takePersistableUriPermission(
                        tree,
                        Intent.FLAG_GRANT_READ_URI_PERMISSION,
                    )
                }.isSuccess
            } else {
                false
            }
            val treePersisted = alreadyPersisted || persistSucceeded
            val rootId = DocumentsContract.getTreeDocumentId(tree)
            val rootName = query(context, DocumentsContract.buildDocumentUriUsingTree(tree, rootId)).firstOrNull()?.name
            walk(context, tree, rootId, safeName(rootName ?: "Folder"), depth = 1, treePersisted, files)
            val hasUriFiles = files.any { it is FileToSend.Uri }
            val holdToken = synchronized(grantsLock) {
                if (hasUriFiles) {
                    if (persistSucceeded && !alreadyPersisted) {
                        recordTrackedGrantsLocked(context, setOf(treeStr))
                    }
                    val token = provisionalToken
                    provisionalToken = null
                    token
                } else {
                    if (persistSucceeded && !alreadyPersisted) {
                        recordTrackedGrantsLocked(context, setOf(treeStr))
                    }
                    grantBookkeeping.releaseInFlight(provisionalToken)
                    provisionalToken = null
                    null
                }
            }
            return OpenedFiles(files, holdToken)
        } catch (e: Exception) {
            // Close what was opened before giving up.
            closeAll(files)
            synchronized(grantsLock) {
                if (persistSucceeded && !alreadyPersisted) {
                    recordTrackedGrantsLocked(context, setOf(treeStr))
                }
                grantBookkeeping.releaseInFlight(provisionalToken)
                provisionalToken = null
            }
            throw e
        } finally {
            if (provisionalToken != null) {
                releaseGrantHold(provisionalToken)
            }
        }
    }

    private data class Child(val id: String, val name: String, val folder: Boolean)

    private fun walk(
        context: Context,
        tree: Uri,
        parentId: String,
        folder: String,
        depth: Int,
        treePersisted: Boolean,
        out: MutableList<FileToSend>,
    ) {
        if (depth > MAX_DEPTH) throw TooManyFiles()
        val children = query(context, DocumentsContract.buildChildDocumentsUriUsingTree(tree, parentId)).sortedBy { it.name }
        for (child in children) {
            val name = safeName(child.name)
            if (child.folder) {
                walk(context, tree, child.id, "$folder/$name", depth + 1, treePersisted, out)
            } else {
                if (out.size >= maxFiles) throw TooManyFiles()
                val uri = DocumentsContract.buildDocumentUriUsingTree(tree, child.id)
                val fd = runCatching { context.contentResolver.openFileDescriptor(uri, "r") }.getOrNull() ?: continue
                if (!isSafeOpenedFd(context, fd)) {
                    runCatching { fd.close() }
                    continue
                }
                if (treePersisted && isRegularSeekableFile(fd)) {
                    runCatching { fd.close() }
                    out += FileToSend.Uri(name = name, uri = uri.toString(), folder = folder)
                } else {
                    out += FileToSend.Fd(name = name, fd = fd.detachFd(), folder = folder)
                }
            }
        }
    }

    /**
     * Releases any persistable read grants that [OutgoingFiles] acquired for
     * queued transfers which are no longer referenced by [activeQueueUris],
     * in-flight enqueues, active LocalSend transfers, or `PhoneStorage` SAF folders.
     *
     * When [snapshotEpoch] is provided (captured via [currentGrantEpoch] before
     * reading `sendQueue`), skips pruning and returns `false` if any grant hold
     * changed while `sendQueue` was being read so a stale snapshot can never
     * revoke a newly queued item's grant.
     */
    fun pruneUnusedGrants(
        context: Context,
        activeQueueUris: Set<String>,
        snapshotEpoch: Long? = null,
    ): Boolean {
        synchronized(grantsLock) {
            if (!grantBookkeeping.canPruneForEpoch(snapshotEpoch)) return false
            val prefs = context.getSharedPreferences(GRANTS_PREFS, Context.MODE_PRIVATE)
            val tracked = prefs.getStringSet(KEY_TRACKED_GRANTS, emptySet()).orEmpty()
            if (tracked.isEmpty()) return true
            val protectedUris = activeQueueUris +
                grantBookkeeping.activeHeldUris() +
                PhoneStorage.safFolderUriStrings(context)
            val toRelease = unusedGrants(
                trackedGrants = tracked,
                activeQueueUris = protectedUris,
                treeKeyOf = ::treeKeyOfUri,
            )
            if (toRelease.isEmpty()) return true
            releaseGrants(context, toRelease)
            val remaining = tracked - toRelease
            prefs.edit().putStringSet(KEY_TRACKED_GRANTS, remaining).commit()
            return true
        }
    }

    /** Pure grant-pruning logic: returns tracked grants no longer needed by any active queue URI. */
    internal fun unusedGrants(
        trackedGrants: Set<String>,
        activeQueueUris: Set<String>,
        treeKeyOf: (String) -> String?,
    ): Set<String> {
        if (trackedGrants.isEmpty()) return emptySet()
        val activeTrees = activeQueueUris.mapNotNull(treeKeyOf).toSet()
        return trackedGrants.filterTo(linkedSetOf()) { grant ->
            if (grant in activeQueueUris) return@filterTo false
            val grantTree = treeKeyOf(grant)
            grantTree == null || grantTree !in activeTrees
        }
    }

    private fun treeKeyOfUri(uriString: String): String? = runCatching {
        val uri = Uri.parse(uriString)
        val auth = stripAuthorityUserInfo(uri.authority) ?: return@runCatching null
        val treeId = DocumentsContract.getTreeDocumentId(uri)
        "$auth|$treeId"
    }.getOrNull()

    private fun allPersistedPermissions(context: Context): List<android.content.UriPermission> =
        runCatching { context.contentResolver.persistedUriPermissions }.getOrDefault(emptyList())

    private fun recordTrackedGrantsLocked(context: Context, uris: Set<String>) {
        if (uris.isEmpty()) return
        val prefs = context.getSharedPreferences(GRANTS_PREFS, Context.MODE_PRIVATE)
        val updated = prefs.getStringSet(KEY_TRACKED_GRANTS, emptySet()).orEmpty() + uris
        prefs.edit().putStringSet(KEY_TRACKED_GRANTS, updated).commit()
    }

    private fun releaseGrants(context: Context, uris: Set<String>) {
        for (raw in uris) {
            runCatching {
                context.contentResolver.releasePersistableUriPermission(
                    Uri.parse(raw),
                    Intent.FLAG_GRANT_READ_URI_PERMISSION,
                )
            }
        }
    }

    private fun query(context: Context, uri: Uri): List<Child> {
        val columns = arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE)
        return context.contentResolver.query(uri, columns, null, null, null)?.use { cursor ->
            buildList {
                while (cursor.moveToNext()) {
                    val id = cursor.getString(0) ?: continue
                    add(Child(id, cursor.getString(1) ?: "file", cursor.getString(2) == Document.MIME_TYPE_DIR))
                }
            }
        }.orEmpty()
    }

    /** A name without the characters folder paths use; the core checks the rest. */
    private fun safeName(name: String): String =
        name.replace('/', '_').replace('\\', '_').trim().ifEmpty { "file" }.take(200)

    private fun displayName(context: Context, uri: Uri): String =
        runCatching {
            context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
                if (cursor.moveToFirst()) cursor.getString(0) else null
            }
        }.getOrNull() ?: uri.lastPathSegment?.substringAfterLast('/') ?: "file"

    private const val MAX_DEPTH = 32
    private const val PERSISTED_GRANT_HEADROOM = 32
    private const val TAG = "OutgoingFiles"
    private const val GRANTS_PREFS = "send_queue_uri_grants"
    private const val KEY_TRACKED_GRANTS = "uris"

    /**
     * Each file stays open until it's sent. Android 9 and later allow an
     * app tens of thousands of open files; Android 8 only about a thousand.
     */
    private val maxFiles = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) 5000 else 500
}
