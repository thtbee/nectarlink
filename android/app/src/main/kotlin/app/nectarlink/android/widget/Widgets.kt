// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.widget

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.text.format.DateUtils
import android.util.Log
import android.widget.RemoteViews
import android.widget.Toast
import androidx.core.content.edit
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.CoreStatus
import app.nectarlink.android.core.Device
import app.nectarlink.android.core.movedId
import app.nectarlink.android.media.PcMedia
import app.nectarlink.android.ui.MainActivity
import app.nectarlink.android.ui.Preferences
import app.nectarlink.android.ui.theme.Appearance
import kotlin.math.roundToInt
import kotlinx.coroutines.flow.StateFlow

/**
 * Fades the view [id] to [alpha]. Before Android 12 a widget can't set a view's alpha: Android draws
 * none of it then and says it couldn't be loaded. A [picture] (an `ImageView`) fades by its image
 * there, anything else stays as it is.
 */
internal fun RemoteViews.fade(id: Int, alpha: Float, picture: Boolean = false) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        setFloat(id, "setAlpha", alpha)
    } else if (picture) {
        setInt(id, "setImageAlpha", (alpha * 255).roundToInt())
    }
}

/**
 * A Bloom home-screen widget. None of them wake the phone on a timer
 * (`updatePeriodMillis="0"`): [Widgets.refreshAll] redraws them when what
 * they show changes.
 */
abstract class BloomWidget : AppWidgetProvider() {
    /** Widget [id] as it looks at the size [options] gives, for [state], with what the user picked for it. */
    internal abstract fun render(
        context: Context,
        id: Int,
        options: Bundle,
        state: CoreState?,
        config: WidgetConfig = WidgetConfigs.of(context, id),
    ): RemoteViews

    override fun onDeleted(context: Context, ids: IntArray) {
        for (id in ids) {
            Widgets.forgetPc(context, id)
            WidgetConfigs.forget(context, id)
        }
    }

    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        val app = context.applicationContext as? NectarlinkApplication ?: return
        val core = if (Preferences.canReconnectInBackground(app)) {
            app.core.also { it.start() }
        } else app.coreIfInitialized() ?: return
        val state = core.state.value
        // While Core starts, the devices aren't loaded yet: keep what's drawn
        // rather than flash "No PC paired". Core redraws once it's ready.
        if (state.status == CoreStatus.Starting && state.devices.isEmpty()) return
        draw(context, manager, ids, state)
    }

    override fun onAppWidgetOptionsChanged(context: Context, manager: AppWidgetManager, id: Int, options: Bundle) {
        // As in onUpdate: without the devices, what's drawn stays.
        val state = (context.applicationContext as? NectarlinkApplication)?.coreIfInitialized()?.state?.value ?: return
        if (state.status == CoreStatus.Starting && state.devices.isEmpty()) return
        runCatching { manager.updateAppWidget(id, render(context, id, options, state)) }
            .onFailure { Log.w(TAG, "couldn't draw widget $id", it) }
    }

    fun draw(context: Context, manager: AppWidgetManager, ids: IntArray, state: CoreState?) {
        for (id in ids) {
            runCatching { manager.updateAppWidget(id, render(context, id, manager.getAppWidgetOptions(id), state)) }
                .onFailure { Log.w(TAG, "couldn't draw widget $id", it) }
        }
    }

    private companion object {
        const val TAG = "BloomWidget"
    }
}

/** What the widgets share: redrawing them, the PC they act on, and their taps. */
object Widgets {
    private val providers: List<BloomWidget> = listOf(
        PcWidgetProvider(),
        NowPlayingWidgetProvider(),
        ActionsWidgetProvider(),
        FromPcWidgetProvider(),
        UnlockWidgetProvider(),
    )

    /** Redraws every placed widget, from [state] or Core's current one. */
    fun refreshAll(context: Context, state: CoreState? = null) {
        val manager = runCatching { AppWidgetManager.getInstance(context) }.getOrNull() ?: return
        val current = state ?: (context.applicationContext as? NectarlinkApplication)?.coreIfInitialized()?.state?.value
        for (widget in providers) {
            val ids = runCatching { manager.getAppWidgetIds(ComponentName(context, widget.javaClass)) }.getOrNull()
            if (ids == null || ids.isEmpty()) continue
            widget.draw(context, manager, ids, current)
        }
    }

    /**
     * Redraws the widgets for something that isn't in Core's state: the phone's night mode, its
     * text size, language or colours. Without the devices, what's drawn stays.
     */
    fun redraw(context: Context) {
        val state = (context.applicationContext as? NectarlinkApplication)?.coreIfInitialized()?.state?.value ?: return
        if (state.status == CoreStatus.Starting && state.devices.isEmpty()) return
        refreshAll(context, state)
    }

    /** Whether NectarLink is off after Quit, and says so if it is. [resumed]: the tap started it again. */
    internal fun saysOff(context: Context, resumed: Boolean): Boolean {
        if (resumed || !Preferences.isAppQuit(context)) return false
        Toast.makeText(context.applicationContext, R.string.widget_app_off, Toast.LENGTH_LONG).show()
        return true
    }

    /** The app's look, kept current: held here, so its listener lives as long as the process. */
    @Volatile private var preferences: Preferences? = null

    @Synchronized
    private fun preferences(context: Context): Preferences =
        preferences ?: Preferences(context.applicationContext).also { preferences = it }

    fun appearance(context: Context): StateFlow<Appearance> = preferences(context).appearance

    /** What [pcId] plays, if anything. */
    internal fun media(context: Context, pcId: String): PcMedia.Summary? =
        (context.applicationContext as? NectarlinkApplication)?.coreIfInitialized()?.pcMedia?.summaries?.value?.get(pcId)

    /** The paired PCs, the ones a widget can act on. */
    fun pcs(state: CoreState?): List<Device> = state?.devices.orEmpty().filter { !it.isAndroid }

    /** The PC the widgets act on by default: the first connected one, else the first paired. */
    fun primaryPc(state: CoreState?): Device? {
        val pcs = pcs(state)
        return pcs.firstOrNull { it.online } ?: pcs.firstOrNull()
    }

    internal fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /** The PC widget [widgetId] shows: the one picked for it and never another, or [primaryPc] while none was picked. */
    fun pcFor(context: Context, widgetId: Int, state: CoreState?): Device? {
        val picked = pickedPc(context, widgetId) ?: return primaryPc(state)
        return pcs(state).firstOrNull { it.id == picked }
    }

    /** Whether the PC picked for widget [widgetId] isn't paired any more, while others are: a tap picks one of those. */
    fun pcIsGone(context: Context, widgetId: Int, state: CoreState?): Boolean =
        pcs(state).isNotEmpty() && pcFor(context, widgetId, state) == null

    /** The PC picked for widget [widgetId], if one was; it may since have been unpaired. */
    fun pickedPc(context: Context, widgetId: Int): String? = prefs(context).getString(KEY_PC + widgetId, null)

    fun choosePc(context: Context, widgetId: Int, pcId: String) {
        prefs(context).edit { putString(KEY_PC + widgetId, pcId) }
        refreshAll(context)
    }

    fun forgetPc(context: Context, widgetId: Int) {
        prefs(context).edit { remove(KEY_PC + widgetId) }
    }

    /** The widgets of a PC that was paired again go along to its new ID. [replaced] is each old ID with the one after it. */
    fun movePcs(context: Context, replaced: Map<String, String>) {
        val prefs = prefs(context)
        val moved = prefs.all.filterKeys { it.startsWith(KEY_PC) }
            .mapNotNull { (key, pc) -> (pc as? String)?.let { key to it } }
            .filter { (_, pc) -> movedId(pc, replaced) != pc }
        if (moved.isEmpty()) return
        prefs.edit { for ((key, pc) in moved) putString(key, movedId(pc, replaced)) }
        redraw(context)
    }

    /** The PC's OS as a small logo, or a plain monitor for one that doesn't say. */
    fun osIcon(pc: Device): Int = when (pc.os) {
        "windows" -> R.drawable.ic_os_windows
        "macos" -> R.drawable.ic_os_macos
        "linux" -> R.drawable.ic_os_linux
        else -> R.drawable.ic_widget_pc
    }

    /** Opens the power menu for [pcId] over the home screen. */
    fun powerMenu(context: Context, widgetId: Int, pcId: String): PendingIntent =
        activity(context, widgetId * 4 + 1, WidgetMenuActivity.powerIntent(context, pcId))

    /** Opens the list of PCs to pick the one widget [widgetId] shows; [thenUnlock] also unlocks the one picked. */
    fun pcPicker(context: Context, widgetId: Int, thenUnlock: Boolean = false): PendingIntent =
        activity(context, widgetId * 4 + 2, WidgetMenuActivity.pickIntent(context, widgetId, thenUnlock))

    fun openApp(context: Context): PendingIntent = PendingIntent.getActivity(
        context,
        REQ_OPEN_APP,
        Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP),
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )

    /** [intent], a `SendActivity` one for [pcId]: with the PC in its data, as in [action]. */
    fun send(context: Context, requestCode: Int, intent: Intent, pcId: String): PendingIntent =
        activity(context, requestCode, intent.setData(actionUri("send", pcId)))

    fun activity(context: Context, requestCode: Int, intent: Intent): PendingIntent = PendingIntent.getActivity(
        context,
        requestCode,
        intent,
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )

    /**
     * A tap handled by [PcWidgetProvider.ActionReceiver], which no other app can send to.
     * Android tells PendingIntents apart by their intent, not its extras, so the PC is in
     * the intent's data too: otherwise two widgets for different PCs would share one, and
     * Wake on one would wake the PC of whichever was drawn last.
     */
    fun action(context: Context, action: String, pcId: String?, extras: Bundle? = null): PendingIntent {
        val intent = Intent(context, PcWidgetProvider.ActionReceiver::class.java)
            .setAction(action)
            .setData(actionUri(action, pcId))
        if (!pcId.isNullOrEmpty()) intent.putExtra(PcWidgetProvider.EXTRA_PC_ID, pcId)
        if (extras != null) intent.putExtras(extras)
        return PendingIntent.getBroadcast(
            context,
            action.hashCode(),
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }

    /** What tells one PC's widget action from another's (see [action]). */
    internal fun actionUri(action: String, pcId: String?): Uri =
        Uri.Builder().scheme("nectarlink-widget").authority("action").appendPath(action)
            .appendPath(pcId.orEmpty()).build()

    /** When something arrived, as a clock time today or a date before, which doesn't go stale on the home screen. */
    fun whenText(context: Context, secs: Long): String {
        val ms = secs * 1000L
        val flags = if (DateUtils.isToday(ms)) {
            DateUtils.FORMAT_SHOW_TIME
        } else {
            DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_ABBREV_MONTH
        }
        return DateUtils.formatDateTime(context, ms, flags)
    }

    /** The phone's text size, 1 for the usual one. */
    internal fun fontScale(context: Context): Float = context.resources.configuration.fontScale

    internal fun px(context: Context, dp: Int): Int = (dp * context.resources.displayMetrics.density).toInt()

    /**
     * How wide a name with an arrow after it may get, in pixels, on a widget with [taken] dp beside
     * it: without this a long one pushes the arrow out.
     */
    internal fun nameWidth(context: Context, options: Bundle, taken: Int): Int {
        val landscape = context.resources.configuration.orientation == Configuration.ORIENTATION_LANDSCAPE
        val width = if (landscape) options.getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_WIDTH) else widthDp(options)
        return if (width <= 0) Int.MAX_VALUE else px(context, (width - taken).coerceAtLeast(24))
    }

    /** The widget's width in dp upright, from its options; 0 where the launcher doesn't say. */
    fun widthDp(options: Bundle): Int = options.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH)

    /** The widget's height in dp as the launcher lays it out, from its options. */
    fun heightDp(options: Bundle): Int =
        maxOf(options.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT), options.getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT))

    private const val REQ_OPEN_APP = 100
    private const val PREFS = "widgets"
    private const val KEY_PC = "pc_"
}
