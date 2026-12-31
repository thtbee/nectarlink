// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.widget

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.view.View
import android.widget.RemoteViews
import android.widget.Toast
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.R
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.core.CoreStatus
import app.nectarlink.android.core.Device
import app.nectarlink.android.core.LocalLinks
import app.nectarlink.android.core.WakeState
import app.nectarlink.android.media.PcMedia
import app.nectarlink.core.Link
import app.nectarlink.core.MediaAction
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Glance: a PC with its OS's logo, whether it's connected, its battery or
 * when it was last seen, and Ring and the power menu (or the actions the user
 * picks), or Wake while it's off.
 * With more than one PC, its name picks the PC. Keeps the class name of the
 * first widget so widgets already on home screens carry on.
 */
class PcWidgetProvider : BloomWidget() {

    override fun render(context: Context, id: Int, options: Bundle, state: CoreState?, config: WidgetConfig): RemoteViews {
        val views = RemoteViews(context.packageName, R.layout.widget_pc)
        val tilePaint = WidgetPaint.of(context, config.look, state?.activeMediaColor)
        color(views, tilePaint)
        views.setOnClickPendingIntent(R.id.widget_root, Widgets.openApp(context))
        views.removeAllViews(R.id.widget_actions_row)
        val pc = Widgets.pcFor(context, id, state)
        if (pc == null) {
            val gone = Widgets.pcIsGone(context, id, state)
            if (gone) views.setOnClickPendingIntent(R.id.widget_root, Widgets.pcPicker(context, id))
            views.setTextViewText(R.id.widget_pc_name, context.getString(if (gone) R.string.widget_pc_gone else R.string.widget_pc_no_pc))
            views.setTextViewText(
                R.id.widget_pc_subtitle,
                context.getString(if (gone) R.string.widget_choose_pc else R.string.widget_pc_tap_to_pair),
            )
            views.setViewVisibility(R.id.widget_pc_on, View.GONE)
            views.setViewVisibility(R.id.widget_pc_off, View.GONE)
            views.setViewVisibility(R.id.widget_actions_row, View.GONE)
            views.setViewVisibility(R.id.widget_btn_wake, View.GONE)
            views.setViewVisibility(R.id.widget_pc_subtitle, View.VISIBLE)
            views.setViewVisibility(R.id.widget_fill, View.VISIBLE)
            views.setViewVisibility(R.id.widget_pc_chevron, View.GONE)
            views.setImageViewResource(R.id.widget_pc_icon, R.drawable.ic_widget_pc)
            return views
        }

        val name = pc.name.ifBlank { context.getString(R.string.your_pc) }
        views.setImageViewResource(R.id.widget_pc_icon, Widgets.osIcon(pc))
        val several = Widgets.pcs(state).size > 1
        views.setViewVisibility(R.id.widget_pc_chevron, if (several) View.VISIBLE else View.GONE)
        views.setInt(R.id.widget_pc_name, "setMaxWidth", Widgets.nameWidth(context, options, taken = if (several) 42 else 24))
        if (several) views.setOnClickPendingIntent(R.id.widget_pc_name_row, Widgets.pcPicker(context, id))
        views.setContentDescription(
            R.id.widget_pc_name_row,
            if (several) "$name. ${context.getString(R.string.widget_choose_pc)}" else null,
        )

        views.setTextViewText(R.id.widget_pc_name, name)
        val waking = !pc.online && pc.wakeState == WakeState.Waking
        val pill = when {
            pc.online -> R.string.widget_pc_connected
            waking -> R.string.widget_pc_waking
            pc.link == Link.Connecting -> R.string.link_connecting
            else -> R.string.widget_pc_offline
        }
        views.setViewVisibility(R.id.widget_pc_on, if (pc.online) View.VISIBLE else View.GONE)
        views.setViewVisibility(R.id.widget_pc_off, if (pc.online) View.GONE else View.VISIBLE)
        views.setTextViewText(if (pc.online) R.id.widget_pc_status else R.id.widget_pc_status_off, context.getString(pill))
        views.setTextViewText(R.id.widget_pc_subtitle, subtitle(context, pc, state?.onOwnHotspot == true))

        val wake = !pc.online && pc.canWake && !waking
        // A short widget has no room for the "Seen" line and a whole Wake button.
        val height = Widgets.heightDp(options)
        val text = Widgets.fontScale(context)
        val short = wake && height in 1 until SHORT_DP + (LARGER_TEXT_DP * (text - 1f).coerceAtLeast(0f)).toInt()
        // With large text the buttons keep their room before that line does.
        val subtitle = if (pc.online) WidgetFit.glanceHasState(height, text) else !short
        views.setViewVisibility(R.id.widget_pc_subtitle, if (subtitle) View.VISIBLE else View.GONE)
        views.setViewVisibility(R.id.widget_actions_row, if (pc.online) View.VISIBLE else View.GONE)
        views.setViewVisibility(R.id.widget_fill, if (pc.online || short) View.GONE else View.VISIBLE)
        views.setViewVisibility(R.id.widget_btn_wake, if (wake) View.VISIBLE else View.GONE)
        if (pc.online) {
            val actions = config.actionsOf(WidgetKind.PC)
            val tiles = WidgetFit.glance(actions.size, Widgets.widthDp(options), height, text, standard = config.actions == null)
            val half = Widgets.px(context, WidgetFit.GRID_GAP_DP) / 2
            for (action in actions.take(tiles.count)) {
                val tile = WidgetTiles.tile(
                    context, id, action, pc, tilePaint, named = tiles.names, accent = false, halfGap = half, halfGapDown = 0,
                )
                views.addView(R.id.widget_actions_row, tile)
            }
        }
        if (wake) views.setOnClickPendingIntent(R.id.widget_btn_wake, Widgets.action(context, ACTION_WAKE_PC, pc.id))
        return views
    }

    private fun color(views: RemoteViews, paint: WidgetPaint) {
        paint.card(views)
        paint.picture(views, R.id.widget_pc_icon_fill, WidgetPalette::primaryContainer)
        paint.picture(views, R.id.widget_pc_icon, WidgetPalette::onPrimaryContainer)
        paint.picture(views, R.id.widget_pc_on_fill, WidgetPalette::primaryContainer)
        paint.text(views, R.id.widget_pc_status, WidgetPalette::onPrimaryContainer)
        paint.picture(views, R.id.widget_pc_off_line, WidgetPalette::outline)
        paint.text(views, R.id.widget_pc_status_off, WidgetPalette::onSurfaceVariant)
        paint.text(views, R.id.widget_pc_name, WidgetPalette::onSurface)
        paint.picture(views, R.id.widget_pc_chevron, WidgetPalette::onSurfaceVariant)
        paint.text(views, R.id.widget_pc_subtitle, WidgetPalette::onSurfaceVariant)
        paint.picture(views, R.id.widget_wake_fill, WidgetPalette::primary)
        paint.picture(views, R.id.widget_wake_icon, WidgetPalette::onPrimary)
        paint.text(views, R.id.widget_wake_label, WidgetPalette::onPrimary)
    }

    /** The battery while connected (how it connects without one), or when it was last seen. */
    private fun subtitle(context: Context, pc: Device, onOwnHotspot: Boolean): String = when (val link = pc.link) {
        is Link.Online -> {
            val battery = pc.battery
            when {
                battery != null && battery.charging ->
                    context.getString(R.string.widget_battery_charging, battery.level.toInt())
                battery != null -> context.getString(R.string.widget_battery, battery.level.toInt())
                link.relayed -> context.getString(R.string.link_away)
                link.bluetooth -> context.getString(R.string.link_bluetooth)
                link.usb -> context.getString(R.string.link_usb)
                link.usbNetwork -> context.getString(R.string.link_usb_network)
                LocalLinks.overOwnHotspot(link, onOwnHotspot) -> context.getString(R.string.link_hotspot)
                else -> context.getString(R.string.widget_link_lan)
            }
        }
        Link.Connecting -> ""
        is Link.Offline -> when (val seen = link.lastSeen) {
            null -> context.getString(R.string.link_never)
            // A clock time, not "2 minutes ago": the widget only redraws when something changes.
            else -> context.getString(R.string.widget_seen, Widgets.whenText(context, seen))
        }
    }

    /**
     * Not exported, so other apps can't send it taps to ring or wake a
     * paired PC, or play media on it. Every widget's buttons come here.
     */
    class ActionReceiver : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val action = intent.action ?: return
            val app = context.applicationContext as? NectarlinkApplication ?: return
            if (Widgets.saysOff(app, resumed = app.resumeAfterAndroidStop())) return
            app.core.start()
            if (action == ACTION_UNLOCK_PC) {
                val pcId = intent.getStringExtra(EXTRA_PC_ID)?.takeIf { it.isNotBlank() } ?: return
                unlock(app, pcId)
                return
            }
            val pending = goAsync()
            unlockScope.launch {
                try {
                    withTimeoutOrNull(TAP_WAIT_MS) {
                        val ready = app.core.state.first { it.status != CoreStatus.Starting }
                        if (ready.status is CoreStatus.Ready) dispatch(app, intent, action)
                    }
                } finally {
                    pending.finish()
                }
            }
        }

        private suspend fun dispatch(app: NectarlinkApplication, intent: Intent, action: String) {
            val context = app.applicationContext
            if (action == ACTION_COPY_CLIP) {
                val clip = intent.getStringExtra(EXTRA_CLIP_ID) ?: return
                app.core.copyClipboardHistory(clip)
                // Android 13 and later show their own confirmation.
                if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
                    Toast.makeText(context, R.string.clipboard_history_copied, Toast.LENGTH_SHORT).show()
                }
                return
            }
            val state = app.core.state.value
            val pcId = intent.getStringExtra(EXTRA_PC_ID)?.takeIf { it.isNotBlank() }
                ?: Widgets.primaryPc(state)?.id
                ?: return
            val pc = state.devices.firstOrNull { it.id == pcId }
            val pcName = pc?.name?.takeIf { it.isNotBlank() } ?: context.getString(R.string.your_pc)

            when (action) {
                ACTION_RING_PC -> {
                    if (!awaitOnline(app, pcId, pcName)) return
                    app.core.ring(pcId, true)
                    toast(context, context.getString(R.string.widget_pc_ringing_toast, pcName))
                }
                ACTION_WAKE_PC -> {
                    app.core.wake(pcId)
                    toast(context, context.getString(R.string.widget_pc_waking_toast, pcName))
                }
                ACTION_LOCK_PC, ACTION_SLEEP_PC -> {
                    if (!awaitOnline(app, pcId, pcName)) return
                    app.core.pcPower(pcId, sleep = action == ACTION_SLEEP_PC) { say(context, it) }
                }
                ACTION_SCREEN_OFF_PC -> {
                    if (!awaitOnline(app, pcId, pcName)) return
                    app.core.pcScreenOff(pcId) { say(context, it) }
                }
                ACTION_VOLUME_DOWN, ACTION_VOLUME_UP, ACTION_MUTE -> {
                    if (!awaitOnline(app, pcId, pcName)) return
                    val now = app.core.state.value.devices.firstOrNull { it.id == pcId }?.deckState ?: return
                    when (action) {
                        ACTION_MUTE -> app.core.setPcAudio(pcId, muted = !now.muted, byKeys = true)
                        // Turning it up unmutes it, as the phone's own volume buttons do.
                        ACTION_VOLUME_UP -> app.core.setPcAudio(
                            pcId, volume = now.volume.toInt() + VOLUME_STEP, muted = if (now.muted) false else null, byKeys = true,
                        )
                        else -> app.core.setPcAudio(pcId, volume = now.volume.toInt() - VOLUME_STEP, byKeys = true)
                    }
                }
                ACTION_MEDIA_PLAY_PAUSE, ACTION_MEDIA_NEXT, ACTION_MEDIA_PREVIOUS -> {
                    val media = app.core.pcMedia
                    val summary = media.summaries.first { pcId in it }[pcId] ?: return
                    val command = when (action) {
                        ACTION_MEDIA_NEXT -> MediaAction.NEXT
                        ACTION_MEDIA_PREVIOUS -> MediaAction.PREVIOUS
                        else -> if (summary.playing) MediaAction.PAUSE else MediaAction.PLAY
                    }
                    media.command(pcId, summary.playerId, command)
                }
            }
        }

        /**
         * Unlock PC from the home screen (#1341), with the app's rules (see
         * [UnlockWidget.blocked]). A tap that starts the app gives the PC a few
         * seconds to connect before saying it isn't.
         */
        private fun unlock(app: NectarlinkApplication, pcId: String) {
            val context = app.applicationContext
            val pending = goAsync()
            unlockScope.launch {
                try {
                    fun find(state: CoreState) = state.devices.firstOrNull { it.id == pcId }
                    val now = app.core.state.value
                    val settling = now.status == CoreStatus.Starting || find(now).let { it == null || it.link == Link.Connecting }
                    if (settling) {
                        withTimeoutOrNull(CONNECT_WAIT_MS) { app.core.state.first { find(it)?.online == true } }
                    }
                    val pc = find(app.core.state.value)
                    val name = pc?.name?.takeIf { it.isNotBlank() } ?: context.getString(R.string.your_pc)
                    val blocked = UnlockWidget.blocked(pc)
                    if (blocked != null) {
                        toast(context, context.getString(blocked, name))
                        return@launch
                    }
                    toast(context, context.getString(R.string.widget_unlock_asking, name))
                    // Why the PC won't, as a toast: the app may not be open to show it.
                    app.core.unlockPc(pcId) { why -> unlockScope.launch { toast(context, why) } }
                } finally {
                    pending.finish()
                }
            }
        }

        /** Gives a tap that started the app a moment to reach the PC, and says so if it's away. */
        private suspend fun awaitOnline(app: NectarlinkApplication, pcId: String, pcName: String): Boolean {
            val online = withTimeoutOrNull(ONLINE_WAIT_MS) {
                app.core.state.first { state -> state.devices.any { it.id == pcId && it.online } }
            } != null
            if (!online) toast(app, app.getString(R.string.pc_files_offline, pcName))
            return online
        }

        /** What came of it, once the PC answered. From any thread. */
        private fun say(context: Context, text: String) {
            unlockScope.launch { toast(context, text) }
        }

        private fun toast(context: Context, text: String) = Toast.makeText(context, text, Toast.LENGTH_SHORT).show()

        private companion object {
            const val CONNECT_WAIT_MS = 5_000L

            /** The app starting, then the PC connecting: under the 10 seconds Android gives a tap. */
            const val TAP_WAIT_MS = 8_000L
            const val ONLINE_WAIT_MS = 4_000L

            /** One press, of 100: what one press of the phone's volume buttons is. */
            const val VOLUME_STEP = 100 / PcMedia.VOLUME_STEPS
            val unlockScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
        }
    }

    companion object {
        /** Below this height (dp) the offline widget drops its "Seen" line for Wake. */
        private const val SHORT_DP = 160

        /** What its texts take more of at twice the usual text size, in dp. */
        private const val LARGER_TEXT_DP = 45
        const val ACTION_RING_PC = "app.nectarlink.widget.ACTION_RING_PC"
        const val ACTION_WAKE_PC = "app.nectarlink.widget.ACTION_WAKE_PC"
        const val ACTION_UNLOCK_PC = "app.nectarlink.widget.ACTION_UNLOCK_PC"
        const val ACTION_LOCK_PC = "app.nectarlink.widget.ACTION_LOCK_PC"
        const val ACTION_SLEEP_PC = "app.nectarlink.widget.ACTION_SLEEP_PC"
        const val ACTION_SCREEN_OFF_PC = "app.nectarlink.widget.ACTION_SCREEN_OFF_PC"
        const val ACTION_VOLUME_DOWN = "app.nectarlink.widget.ACTION_VOLUME_DOWN"
        const val ACTION_VOLUME_UP = "app.nectarlink.widget.ACTION_VOLUME_UP"
        const val ACTION_MUTE = "app.nectarlink.widget.ACTION_MUTE"
        const val ACTION_MEDIA_PLAY_PAUSE = "app.nectarlink.widget.ACTION_MEDIA_PLAY_PAUSE"
        const val ACTION_MEDIA_NEXT = "app.nectarlink.widget.ACTION_MEDIA_NEXT"
        const val ACTION_MEDIA_PREVIOUS = "app.nectarlink.widget.ACTION_MEDIA_PREVIOUS"
        const val ACTION_COPY_CLIP = "app.nectarlink.widget.ACTION_COPY_CLIP"
        const val EXTRA_PC_ID = "app.nectarlink.widget.EXTRA_PC_ID"
        const val EXTRA_CLIP_ID = "app.nectarlink.widget.EXTRA_CLIP_ID"
    }
}
