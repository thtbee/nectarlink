// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.content.Context
import app.nectarlink.android.ui.remote.ScreenAction.Builtin
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/** A button of the PC's screen as versions before Control PC's pages saved it. */
internal sealed interface ScreenAction {
    enum class Builtin(val id: String) : ScreenAction {
        Mode("mode"),
        LeftClick("left_click"),
        RightClick("right_click"),
        TaskView("task_view"),
        Keyboard("keyboard"),
        Escape("escape"),
        Copy("copy"),
        Paste("paste"),
        SwitchWindow("switch_window"),
        Undo("undo"),
        Monitor("monitor"),
        Quality("quality"),
    }

    data class Deck(val id: String) : ScreenAction
}

// Older desktops can reuse these IDs for newly created tiles. Upgrading adds a UUID to each.
private val numberedTileId = Regex("tile_(?:[1-9][0-9]{0,2}|x)")

internal fun isNumberedDeckTileId(id: String): Boolean = numberedTileId.matches(id)

/** The controls of one PC's screen as they were saved then. */
internal data class ScreenControls(
    val normal: Normal = Normal(),
    val fullscreen: Fullscreen = Fullscreen(),
) {
    data class Normal(
        val actions: List<ScreenAction> =
            listOf(Builtin.RightClick, Builtin.TaskView, Builtin.Keyboard, Builtin.Monitor, Builtin.Quality),
        val touchpadVisible: Boolean = true,
    )

    data class Fullscreen(
        val leftActions: List<ScreenAction> = listOf(
            Builtin.Mode, Builtin.LeftClick, Builtin.RightClick, Builtin.Keyboard, Builtin.Escape, Builtin.Copy, Builtin.Paste,
        ),
        val rightActions: List<ScreenAction> =
            listOf(Builtin.TaskView, Builtin.SwitchWindow, Builtin.Undo, Builtin.Quality, Builtin.Monitor),
    )

    companion object {
        val Default = ScreenControls()
    }
}

/**
 * Reads what older versions saved for each PC, until pages are saved in its place
 * ([app.nectarlink.android.ui.remote.pages.OldScreenControls]). Nothing writes it any more.
 */
internal object ScreenControlsPrefs {
    private const val PREFIX = "pc_screen_controls_"

    private fun prefs(context: Context) =
        context.applicationContext.getSharedPreferences("pc_viewer", Context.MODE_PRIVATE)

    /** What every PC has saved, by its ID. */
    fun all(context: Context): Map<String, ScreenControls> = prefs(context).all
        .filterKeys { it.startsWith(PREFIX) }
        .map { (key, value) -> key.removePrefix(PREFIX) to decode(value as? String) }
        .toMap()

    fun forget(context: Context, pcId: String) {
        prefs(context).edit().remove("$PREFIX$pcId").apply()
    }

    /** What's saved for the PC [old] is [new]'s, unless that one has its own. */
    fun move(context: Context, old: String, new: String) {
        val prefs = prefs(context)
        val saved = prefs.getString("$PREFIX$old", null) ?: return
        val edit = prefs.edit().remove("$PREFIX$old")
        if (!prefs.contains("$PREFIX$new")) edit.putString("$PREFIX$new", saved)
        edit.apply()
    }

    internal fun decode(raw: String?): ScreenControls {
        if (raw == null) return ScreenControls.Default
        return try {
            val saved = JSONObject(raw)
            val normal = saved.getJSONObject("normal")
            val fullscreen = saved.getJSONObject("fullscreen")
            val left = decodeActions(fullscreen.getJSONArray("left_actions"))
            ScreenControls(
                normal = ScreenControls.Normal(
                    actions = decodeActions(normal.getJSONArray("actions")),
                    touchpadVisible = normal.getBoolean("touchpad_visible"),
                ),
                fullscreen = ScreenControls.Fullscreen(
                    leftActions = left,
                    rightActions = decodeActions(fullscreen.getJSONArray("right_actions")) - left.toSet(),
                ),
            )
        } catch (_: JSONException) {
            ScreenControls.Default
        }
    }

    private fun decodeActions(array: JSONArray): List<ScreenAction> = (0 until array.length()).mapNotNull { index ->
        val key = array.optString(index)
        when (key.substringBefore(':')) {
            "builtin" -> Builtin.entries.firstOrNull { it.id == key.substringAfter(':') }
            "deck" -> key.substringAfter(':', "").takeIf { it.isNotEmpty() }?.let { ScreenAction.Deck(it) }
            else -> null
        }
    }.distinct()
}
