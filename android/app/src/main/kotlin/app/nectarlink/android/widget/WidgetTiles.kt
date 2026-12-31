// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.widget

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import android.view.View
import android.widget.RemoteViews
import app.nectarlink.android.R
import app.nectarlink.android.chat.ChatNotifications
import app.nectarlink.android.clipboard.SendActivity
import app.nectarlink.android.core.Device
import app.nectarlink.android.core.WakeState
import app.nectarlink.android.ui.MainActivity

/** The buttons the user picks for a widget: how each looks for a PC now, and what a tap does. */
internal object WidgetTiles {
    private const val DIM = 0.38f

    /**
     * Whether [action] does something for [pc] now. What can wait for the PC (sending, the chat,
     * the power menu with its Wake) does while the PC is away; the rest is dimmed.
     */
    fun works(context: Context, action: WidgetAction, pc: Device): Boolean = when (action) {
        WidgetAction.CLIPBOARD, WidgetAction.FILES, WidgetAction.POWER, WidgetAction.CHAT,
        WidgetAction.LAST_CLIP, WidgetAction.LAST_FILE,
        -> true
        WidgetAction.RING, WidgetAction.CONTROL, WidgetAction.DECK, WidgetAction.WEBCAM -> pc.online
        WidgetAction.LOCK, WidgetAction.SLEEP -> pc.online && pc.has(PC_ACTIONS)
        WidgetAction.SCREEN_OFF -> pc.online && pc.has(PC_SCREEN_OFF)
        WidgetAction.UNLOCK -> UnlockWidget.blocked(pc) == null
        WidgetAction.WAKE -> !pc.online && pc.canWake && pc.wakeState != WakeState.Waking
        WidgetAction.PREVIOUS -> pc.online && Widgets.media(context, pc.id)?.canPrevious == true
        WidgetAction.NEXT -> pc.online && Widgets.media(context, pc.id)?.canNext == true
        WidgetAction.PLAY_PAUSE -> pc.online && Widgets.media(context, pc.id) != null
        WidgetAction.VOLUME_DOWN, WidgetAction.VOLUME_UP, WidgetAction.MUTE -> pc.online && pc.deckState != null
    }

    /** What a tap does while [action] works for [pc], or when the PC can say itself why it doesn't. */
    internal fun tap(context: Context, widgetId: Int, action: WidgetAction, pc: Device): PendingIntent = when (action) {
        WidgetAction.CLIPBOARD ->
            Widgets.send(context, REQ_SEND_CLIP, SendActivity.sendClipboardIntent(context, pc.id), pc.id)
        WidgetAction.FILES ->
            Widgets.send(context, REQ_SEND_FILES, SendActivity.sendFilesIntent(context, pc.id), pc.id)
        WidgetAction.POWER -> Widgets.powerMenu(context, widgetId, pc.id)
        WidgetAction.RING -> Widgets.action(context, PcWidgetProvider.ACTION_RING_PC, pc.id)
        WidgetAction.LOCK -> Widgets.action(context, PcWidgetProvider.ACTION_LOCK_PC, pc.id)
        WidgetAction.SLEEP -> Widgets.action(context, PcWidgetProvider.ACTION_SLEEP_PC, pc.id)
        WidgetAction.SCREEN_OFF -> Widgets.action(context, PcWidgetProvider.ACTION_SCREEN_OFF_PC, pc.id)
        WidgetAction.UNLOCK -> Widgets.action(context, PcWidgetProvider.ACTION_UNLOCK_PC, pc.id)
        WidgetAction.WAKE -> Widgets.action(context, PcWidgetProvider.ACTION_WAKE_PC, pc.id)
        WidgetAction.CONTROL -> screen(context, action, EXTRA_REMOTE_PC, pc.id)
        WidgetAction.DECK -> screen(context, action, EXTRA_DECK_PC, pc.id)
        WidgetAction.WEBCAM -> screen(context, action, EXTRA_WEBCAM_PC, pc.id)
        WidgetAction.CHAT -> screen(context, action, ChatNotifications.EXTRA_OPEN_CHAT, pc.id)
        WidgetAction.PREVIOUS -> Widgets.action(context, PcWidgetProvider.ACTION_MEDIA_PREVIOUS, pc.id)
        WidgetAction.PLAY_PAUSE -> Widgets.action(context, PcWidgetProvider.ACTION_MEDIA_PLAY_PAUSE, pc.id)
        WidgetAction.NEXT -> Widgets.action(context, PcWidgetProvider.ACTION_MEDIA_NEXT, pc.id)
        WidgetAction.VOLUME_DOWN -> Widgets.action(context, PcWidgetProvider.ACTION_VOLUME_DOWN, pc.id)
        WidgetAction.VOLUME_UP -> Widgets.action(context, PcWidgetProvider.ACTION_VOLUME_UP, pc.id)
        WidgetAction.MUTE -> Widgets.action(context, PcWidgetProvider.ACTION_MUTE, pc.id)
        WidgetAction.LAST_CLIP, WidgetAction.LAST_FILE -> Widgets.openApp(context)
    }

    /**
     * Whether a dimmed [action] is still asked for: the PC says that locking is off there, and
     * Unlock PC says what's missing. The others open the app.
     */
    private fun saysWhy(action: WidgetAction, pc: Device): Boolean = when (action) {
        WidgetAction.UNLOCK -> true
        WidgetAction.LOCK, WidgetAction.SLEEP, WidgetAction.SCREEN_OFF -> pc.online
        else -> false
    }

    /** One of the app's own screens, for [pcId]. */
    private fun screen(context: Context, action: WidgetAction, extra: String, pcId: String): PendingIntent = Widgets.activity(
        context,
        REQ_SCREEN + action.ordinal,
        Intent(context, MainActivity::class.java)
            // With the PC in its data, as in Widgets.action: two widgets for two PCs each open their own.
            .setData(Widgets.actionUri(action.key, pcId))
            .putExtra(extra, pcId)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP),
    )

    private fun label(context: Context, action: WidgetAction, pc: Device?): String = context.getString(
        when {
            action == WidgetAction.MUTE && pc?.online == true && pc.deckState?.muted == true -> R.string.pc_audio_unmute
            else -> action.label
        },
    )

    private fun icon(context: Context, action: WidgetAction, pc: Device?): Int =
        if (action == WidgetAction.PLAY_PAUSE && pc?.online == true && Widgets.media(context, pc.id)?.playing == true) {
            R.drawable.ic_pause
        } else {
            action.icon
        }

    /**
     * A tile for [action], in a row with others. [pc] is null while none is paired: every tile
     * opens the app then. [halfGap] is the room at each side, in pixels ([halfGapDown]: above and below).
     */
    fun tile(
        context: Context,
        widgetId: Int,
        action: WidgetAction,
        pc: Device?,
        paint: WidgetPaint,
        named: Boolean,
        accent: Boolean,
        halfGap: Int,
        halfGapDown: Int,
    ): RemoteViews {
        val views = RemoteViews(context.packageName, if (accent) R.layout.widget_tile_accent else R.layout.widget_tile)
        val label = label(context, action, pc)
        views.setViewPadding(R.id.tile_slot, halfGap, halfGapDown, halfGap, halfGapDown)
        views.setImageViewResource(R.id.tile_icon, icon(context, action, pc))
        views.setTextViewText(R.id.tile_label, label)
        views.setViewVisibility(R.id.tile_label, if (named) View.VISIBLE else View.GONE)
        views.setContentDescription(R.id.tile, label)
        if (accent) {
            paint.picture(views, R.id.tile_fill, WidgetPalette::primaryContainer)
            paint.picture(views, R.id.tile_icon, WidgetPalette::onPrimaryContainer)
            paint.text(views, R.id.tile_label, WidgetPalette::onPrimaryContainer)
        } else {
            paint.picture(views, R.id.tile_fill, WidgetPalette::container)
            paint.picture(views, R.id.tile_icon, WidgetPalette::primary)
            paint.text(views, R.id.tile_label, WidgetPalette::onSurface)
        }
        val works = pc == null || works(context, action, pc)
        dim(views, R.id.tile, R.id.tile_icon, works)
        views.setOnClickPendingIntent(
            R.id.tile,
            if (pc != null && (works || saysWhy(action, pc))) tap(context, widgetId, action, pc) else Widgets.openApp(context),
        )
        return views
    }

    /** One of Now playing's buttons: Play or Pause is the wide one. Without a tap while it can't do anything. */
    fun control(context: Context, widgetId: Int, action: WidgetAction, pc: Device?, paint: WidgetPaint): RemoteViews {
        val primary = action == WidgetAction.PLAY_PAUSE
        val views = RemoteViews(context.packageName, if (primary) R.layout.widget_control_primary else R.layout.widget_control)
        views.setImageViewResource(R.id.control_icon, icon(context, action, pc))
        paint.picture(views, R.id.control_fill, if (primary) WidgetPalette::primary else WidgetPalette::container)
        paint.picture(views, R.id.control_icon, if (primary) WidgetPalette::onPrimary else WidgetPalette::onSurface)
        val works = pc != null && works(context, action, pc)
        dim(views, R.id.control, R.id.control_icon, works)
        val description = if (primary) {
            val playing = pc != null && works && Widgets.media(context, pc.id)?.playing == true
            context.getString(if (playing) R.string.media_pause else R.string.media_play)
        } else {
            label(context, action, pc)
        }
        views.setContentDescription(R.id.control, description)
        if (pc != null && works) views.setOnClickPendingIntent(R.id.control, tap(context, widgetId, action, pc))
        return views
    }

    /** Before Android 12 a widget can only fade a picture: the button's icon. */
    private fun dim(views: RemoteViews, button: Int, icon: Int, works: Boolean) {
        val alpha = if (works) 1f else DIM
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) views.fade(button, alpha) else views.fade(icon, alpha, picture = true)
    }

    /** What the picked actions need from a PC: a change of these redraws the widgets. */
    const val PC_ACTIONS = "device.pc_actions"
    const val PC_SCREEN_OFF = "device.pc_screen_off"

    // What MainActivity opens a screen by.
    private const val EXTRA_REMOTE_PC = "remote_pc"
    private const val EXTRA_DECK_PC = "deck_pc"
    private const val EXTRA_WEBCAM_PC = "webcam_pc"

    private const val REQ_SEND_CLIP = 101
    private const val REQ_SEND_FILES = 105
    private const val REQ_SCREEN = 200
}
