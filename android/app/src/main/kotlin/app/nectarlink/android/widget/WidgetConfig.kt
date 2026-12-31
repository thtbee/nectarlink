// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.widget

import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.content.Context
import android.os.Build
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.core.content.edit
import app.nectarlink.android.R
import app.nectarlink.android.ui.Preferences

/** What a widget's button can do (#1442). [key] is what's saved: it never changes. */
internal enum class WidgetAction(val key: String, @StringRes val label: Int, @DrawableRes val icon: Int) {
    CLIPBOARD("clipboard", R.string.widget_pc_send_clipboard, R.drawable.ic_widget_clip),
    FILES("files", R.string.action_send_files, R.drawable.ic_widget_send),
    RING("ring", R.string.widget_pc_ring, R.drawable.ic_widget_bell),
    POWER("power", R.string.widget_power, R.drawable.ic_widget_power),
    LOCK("lock", R.string.widget_power_lock, R.drawable.ic_lock),
    SLEEP("sleep", R.string.action_sleep_pc, R.drawable.ic_dark_mode),
    SCREEN_OFF("screen_off", R.string.action_screen_off_pc, R.drawable.ic_desktop),
    UNLOCK("unlock", R.string.action_unlock_pc, R.drawable.ic_lock_open),
    WAKE("wake", R.string.widget_pc_wake, R.drawable.ic_bolt),
    CONTROL("control", R.string.action_remote_pc, R.drawable.ic_trackpad_input),
    DECK("deck", R.string.action_deck_pc, R.drawable.ic_deck),
    WEBCAM("webcam", R.string.action_webcam_pc, R.drawable.ic_videocam),
    CHAT("chat", R.string.action_chat, R.drawable.ic_chat),
    PREVIOUS("previous", R.string.media_previous, R.drawable.ic_skip_previous),
    PLAY_PAUSE("play_pause", R.string.deck_default_play_pause, R.drawable.ic_play),
    NEXT("next", R.string.media_next, R.drawable.ic_skip_next),
    VOLUME_DOWN("volume_down", R.string.deck_default_volume_down, R.drawable.ic_volume_down),
    VOLUME_UP("volume_up", R.string.deck_default_volume_up, R.drawable.ic_speaker),
    MUTE("mute", R.string.pc_audio_mute, R.drawable.ic_sound_off),

    /** The two rows of From your PC. */
    LAST_CLIP("last_clip", R.string.timeline_filter_clips, R.drawable.ic_widget_clip),
    LAST_FILE("last_file", R.string.timeline_filter_files, R.drawable.ic_widget_file),
    ;

    companion object {
        fun byKey(key: String): WidgetAction? = entries.firstOrNull { it.key == key }
    }
}

/** The widgets, with the actions each one can show and the ones it starts with. */
internal enum class WidgetKind(
    val provider: Class<out BloomWidget>,
    @StringRes val title: Int,
    val standard: List<WidgetAction>,
    val choices: List<WidgetAction>,
    /** Its size in dp where the launcher doesn't say. */
    val width: Int,
    val height: Int,
    /** Whether it shows one PC, which the user can pick. */
    val ofOnePc: Boolean = true,
) {
    PC(
        PcWidgetProvider::class.java,
        R.string.widget_pc_title,
        standard = listOf(WidgetAction.RING, WidgetAction.POWER),
        // Not Wake: it's there by itself while the PC is off.
        choices = listOf(
            WidgetAction.RING, WidgetAction.POWER, WidgetAction.CLIPBOARD, WidgetAction.FILES, WidgetAction.LOCK, WidgetAction.SLEEP,
            WidgetAction.SCREEN_OFF, WidgetAction.UNLOCK, WidgetAction.CONTROL, WidgetAction.DECK, WidgetAction.WEBCAM, WidgetAction.CHAT,
            WidgetAction.PLAY_PAUSE, WidgetAction.MUTE,
        ),
        width = 160,
        height = 180,
    ),
    NOW_PLAYING(
        NowPlayingWidgetProvider::class.java,
        R.string.widget_now_playing_title,
        standard = listOf(WidgetAction.PREVIOUS, WidgetAction.PLAY_PAUSE, WidgetAction.NEXT),
        choices = listOf(
            WidgetAction.PREVIOUS, WidgetAction.PLAY_PAUSE, WidgetAction.NEXT, WidgetAction.VOLUME_DOWN, WidgetAction.VOLUME_UP, WidgetAction.MUTE,
        ),
        width = 320,
        height = 160,
    ),
    ACTIONS(
        ActionsWidgetProvider::class.java,
        R.string.widget_actions_title,
        standard = listOf(WidgetAction.CLIPBOARD, WidgetAction.FILES, WidgetAction.RING, WidgetAction.POWER),
        choices = WidgetAction.entries.filter { it != WidgetAction.LAST_CLIP && it != WidgetAction.LAST_FILE },
        width = 320,
        height = 72,
    ),
    FROM_PC(
        FromPcWidgetProvider::class.java,
        R.string.widget_from_pc_title,
        standard = listOf(WidgetAction.LAST_CLIP, WidgetAction.LAST_FILE),
        choices = listOf(WidgetAction.LAST_CLIP, WidgetAction.LAST_FILE),
        width = 320,
        height = 180,
        ofOnePc = false,
    ),
    UNLOCK(
        UnlockWidgetProvider::class.java,
        R.string.action_unlock_pc,
        standard = emptyList(),
        choices = emptyList(),
        width = 72,
        height = 72,
    ),
    ;

    companion object {
        /** Which of NectarLink's widgets [widgetId] is, or null if it's none of them or gone. */
        fun of(context: Context, widgetId: Int): WidgetKind? {
            val provider = runCatching { AppWidgetManager.getInstance(context)?.getAppWidgetInfo(widgetId)?.provider }.getOrNull()
            if (provider == null || provider.packageName != context.packageName) return null
            return entries.firstOrNull { it.provider.name == provider.className }
        }
    }
}

/** Where a widget's colours come from. [key] is what's saved: it never changes. */
internal enum class WidgetLook(val key: String, @StringRes val label: Int) {
    /** The app's look, its mode and its colours, as they are now. */
    APP("app", R.string.widget_look_app),

    /** The phone's own colours (Material You), whatever the app looks like. */
    WALLPAPER("wallpaper", R.string.settings_dynamic_color),
    HONEY("honey", R.string.settings_seed_honey),
    GRAPHITE("graphite", R.string.theme_graphite),
    HIVE("hive", R.string.theme_hive),

    /** On the home screen since before widgets had a look: drawn as it was, until the user changes something. */
    AS_PLACED("as_placed", R.string.settings_seed_honey),
    ;

    companion object {
        fun byKey(key: String?): WidgetLook? = entries.firstOrNull { it.key == key }

        /** What the user picks from on this phone. */
        fun offered(sdk: Int = Build.VERSION.SDK_INT): List<WidgetLook> =
            entries.filter { it != AS_PLACED && (it != WALLPAPER || sdk >= Build.VERSION_CODES.S) }
    }
}

/** What the user picked for one widget. [actions] is null while it has the ones it starts with. */
internal data class WidgetConfig(val look: WidgetLook = WidgetLook.APP, val actions: List<WidgetAction>? = null) {
    /** What [kind] shows, in order: at least one, and only what it knows. */
    fun actionsOf(kind: WidgetKind): List<WidgetAction> =
        actions?.filter { it in kind.choices }?.distinct()?.ifEmpty { null } ?: kind.standard

    /** Its own colours from the first change on: a look that isn't picked yet stays the one it shows. */
    private fun changed(): WidgetConfig = if (look == WidgetLook.AS_PLACED) copy(look = WidgetLook.HONEY) else this

    fun withLook(look: WidgetLook): WidgetConfig = copy(look = look)

    /** With [action] on (last) or off. The last one on stays. */
    fun toggled(kind: WidgetKind, action: WidgetAction): WidgetConfig {
        val now = actionsOf(kind)
        val next = if (action in now) now - action else now + action
        return if (next.isEmpty()) this else changed().copy(actions = next)
    }

    /** With [action] one place earlier ([up]) or later. */
    fun moved(kind: WidgetKind, action: WidgetAction, up: Boolean): WidgetConfig {
        val now = actionsOf(kind).toMutableList()
        val at = now.indexOf(action)
        val to = if (up) at - 1 else at + 1
        if (at < 0 || to !in now.indices) return this
        now[at] = now[to].also { now[to] = now[at] }
        return changed().copy(actions = now)
    }
}

/** Each widget's [WidgetConfig], beside the PC picked for it. */
internal object WidgetConfigs {
    fun of(context: Context, widgetId: Int): WidgetConfig {
        rememberPlaced(context)
        val prefs = Widgets.prefs(context)
        return WidgetConfig(
            look = WidgetLook.byKey(prefs.getString(KEY_LOOK + widgetId, null)) ?: WidgetLook.APP,
            actions = prefs.getString(KEY_ACTIONS + widgetId, null)?.split(',')?.mapNotNull(WidgetAction::byKey),
        )
    }

    fun save(context: Context, widgetId: Int, config: WidgetConfig) {
        rememberPlaced(context)
        Widgets.prefs(context).edit {
            putString(KEY_LOOK + widgetId, config.look.key)
            if (config.actions == null) {
                remove(KEY_ACTIONS + widgetId)
            } else {
                putString(KEY_ACTIONS + widgetId, config.actions.joinToString(",") { it.key })
            }
        }
    }

    fun forget(context: Context, widgetId: Int) {
        Widgets.prefs(context).edit {
            remove(KEY_LOOK + widgetId)
            remove(KEY_ACTIONS + widgetId)
        }
    }

    /**
     * Once, before the first widget is drawn by a version that gives them a look: the ones on the
     * home screen already keep theirs ([WidgetLook.AS_PLACED]). A new install has none to keep.
     */
    @Synchronized
    fun rememberPlaced(context: Context, updated: () -> Boolean = { Preferences.wasUpdated(context) }) {
        val prefs = Widgets.prefs(context)
        if (prefs.getBoolean(KEY_KNOWN, false)) return
        val already = if (updated()) WidgetKind.entries.flatMap { placed(context, it) } else emptyList()
        prefs.edit {
            for (id in already) putString(KEY_LOOK + id, WidgetLook.AS_PLACED.key)
            putBoolean(KEY_KNOWN, true)
        }
    }

    /** The widgets of [kind] on the home screen. */
    fun placed(context: Context, kind: WidgetKind): List<Int> = runCatching {
        AppWidgetManager.getInstance(context)?.getAppWidgetIds(ComponentName(context, kind.provider))?.toList()
    }.getOrNull().orEmpty()

    private const val KEY_LOOK = "look_"
    private const val KEY_ACTIONS = "actions_"
    private const val KEY_KNOWN = "looks_known"
}
