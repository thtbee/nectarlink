// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.content.Context
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import app.nectarlink.android.R
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.remote.ScreenAction.Builtin
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

internal sealed interface ScreenAction {
    enum class Builtin(val id: String, @StringRes val title: Int, @DrawableRes val icon: Int) : ScreenAction {
        Mode("mode", R.string.screen_controls_input_mode, NectarIcons.TouchApp),
        LeftClick("left_click", R.string.pc_mirror_left_click, NectarIcons.LeftClick),
        RightClick("right_click", R.string.pc_mirror_right_click, NectarIcons.RightClick),
        TaskView("task_view", R.string.pc_mirror_task_view, NectarIcons.TaskView),
        Keyboard("keyboard", R.string.pc_mirror_keyboard, NectarIcons.Keyboard),
        Escape("escape", R.string.remote_key_esc, NectarIcons.Keyboard),
        Copy("copy", R.string.remote_key_copy, NectarIcons.Copy),
        Paste("paste", R.string.remote_key_paste, NectarIcons.Clipboard),
        SwitchWindow("switch_window", R.string.deck_default_switch_window, NectarIcons.Window),
        Undo("undo", R.string.remote_key_undo, NectarIcons.Undo),
        Monitor("monitor", R.string.screen_controls_monitor, NectarIcons.Desktop),
        Quality("quality", R.string.screen_controls_quality, NectarIcons.Tune),
    }

    data class Deck(val id: String) : ScreenAction
}

internal val ScreenAction.key: String
    get() = when (this) {
        is Builtin -> "builtin:$id"
        is ScreenAction.Deck -> "deck:$id"
    }

// Older desktops can reuse these IDs for newly created tiles. Upgrading adds a UUID to each.
private val numberedTileId = Regex("tile_(?:[1-9][0-9]{0,2}|x)")

internal fun isNumberedDeckTileId(id: String): Boolean = numberedTileId.matches(id)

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

        // The stock narrow full-screen overlay has a different order from the two stock rails.
        val defaultOverlay = listOf(
            Builtin.Mode, Builtin.LeftClick, Builtin.RightClick, Builtin.TaskView, Builtin.Keyboard,
            Builtin.Escape, Builtin.Copy, Builtin.Paste, Builtin.SwitchWindow, Builtin.Undo, Builtin.Monitor, Builtin.Quality,
        )
    }
}

internal object ScreenControlsPrefs {
    private const val PREFIX = "pc_screen_controls_"

    private fun prefs(context: Context) =
        context.applicationContext.getSharedPreferences("pc_viewer", Context.MODE_PRIVATE)

    fun get(context: Context, pcId: String): ScreenControls =
        decode(prefs(context).getString("$PREFIX$pcId", null))

    fun set(context: Context, pcId: String, controls: ScreenControls) {
        if (controls == ScreenControls.Default) {
            forget(context, pcId)
        } else {
            prefs(context).edit().putString("$PREFIX$pcId", encode(controls)).apply()
        }
    }

    fun forget(context: Context, pcId: String) {
        prefs(context).edit().remove("$PREFIX$pcId").apply()
    }

    internal fun encode(controls: ScreenControls): String {
        val normal = JSONObject()
            .put("actions", JSONArray(controls.normal.actions.map { it.key }))
            .put("touchpad_visible", controls.normal.touchpadVisible)
        val fullscreen = JSONObject()
            .put("left_actions", JSONArray(controls.fullscreen.leftActions.map { it.key }))
            .put("right_actions", JSONArray(controls.fullscreen.rightActions.map { it.key }))
        return JSONObject().put("normal", normal).put("fullscreen", fullscreen).toString()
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
