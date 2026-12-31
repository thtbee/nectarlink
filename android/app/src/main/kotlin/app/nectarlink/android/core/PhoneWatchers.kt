// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.android.widget.UnlockWidget
import app.nectarlink.android.widget.WidgetTiles

/**
 * Which of the phone's content observers run. Their changes only go to PCs that are
 * connected (each PC reads the lists fresh when it connects), so with no PC online
 * none of them is needed.
 */
internal data class PhoneWatchers(val photos: Boolean, val contacts: Boolean, val sms: Boolean) {
    companion object {
        fun of(anyOnline: Boolean, photoAccess: Boolean, contactsAccess: Boolean, smsReadable: Boolean) = PhoneWatchers(
            photos = anyOnline && photoAccess,
            contacts = anyOnline && contactsAccess,
            sms = anyOnline && smsReadable,
        )
    }
}

/**
 * What the home-screen widgets show: each device's name, link, wake state, battery and
 * volume, whether the actions picked for a widget work, the newest clip from a PC and the
 * newest file a PC sent. They redraw only when this changes.
 */
internal fun widgetInputs(state: CoreState): List<Any?> = listOf(
    state.devices.map { d ->
        listOf(
            d.id,
            d.name,
            d.online,
            d.canWake,
            d.wakeState,
            d.battery?.level,
            d.battery?.charging,
            d.deckState?.volume,
            d.deckState?.muted,
            // Which of the actions picked for a widget work (#1442).
            d.unlockEnabled,
            WIDGET_FEATURES.map(d::has),
        )
    },
    // A PC on the phone's own hotspot says so (#1351).
    state.onOwnHotspot,
    state.clipboardHistory.filter { it.incoming }.maxByOrNull { it.timestamp }?.id,
    state.timeline.firstOrNull { it.incoming }?.id,
)

/** What the actions picked for a widget need from a PC. */
private val WIDGET_FEATURES = listOf(WidgetTiles.PC_ACTIONS, WidgetTiles.PC_SCREEN_OFF, UnlockWidget.UNLOCK_FROM_PHONE)
