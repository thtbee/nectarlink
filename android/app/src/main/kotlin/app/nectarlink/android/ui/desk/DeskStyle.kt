// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.desk

import android.content.Context
import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.text.font.FontFamily
import app.nectarlink.android.ui.theme.AppFonts

/**
 * How Desk clock looks (D380, #1219): its background, the clock's font and
 * layout, what it shows, and whether it dims itself in a dark room.
 */
@Immutable
data class DeskStyle(
    val background: Background = Background.Black,
    val font: Font = Font.Theme,
    val layout: Layout = Layout.Wide,
    val seconds: Boolean = false,
    val date: Boolean = true,
    val media: Boolean = true,
    val battery: Boolean = true,
    /** Night by itself when the light sensor says the room is dark. */
    val autoNight: Boolean = true,
    /** Slide back to the clock page after this long untouched on another page (#1356). */
    val autoReturn: AutoReturn = AutoReturn.Off,
    /** The to-do list (#1470); with nothing on it, there's nothing to show. */
    val tasks: Boolean = true,
    val tasksAtNight: TasksAtNight = TasksAtNight.Dim,
    /** Done tasks leave the list by themselves early each morning. */
    val clearTasksDaily: Boolean = false,
) {
    enum class Background { Black, Graphite, Accent }

    /** The font as chosen: [Theme] follows the app's theme. */
    enum class Font { Theme, Sans, Serif, Mono }

    /** The font the clock is drawn in. */
    enum class Face { Sans, Serif, Mono }

    /** Wide: "07:42" on one line. Stacked: the hours above the minutes, in portrait. */
    enum class Layout { Wide, Stacked }

    /** The to-do list at night: as dim as the time, or not at all. */
    enum class TasksAtNight { Dim, Hide }

    /** How long an untouched non-clock page waits before sliding back to the clock (#1356). */
    enum class AutoReturn(val seconds: Int?) {
        Off(null),
        Seconds45(45),
        Seconds90(90),
        Minutes3(180),
    }

    /** The face for [font]: Theme is Figtree in Bloom, Instrument Serif in Graphite. */
    fun face(graphite: Boolean): Face = when (font) {
        Font.Theme -> if (graphite) Face.Serif else Face.Sans
        Font.Sans -> Face.Sans
        Font.Serif -> Face.Serif
        Font.Mono -> Face.Mono
    }

    /** The background, always dark for a clock left on at night; [Background.Accent] is a deep tint of [primary]. */
    fun brush(primary: Color): Brush = when (background) {
        Background.Black -> Brush.verticalGradient(listOf(Color.Black, Color.Black))
        Background.Graphite -> Brush.verticalGradient(listOf(GRAPHITE, GRAPHITE))
        Background.Accent -> Brush.verticalGradient(
            listOf(primary.copy(alpha = 0.09f).compositeOver(Color(0xFF050506)), Color(0xFF030304)),
        )
    }

    fun save(context: Context) {
        prefs(context).edit()
            .putString(BACKGROUND, background.name)
            .putString(FONT, font.name)
            .putString(LAYOUT, layout.name)
            .putBoolean(SECONDS, seconds)
            .putBoolean(DATE, date)
            .putBoolean(MEDIA, media)
            .putBoolean(BATTERY, battery)
            .putBoolean(AUTO_NIGHT, autoNight)
            .putString(AUTO_RETURN, autoReturn.name)
            .putBoolean(TASKS, tasks)
            .putString(TASKS_AT_NIGHT, tasksAtNight.name)
            .putBoolean(CLEAR_TASKS_DAILY, clearTasksDaily)
            .apply()
    }

    companion object {
        private val GRAPHITE = Color(0xFF0D0D0E)
        internal const val PREFS = "desk"
        internal const val BACKGROUND = "background"
        internal const val FONT = "font"
        internal const val LAYOUT = "layout"
        internal const val SECONDS = "seconds"
        internal const val DATE = "date"
        internal const val MEDIA = "media"
        internal const val BATTERY = "battery"
        internal const val AUTO_NIGHT = "auto_night"
        internal const val AUTO_RETURN = "auto_return"
        internal const val TASKS = "tasks"
        internal const val TASKS_AT_NIGHT = "tasks_at_night"
        internal const val CLEAR_TASKS_DAILY = "clear_tasks_daily"

        private fun prefs(context: Context) =
            context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

        fun load(context: Context): DeskStyle {
            val p = prefs(context)
            val default = DeskStyle()
            return DeskStyle(
                background = p.getString(BACKGROUND, null)
                    ?.let { name -> Background.entries.firstOrNull { it.name == name } } ?: default.background,
                font = p.getString(FONT, null)?.let { name -> Font.entries.firstOrNull { it.name == name } }
                    ?: default.font,
                layout = p.getString(LAYOUT, null)?.let { name -> Layout.entries.firstOrNull { it.name == name } }
                    ?: default.layout,
                seconds = p.getBoolean(SECONDS, default.seconds),
                date = p.getBoolean(DATE, default.date),
                media = p.getBoolean(MEDIA, default.media),
                battery = p.getBoolean(BATTERY, default.battery),
                autoNight = p.getBoolean(AUTO_NIGHT, default.autoNight),
                autoReturn = p.getString(AUTO_RETURN, null)
                    ?.let { name -> AutoReturn.entries.firstOrNull { it.name == name } } ?: default.autoReturn,
                tasks = p.getBoolean(TASKS, default.tasks),
                tasksAtNight = p.getString(TASKS_AT_NIGHT, null)
                    ?.let { name -> TasksAtNight.entries.firstOrNull { it.name == name } } ?: default.tasksAtNight,
                clearTasksDaily = p.getBoolean(CLEAR_TASKS_DAILY, default.clearTasksDaily),
            )
        }
    }
}

/** The bundled font for [face]. */
internal fun AppFonts.of(face: DeskStyle.Face): FontFamily = when (face) {
    DeskStyle.Face.Sans -> sans
    DeskStyle.Face.Serif -> serif
    DeskStyle.Face.Mono -> mono
}
