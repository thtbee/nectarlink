// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.phonescreen

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.mirror.PhoneScreenShare
import app.nectarlink.android.ui.Preferences
import app.nectarlink.android.ui.theme.NectarlinkTheme
import app.nectarlink.core.MirrorInputEvent
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.map

/**
 * See screen: the screen of another phone or tablet, once someone allowed it there (#1775).
 *
 * It ends when this goes out of sight (Home, another app, this device locked) and coming back
 * asks again; turning the device, split screen and a fold don't end it. The window is a secure
 * one: no screenshot, no recording, and nothing of the other phone's screen in what this device
 * shows to a third one.
 */
class PhoneScreenActivity : ComponentActivity() {
    /** Keeps the look alive when Android makes this Activity anew, as for a change of language. */
    internal class Look : ViewModel() {
        var session: PhoneScreenSession? = null
    }

    private val look: Look by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        window.setFlags(WindowManager.LayoutParams.FLAG_SECURE, WindowManager.LayoutParams.FLAG_SECURE)
        val core = (application as? NectarlinkApplication)?.core ?: return finish()
        val id = intent.getStringExtra(EXTRA_DEVICE)
        val device = id?.let { core.state.value.device(it) }?.takeIf { it.isAndroid } ?: return finish()
        val name = core.state.value.distinctName(device.id)
        val session = look.session ?: PhoneScreenSession(
            scope = look.viewModelScope,
            overs = core.phoneScreenOver.filter { it.first == device.id }.map { it.second },
            askThere = { wanted -> core.phoneScreenAsk(device.id, longSide(), wanted) },
            leaveThere = { core.phoneScreenLeave(device.id) },
            takesTouch = { core.phoneTakes(device.id).touch },
        ).also {
            look.session = it
            it.ask()
        }
        WindowCompat.getInsetsController(window, window.decorView).apply {
            systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            hide(WindowInsetsCompat.Type.systemBars())
        }
        val preferences = Preferences(this)
        val offers = core.state.map { it.device(device.id)?.let { d -> d.power to d.features } }.distinctUntilChanged()
        setContent {
            val appearance by preferences.appearance.collectAsStateWithLifecycle()
            val state by session.state.collectAsStateWithLifecycle()
            val touchBlocked by core.phoneScreenTouchBlocked.collectAsStateWithLifecycle()
            val live = state == PhoneScreenSession.State.Live
            val usable by session.usable.collectAsStateWithLifecycle()
            // Read again when that phone says it can do more or less, as when Assist goes off there.
            val offered by offers.collectAsStateWithLifecycle(null)
            val takes = remember(state, offered) { core.phoneTakes(device.id) }
            val touch = usable && takes.touch && touchBlocked != device.id
            // This device's own back gesture is Back over there while its screen shows; Close leaves.
            BackHandler(enabled = live && touch) { core.phoneScreenInput(device.id, MirrorInputEvent.Key("back")) }
            NectarlinkTheme(appearance) {
                PhoneScreenView(
                    name = name,
                    seenBy = PhoneScreenShare.state.value.shown?.name ?: name,
                    state = state,
                    touch = touch,
                    several = takes.fingers,
                    picture = { modifier, aspect -> PhonePicture(core, device.id, session::shows, aspect, modifier) },
                    onInput = { core.phoneScreenInput(device.id, it) },
                    onAskAgain = session::ask,
                    onStopMine = {
                        PhoneScreenShare.stop(this)
                        session.ask()
                    },
                    onClose = ::finish,
                )
            }
        }
    }

    override fun onStop() {
        super.onStop()
        if (!isChangingConfigurations) look.session?.leave()
    }

    /** What this screen can show of it: its longer side in pixels. */
    private fun longSide(): Int = resources.displayMetrics.let { maxOf(it.widthPixels, it.heightPixels) }.coerceAtMost(MAX_SIZE)

    companion object {
        private const val EXTRA_DEVICE = "device"
        private const val MAX_SIZE = 1920

        fun intent(context: Context, deviceId: String): Intent =
            Intent(context, PhoneScreenActivity::class.java).putExtra(EXTRA_DEVICE, deviceId)
    }
}
