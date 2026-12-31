// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.files

import android.app.DownloadManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ResolveInfo
import android.net.Uri
import android.os.Build
import android.provider.DocumentsContract
import android.provider.MediaStore
import androidx.core.content.edit
import java.io.File

/**
 * Where files from a PC are, shown in the file manager the user picked
 * (#1162): Download/Nectarlink, or the folder that came, opened in that app.
 * With none picked, or the picked one gone, it's Android's own Files app at that
 * folder, or else any app that shows it (#1870). Where none does, files in
 * Download/Nectarlink are in Android's Downloads list.
 *
 * There's no one intent for "show this folder": file managers take a folder
 * as a view of its document with one of a few types. The picker lists the
 * apps that take any of them, and the type the picked app takes is kept with it.
 */
internal object ReceivedFolder {
    private const val PREFS = "transfers"
    private const val APP = "folder_app"
    private const val APP_TYPE = "folder_app_type"

    /** Android's own storage: its folders' IDs are their paths (`primary:Download/Nectarlink`). */
    internal const val STORAGE_AUTHORITY = "com.android.externalstorage.documents"

    /** Where received files go when the user hasn't picked a folder. */
    internal const val DEFAULT_FOLDER = "Download/Nectarlink"

    /** What `file_paths.xml` calls the app's own Downloads folder. */
    private const val OWN_FILES = "received"

    /** What `file_paths.xml` calls Download/Nectarlink. */
    private const val DOWNLOAD_FILES = "downloads"

    /** What `file_paths.xml` calls the phone's own storage (#1773). */
    private const val SHARED_FILES = "shared"

    /** A folder received files were saved in: its name for people, and its document. */
    internal data class Place(val label: String, val authority: String, val documentId: String) {
        /** The document of [folder] in it. Only Android's own storage has IDs to make one from. */
        fun inside(folder: String?): String {
            val inner = folder?.trim('/')?.takeIf { it.isNotEmpty() }
            if (inner == null || authority != STORAGE_AUTHORITY) return documentId
            return if (documentId.endsWith(':')) documentId + inner else "$documentId/$inner"
        }

        /** The folder at [folder] in it, itself for `""`. Only for Android's own storage. */
        fun within(folder: String): Place = if (folder.isEmpty()) this else Place("$label/$folder", authority, inside(folder))
    }

    /** Where received files go when the user hasn't picked a folder: Download/Nectarlink, or [ownPlace]. */
    internal fun defaultPlace(context: Context): Place =
        if (ReceivedFiles.keepsInOwnFolder(context)) ownPlace(context) else placeAt(DEFAULT_FOLDER)

    /**
     * The app's own Downloads folder on Android 8 and 9. Android deletes it with the
     * app, so it goes by its whole path and never by the name of the real one.
     */
    internal fun ownPlace(context: Context): Place = placeAt("Android/data/${context.packageName}/files/$DEFAULT_FOLDER")

    /** The folder at [path] on the phone's own storage. */
    internal fun placeAt(path: String): Place {
        val clean = path.trim('/')
        return Place(clean.ifEmpty { "/" }, STORAGE_AUTHORITY, "primary:$clean")
    }

    /**
     * The folder the received file at [target] (a Timeline entry's path or
     * `content://` address) was saved in, or Download/Nectarlink when it doesn't say.
     */
    internal fun placeOf(context: Context, target: String): Place = runCatching {
        if (!target.startsWith("content://")) {
            val parent = File(target).parentFile?.takeIf { it.startsWith(ReceiveDestination.sharedStorage()) }
            return@runCatching parent?.let { placeAt(it.relativeTo(ReceiveDestination.sharedStorage()).invariantSeparatorsPath) }
        }
        val uri = Uri.parse(target)
        if (uri.authority == "${context.packageName}.files") {
            val segments = uri.pathSegments
            when (segments.firstOrNull()) {
                OWN_FILES -> return@runCatching folderIn(segments)?.let { ownPlace(context).within(it) }
                DOWNLOAD_FILES -> return@runCatching folderIn(segments)?.let { placeAt(DEFAULT_FOLDER).within(it) }
                SHARED_FILES -> return@runCatching folderIn(segments)?.let(::placeAt)
            }
        }
        if (uri.pathSegments.firstOrNull() == "tree") {
            return@runCatching Place("", uri.authority.orEmpty(), DocumentsContract.getTreeDocumentId(uri))
        }
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q || uri.authority != MediaStore.AUTHORITY) return@runCatching null
        context.contentResolver.query(uri, arrayOf(MediaStore.MediaColumns.RELATIVE_PATH), null, null, null)?.use { c ->
            if (c.moveToFirst()) c.getString(0)?.let(::placeAt) else null
        }
    }.getOrNull() ?: defaultPlace(context)

    /**
     * The folder in a `file_paths.xml` root that the file with these address [segments]
     * is in, `""` for the root itself. `null` for an address the app doesn't make.
     */
    private fun folderIn(segments: List<String>): String? {
        val parts = segments.drop(1)
        if (parts.isEmpty() || parts.any { it.isEmpty() || it == "." || it == ".." || '/' in it || '\\' in it }) return null
        return parts.dropLast(1).joinToString("/")
    }

    /** The types file managers take a folder as, the system's own first (`DocumentsContract.Document.MIME_TYPE_DIR`). */
    internal val FOLDER_TYPES = listOf(
        "vnd.android.document/directory",
        "resource/folder",
        "inode/directory",
    )

    /** An app that shows folders, and the type it takes them as. */
    internal data class App(val component: ComponentName, val type: String, val info: ResolveInfo)

    /**
     * The folder to show for files saved in these folders of Download/Nectarlink
     * (`null` for a file saved there directly): the one folder they all came in,
     * or Download/Nectarlink itself.
     */
    internal fun commonFolder(folders: List<String?>): String? {
        val tops = folders.map { it?.trim('/')?.substringBefore('/')?.takeIf { top -> top.isNotEmpty() } }
        val first = tops.firstOrNull() ?: return null
        return first.takeIf { tops.all { it == first } }
    }

    /**
     * The type to hand [chosen] a folder as: the one it was picked with, or
     * else any type it still takes ([handledBy]: type to the apps that take it,
     * as flattened component names). `null` when it takes none of them now.
     */
    internal fun typeFor(chosen: String, saved: String?, handledBy: Map<String, Set<String>>): String? =
        (listOfNotNull(saved) + FOLDER_TYPES).distinct().firstOrNull { chosen in handledBy[it].orEmpty() }

    private fun folderUri(place: Place, folder: String?): Uri =
        DocumentsContract.buildDocumentUri(place.authority, place.inside(folder))

    private fun viewIntent(uri: Uri, type: String) = Intent(Intent.ACTION_VIEW).setDataAndType(uri, type)

    @Suppress("DEPRECATION")
    private fun handlers(context: Context, uri: Uri, type: String): List<ResolveInfo> =
        runCatching {
            context.packageManager.queryIntentActivities(viewIntent(uri, type), PackageManager.MATCH_DEFAULT_ONLY)
        }.getOrDefault(emptyList())

    /** The apps that can show a folder, each once, NectarLink left out. */
    fun apps(context: Context): List<App> {
        val uri = folderUri(defaultPlace(context), null)
        return FOLDER_TYPES.flatMap { type ->
            handlers(context, uri, type).map { App(ComponentName(it.activityInfo.packageName, it.activityInfo.name), type, it) }
        }
            .filter { it.component.packageName != context.packageName }
            .distinctBy { it.component }
    }

    /** The picked app, or `null` for the one Android has ([anyApp]). */
    fun chosen(context: Context): ComponentName? =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(APP, null)
            ?.let(ComponentName::unflattenFromString)

    /** Picks [app] to show received files, or (`null`) the one Android has. */
    fun choose(context: Context, app: App?) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit {
            if (app == null) {
                remove(APP)
                remove(APP_TYPE)
            } else {
                putString(APP, app.component.flattenToString())
                putString(APP_TYPE, app.type)
            }
        }
    }

    /**
     * What shows [folder] of [place] (`null`: [place] itself): the picked app,
     * if it's still there and still takes folders, or else the one Android has.
     */
    fun intent(context: Context, folder: String?, place: Place = defaultPlace(context)): Intent {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val uri = folderUri(place, folder)
        val chosen = chosen(context) ?: return anyApp(context, uri)
        val handledBy = FOLDER_TYPES.associateWith { type ->
            handlers(context, uri, type).map { ComponentName(it.activityInfo.packageName, it.activityInfo.name).flattenToString() }.toSet()
        }
        val type = typeFor(chosen.flattenToString(), prefs.getString(APP_TYPE, null), handledBy) ?: return anyApp(context, uri)
        return viewIntent(uri, type).setComponent(chosen)
    }

    /** Android's own Files app, by the names it has on phones with and without Google's apps. */
    private val SYSTEM_FILES = listOf("com.google.android.documentsui", "com.android.documentsui")

    /**
     * What shows the folder at [uri] when the user picked no app: Android's own
     * Files app, which is also what shows its Downloads list, or else any app that takes it.
     * Older Androids may have none, and then it's the Downloads list.
     */
    private fun anyApp(context: Context, uri: Uri): Intent {
        val byType = FOLDER_TYPES.associateWith { type ->
            handlers(context, uri, type).filter { it.activityInfo.exported && it.activityInfo.packageName != context.packageName }
                .map { ComponentName(it.activityInfo.packageName, it.activityInfo.name) }
        }
        for (name in SYSTEM_FILES) {
            for ((type, apps) in byType) {
                val files = apps.firstOrNull { it.packageName == name } ?: continue
                return viewIntent(uri, type).setComponent(files)
            }
        }
        val type = FOLDER_TYPES.firstOrNull { byType[it].orEmpty().isNotEmpty() } ?: return downloads()
        return viewIntent(uri, type)
    }

    /** Shows the folder the received file at [target] is in now. */
    fun open(context: Context, target: String) {
        val shown = runCatching {
            context.startActivity(intent(context, null, placeOf(context, target)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        }
        if (shown.isFailure) runCatching { context.startActivity(downloads().addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
    }

    private fun downloads() = Intent(DownloadManager.ACTION_VIEW_DOWNLOADS)
}
