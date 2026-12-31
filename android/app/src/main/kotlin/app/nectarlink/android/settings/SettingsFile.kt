// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.settings

import android.content.Context
import android.net.Uri
import app.nectarlink.android.BuildConfig
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.ui.remote.pages.PageButton
import app.nectarlink.android.ui.remote.pages.PagesFile
import app.nectarlink.android.ui.remote.pages.PagesJson
import java.io.ByteArrayOutputStream
import java.io.IOException
import org.json.JSONException
import org.json.JSONObject

/** What reading a settings file found. */
internal sealed interface SettingsFound {
    /** Not one to import, and why. */
    enum class Problem : SettingsFound { UNREADABLE, NOT_SETTINGS, FROM_PC, NEWER }

    data class Settings(
        /** What an import changes, by setting. */
        val changes: Map<CopiedSetting, Any>,
        /** Open something sensitive: left out, for the user to turn on by hand. */
        val byHand: List<CopiedSetting> = emptyList(),
        /** This phone or build can't do them. */
        val notHere: List<CopiedSetting> = emptyList(),
        /** Entries this version doesn't know, or with a value it wouldn't take. */
        val unknown: Int = 0,
        /** Texts and steps among Control PC's buttons, which come turned off. */
        val turnedOff: List<PageButton> = emptyList(),
    ) : SettingsFound
}

/**
 * The phone app's settings as a small JSON file, to set up another phone the same way
 * (#1709), like the PC app's own (#1607):
 * `{ "format": 1, "app": "NectarLink", "device": "phone", "version": "…", "settings": { key: value } }`.
 * Only what's in [CopiedSettings] goes in or is read; anything else in a file is skipped.
 */
internal object SettingsFile {
    /** The format this build writes and reads. A newer one is refused whole: its keys may mean something else. */
    const val FORMAT = 1
    const val MIME = "application/json"
    const val NAME = "NectarLink phone settings.json"

    /** Far larger than any settings file: a bigger one isn't read. */
    private const val MAX_BYTES = 1024 * 1024
    private const val PHONE = "phone"

    /** This phone's settings, all of them that it has. */
    fun export(context: Context, state: CoreState): String {
        val phone = ThisPhone.of(context)
        val now = SettingsNow(context, state)
        val values = CopiedSettings.all.filterNot { now.offForItsMaker(it, phone) }
            .associateWith { now.copied(it) }.filter { (setting, value) -> setting.works(phone, value) }
        return write(values, BuildConfig.VERSION_NAME)
    }

    fun write(values: Map<CopiedSetting, Any>, version: String): String {
        val settings = JSONObject()
        for ((setting, value) in values) settings.put(setting.key, setting.json(value))
        return JSONObject()
            .put("format", FORMAT)
            .put("app", "NectarLink")
            .put("device", PHONE)
            .put("version", version)
            .put("settings", settings)
            .toString(2)
    }

    /** Reads the file at [uri] against this phone's settings. Blocking. */
    fun read(context: Context, uri: Uri, state: CoreState): SettingsFound {
        val text = try {
            text(context, uri) ?: return SettingsFound.Problem.NOT_SETTINGS
        } catch (_: IOException) {
            return SettingsFound.Problem.UNREADABLE
        } catch (_: RuntimeException) {
            // A provider may throw anything: no longer allowed (SecurityException), or its own trouble.
            return SettingsFound.Problem.UNREADABLE
        }
        val phone = ThisPhone.of(context)
        val now = SettingsNow(context, state)
        return parse(text, phone, now::value)
    }

    /** What [text] would change on [phone], whose settings are what [now] says. */
    fun parse(text: String, phone: ThisPhone, now: (CopiedSetting) -> Any): SettingsFound {
        val file = json(text) ?: return SettingsFound.Problem.NOT_SETTINGS
        val format = file.opt("format") as? Int ?: return SettingsFound.Problem.NOT_SETTINGS
        val settings = file.optJSONObject("settings")
        if (file.opt("app") != "NectarLink" || format < 1) return SettingsFound.Problem.NOT_SETTINGS
        if (file.opt("device") != PHONE) return SettingsFound.Problem.FROM_PC
        if (format > FORMAT) return SettingsFound.Problem.NEWER
        if (settings == null) return SettingsFound.Problem.NOT_SETTINGS

        val changes = linkedMapOf<CopiedSetting, Any>()
        val byHand = mutableListOf<CopiedSetting>()
        val notHere = mutableListOf<CopiedSetting>()
        var unknown = 0
        for (key in settings.keys()) {
            val setting = CopiedSettings.byKey(key)
            val value = setting?.read(settings.opt(key))
            when {
                setting == null || value == null -> unknown++
                value == now(setting) -> Unit
                !setting.works(phone, value) -> notHere += setting
                value == setting.never -> byHand += setting
                else -> changes[setting] = value
            }
        }
        // One that goes by another switch would change along with it, so it's set as the file has it.
        for (setting in CopiedSettings.all) {
            val place = setting.place as? Place.Saved ?: continue
            val follows = place.follows ?: continue
            if (setting in changes || changes.keys.none { it.place == Place.Saved(place.file, follows) }) continue
            setting.read(settings.opt(setting.key))?.let { changes[setting] = it }
        }
        val pages = changes.entries.firstOrNull { it.key.place == Place.ControlPages }?.let { PagesJson.read(it.value as String) }
        return SettingsFound.Settings(changes, byHand, notHere, unknown, pages?.let(PagesFile::turnedOff).orEmpty())
    }

    /** [text] as a JSON object, or null. Nested thousands deep, a file overflows the reader's stack. */
    internal fun json(text: String): JSONObject? = try {
        JSONObject(text)
    } catch (_: JSONException) {
        null
    } catch (_: StackOverflowError) {
        null
    }

    /** The file's text, or null when it's far too big to be settings. */
    private fun text(context: Context, uri: Uri): String? {
        // Only what another app hands over: never a path, which could name one of this app's own files.
        if (uri.scheme != "content") throw IOException("not a document")
        val stream = context.contentResolver.openInputStream(uri) ?: throw IOException("nothing to read")
        return stream.use { input ->
            val bytes = ByteArrayOutputStream()
            val buffer = ByteArray(16 * 1024)
            while (true) {
                val count = input.read(buffer)
                if (count < 0) break
                bytes.write(buffer, 0, count)
                if (bytes.size() > MAX_BYTES) return null
            }
            // Some editors and tools put a byte order mark first.
            bytes.toByteArray().toString(Charsets.UTF_8).removePrefix("\uFEFF")
        }
    }
}
