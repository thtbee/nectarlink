// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.settings

import android.content.Context
import android.content.SharedPreferences
import android.util.AtomicFile
import android.util.Log
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.clipboard.PhoneClipboard
import app.nectarlink.android.diag.Reports
import app.nectarlink.android.ui.AppLanguage
import app.nectarlink.android.ui.home.HomeLayoutRepository
import app.nectarlink.android.ui.remote.pages.PagesStore
import java.io.File
import java.io.IOException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Saves what the user agreed to import, all of it or nothing. The settings are in several
 * files and in the core, so the whole import is written to one file first ([begin]). From
 * then on it's finished whatever happens: if the app stops before the end, the next start
 * carries on ([resume], before anything reads a setting, then [finishInCore]). If that one
 * file can't be written, nothing has changed.
 */
internal object SettingsImport {
    private const val TAG = "SettingsImport"
    private const val FILE = "settings_import.json"

    /** Never backed up: it's this phone's own unfinished work. */
    internal fun file(context: Context): File = File(context.noBackupFilesDir, FILE)

    /**
     * Saves [changes] except what the core keeps, which [finishInCore] does next. False when
     * nothing was changed. Blocking.
     */
    @Synchronized
    fun begin(context: Context, changes: Map<CopiedSetting, Any>): Boolean {
        val all = owed(context) + changes.filter { (setting, value) -> value != setting.never }
        if (!keep(context, all)) return false
        saveOwn(context, all)
        return true
    }

    /** At the app's start, before anything reads a setting: an import that was cut off goes on. */
    @Synchronized
    fun resume(context: Context) {
        val owed = owed(context)
        if (owed.keys.any { it.place !is Place.InCore }) {
            Log.i(TAG, "finishing an import that was cut off")
            saveOwn(context, owed)
        }
    }

    /** What the core keeps, once it runs: [set] saves one, and throws when it can't. Blocking. */
    @Synchronized
    fun finishInCore(context: Context, set: (Place.InCore, Any) -> Unit) {
        val owed = owed(context)
        if (owed.isEmpty()) return
        val left = owed.filter { (setting, value) ->
            val place = setting.place as? Place.InCore ?: return@filter true
            runCatching { set(place, value) }
                .onFailure { Log.w(TAG, "couldn't import ${setting.key}, trying again at the next start", it) }
                .isFailure
        }
        keep(context, left)
    }

    /** Writes every value that isn't the core's, each file to the disk, then crosses them off. */
    private fun saveOwn(context: Context, all: Map<CopiedSetting, Any>) {
        val own = all.filterKeys { it.place !is Place.InCore }
        val edits = linkedMapOf<String, SharedPreferences.Editor>()
        fun edit(file: String) = edits.getOrPut(file) { context.getSharedPreferences(file, Context.MODE_PRIVATE).edit() }
        var language: String? = null
        for ((setting, value) in own) {
            when (val place = setting.place) {
                is Place.Saved -> edit(place.file).put(place.name, value)
                is Place.Home -> edit(HomeLayoutRepository.PREFS_HOME).put(HomeLayoutRepository.defaultKey(place.kind), value)
                Place.ControlPages -> edit(PagesStore.PREFS).put(PagesStore.PAGES, PagesStore(context).imported(value as String))
                Place.DailyCount -> edit(Reports.PREFS).put(Reports.KEY_DAILY_COUNT, value)
                Place.Screenshots -> edit(PhoneClipboard.PREFS).run {
                    if (value == true) {
                        putLong(PhoneClipboard.SCREENSHOT_SYNC_SINCE, System.currentTimeMillis())
                    } else {
                        remove(PhoneClipboard.SCREENSHOT_SYNC_SINCE)
                    }
                }
                Place.Language -> language = value as String
                is Place.InCore -> Unit
            }
        }
        // Every file, also after one that can't be written.
        val written = edits.values.map { it.commit() }.all { it }
        // Last: Android restarts the open screens in it, which read their settings again.
        val spoken = language?.let { tag -> runCatching { if (AppLanguage.supported) AppLanguage.set(context, tag) }.isSuccess } ?: true
        if (written && spoken) {
            keep(context, all.filterKeys { it.place is Place.InCore })
        } else {
            Log.w(TAG, "not every setting could be saved, trying again at the next start")
        }
    }

    private fun SharedPreferences.Editor.put(name: String, value: Any) {
        when (value) {
            is Boolean -> putBoolean(name, value)
            is Int -> putInt(name, value)
            is Float -> putFloat(name, value)
            is String -> putString(name, value)
            else -> error("no setting is a ${value.javaClass.simpleName}")
        }
    }

    /** What's still to be saved of an import. Read as strictly as the file it came from. */
    private fun owed(context: Context): Map<CopiedSetting, Any> {
        val text = try {
            AtomicFile(file(context)).readFully().toString(Charsets.UTF_8)
        } catch (_: IOException) {
            return emptyMap()
        }
        val settings = SettingsFile.json(text)?.optJSONObject("settings") ?: return emptyMap()
        val owed = linkedMapOf<CopiedSetting, Any>()
        for (key in settings.keys()) {
            val setting = CopiedSettings.byKey(key) ?: continue
            val value = setting.read(settings.opt(key)) ?: continue
            if (value != setting.never) owed[setting] = value
        }
        return owed
    }

    /** Replaces what's still to be saved, on the disk before this returns; nothing left takes the file away. */
    private fun keep(context: Context, left: Map<CopiedSetting, Any>): Boolean {
        val target = AtomicFile(file(context))
        if (left.isEmpty()) {
            target.delete()
            return true
        }
        val text = SettingsFile.write(left, BuildConfig.VERSION_NAME)
        return try {
            val stream = target.startWrite()
            try {
                stream.write(text.toByteArray(Charsets.UTF_8))
                target.finishWrite(stream)
            } catch (e: IOException) {
                target.failWrite(stream)
                throw e
            }
            // finishWrite only logs a rename that failed.
            target.readFully().toString(Charsets.UTF_8) == text
        } catch (e: IOException) {
            Log.w(TAG, "can't write down the import: ${e.javaClass.simpleName}")
            false
        }
    }
}

/** A settings file opened with NectarLink from another app, until Settings shows what it changes. */
internal object SettingsFileOpens {
    private val _open = MutableStateFlow<String?>(null)
    val open: StateFlow<String?> = _open.asStateFlow()

    fun requestOpen(uri: String) {
        _open.value = uri
    }

    fun opened() {
        _open.value = null
    }
}
