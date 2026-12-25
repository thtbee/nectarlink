// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import android.content.Context
import android.os.Build
import android.service.notification.NotificationListenerService
import android.util.Log
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.android.ui.Preferences
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Connects the notification listener when Android keeps notification access granted
 * but never connects it (HyperOS 3, #1625): no notification reaches a PC until the
 * user turns the access off and on in Android's settings.
 *
 * Once per start of the app: a few seconds in, a listener that isn't connected is
 * asked for again ([NotificationListenerService.requestRebind]). That only reconnects
 * a listener the app let go of itself, so when it's still not connected and Elevated
 * runs, the shell turns the access off and on again, as the user would
 * ([Elevated.reconnectNotificationListener]). Never after Quit, never without access
 * (that's the user's to give), never twice.
 */
internal object ListenerReconnect {
    private const val TAG = "ListenerReconnect"

    /** How long Android gets to connect the listener, at the start and after being asked. */
    internal const val CONNECT_WAIT_MS = 5_000L

    /** How long, after that, Elevated may take to start before the app stops waiting for it. */
    internal const val ELEVATED_WAIT_MS = 60_000L

    enum class Step {
        /** Connected, not allowed, quit, or already tried all there is. */
        NOTHING,

        /** Ask Android to bind the listener again. */
        ASK_ANDROID,

        /** Turn the access off and on again through Elevated. */
        TURN_OFF_AND_ON,
    }

    /**
     * What to do about the listener now: with access [granted] but not [connected], and
     * the app not [quit], first ask Android (unless already [asked]), then, on Android 10+
     * ([sdk]) with the Elevated helper running ([elevated]), turn the access off and on
     * (unless already [turned]).
     */
    fun next(
        granted: Boolean,
        connected: Boolean,
        quit: Boolean,
        elevated: Boolean,
        sdk: Int,
        asked: Boolean,
        turned: Boolean,
    ): Step = when {
        !granted || connected || quit -> Step.NOTHING
        !asked -> Step.ASK_ANDROID
        !turned && elevated && sdk >= Build.VERSION_CODES.Q -> Step.TURN_OFF_AND_ON
        else -> Step.NOTHING
    }

    /** Runs once as the core starts: see [ListenerReconnect]. */
    suspend fun watch(context: Context) {
        fun now(asked: Boolean) = next(
            granted = NotificationListener.hasAccess(context),
            connected = NotificationListener.instance != null,
            quit = Preferences.isAppQuit(context),
            elevated = Elevated.helperRunning,
            sdk = Build.VERSION.SDK_INT,
            asked = asked,
            turned = false,
        )
        delay(CONNECT_WAIT_MS)
        if (now(asked = false) != Step.ASK_ANDROID) return
        Log.i(TAG, "notification access is on but the listener isn't connected: asking Android to connect it")
        runCatching { NotificationListenerService.requestRebind(NotificationListener.component(context)) }
            .onFailure { Log.i(TAG, "asking Android to connect the listener didn't work", it) }
        delay(CONNECT_WAIT_MS)
        if (NotificationListener.instance != null) {
            Log.i(TAG, "the listener connected after asking Android")
            return
        }
        // Elevated may still be starting as the app opens.
        if (!Elevated.helperRunning) {
            withTimeoutOrNull(ELEVATED_WAIT_MS) { Elevated.state.first { it == Elevated.State.Running } }
        }
        if (now(asked = true) != Step.TURN_OFF_AND_ON) {
            val stuck = NotificationListener.instance == null && NotificationListener.hasAccess(context) &&
                !Preferences.isAppQuit(context)
            if (stuck && !Elevated.helperRunning) {
                Log.i(TAG, "the listener still isn't connected, and without Elevated the app can't turn notification access off and on")
            }
            return
        }
        val sent = Elevated.reconnectNotificationListener()
        Log.i(TAG, "the listener still isn't connected: Elevated turns notification access off and on (sent=$sent)")
        if (!sent) return
        delay(CONNECT_WAIT_MS)
        Log.i(TAG, "after turning notification access off and on: connected=${NotificationListener.instance != null}")
    }
}
