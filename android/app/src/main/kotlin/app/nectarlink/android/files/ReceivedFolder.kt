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
import androidx.core.content.edit

/**
 * Where files from a PC are, shown in the file manager the user picked
 * (#1162): Download/Nectarlink, or the folder that came, opened in that app.
 * With none picked, or the picked one gone, it's Android's Downloads list.
 *
 * There's no one intent for "show this folder": file managers take a folder
 * as a view of its document with one of a few types. The picker lists the
 * apps that take any of them, and the type the picked app takes is kept with it.
 */
internal object ReceivedFolder {
    private const val PREFS = "transfers"
    private const val APP = "folder_app"
    private const val APP_TYPE = "folder_app_type"
    private const val STORAGE_AUTHORITY = "com.android.externalstorage.documents"

    /** The types file managers take a folder as, the system's own first (`DocumentsContract.Document.MIME_TYPE_DIR`). */
    internal val FOLDER_TYPES = listOf(
        "vnd.android.document/directory",
        "resource/folder",
        "inode/directory",
    )

    /** An app that shows folders, and the type it takes them as. */
    internal data class App(val component: ComponentName, val type: String, val info: ResolveInfo)

    /**
     * The external storage document of Download/Nectarlink, or [folder] in it.
     * Android 8 and 9 keep received files in the app's own Downloads folder
     * ([ReceivedFiles]).
     */
    internal fun documentId(sdk: Int, packageName: String, folder: String?): String {
        val base = if (sdk >= Build.VERSION_CODES.Q) {
            "Download/Nectarlink"
        } else {
            "Android/data/$packageName/files/Download/Nectarlink"
        }
        val inside = folder?.trim('/')?.takeIf { it.isNotEmpty() }
        return "primary:" + if (inside == null) base else "$base/$inside"
    }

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

    private fun folderUri(context: Context, folder: String?): Uri =
        DocumentsContract.buildDocumentUri(STORAGE_AUTHORITY, documentId(Build.VERSION.SDK_INT, context.packageName, folder))

    private fun viewIntent(uri: Uri, type: String) = Intent(Intent.ACTION_VIEW).setDataAndType(uri, type)

    @Suppress("DEPRECATION")
    private fun handlers(context: Context, uri: Uri, type: String): List<ResolveInfo> =
        runCatching {
            context.packageManager.queryIntentActivities(viewIntent(uri, type), PackageManager.MATCH_DEFAULT_ONLY)
        }.getOrDefault(emptyList())

    /** The apps that can show a folder, each once, NectarLink left out. */
    fun apps(context: Context): List<App> {
        val uri = folderUri(context, null)
        return FOLDER_TYPES.flatMap { type ->
            handlers(context, uri, type).map { App(ComponentName(it.activityInfo.packageName, it.activityInfo.name), type, it) }
        }
            .filter { it.component.packageName != context.packageName }
            .distinctBy { it.component }
    }

    /** The picked app, or `null` for Android's Downloads list. */
    fun chosen(context: Context): ComponentName? =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(APP, null)
            ?.let(ComponentName::unflattenFromString)

    /** Picks [app] to show received files, or (`null`) Android's Downloads list. */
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
     * What shows [folder] of Download/Nectarlink (`null`: Download/Nectarlink
     * itself): the picked app, if it's still there and still takes folders,
     * or else Android's Downloads list.
     */
    fun intent(context: Context, folder: String?): Intent {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val chosen = chosen(context) ?: return downloads()
        val uri = folderUri(context, folder)
        val handledBy = FOLDER_TYPES.associateWith { type ->
            handlers(context, uri, type).map { ComponentName(it.activityInfo.packageName, it.activityInfo.name).flattenToString() }.toSet()
        }
        val type = typeFor(chosen.flattenToString(), prefs.getString(APP_TYPE, null), handledBy) ?: return downloads()
        return viewIntent(uri, type).setComponent(chosen)
    }

    /** Shows [folder] of Download/Nectarlink now (`null`: Download/Nectarlink itself). */
    fun open(context: Context, folder: String? = null) {
        val shown = runCatching { context.startActivity(intent(context, folder).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
        if (shown.isFailure) runCatching { context.startActivity(downloads().addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
    }

    private fun downloads() = Intent(DownloadManager.ACTION_VIEW_DOWNLOADS)
}
