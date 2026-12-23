// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.mirror

import android.app.Activity
import android.app.Application
import android.content.Context
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.Display
import android.widget.Toast
import app.nectarlink.android.R
import app.nectarlink.android.banking.AssistOnDemand
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.TouchPhase

/**
 * When this phone's own screen takes a PC's taps and keys: while the phone shows it that
 * screen, while the PC's mouse is over here, or, for typing only, while "Typing from" that
 * PC shows with its Stop typing. Locking the phone it may do at any time (#1633): that shows
 * and opens nothing, and the core lets it through only while mirroring is on for that PC.
 * App windows on the PC are displays of their own and aren't judged here.
 *
 * With "Ask before sharing my screen" on for a PC, only the first of these counts: its
 * tap on the phone is what lets that PC act here, so its mouse and typing alone don't.
 *
 * NectarLink's own screens and questions are for whoever holds the phone. A PC may leave
 * them (Back, Home), but not tap or type in them, and an answer that comes right after a
 * PC's own tap isn't taken for the owner's.
 */
internal object PcInput {
    internal enum class Verdict { TAKE, NOT_SHARED, OWN_SCREEN }

    /** Keys that leave or don't touch what's on the screen, so they work on NectarLink's screens too. */
    private val LEAVING_KEYS = setOf("back", "home", "recents", "lock", "keyboard_on", "keyboard_off")

    /** Keys that open something to tap: not part of typing. */
    private val NOT_TYPING_KEYS = setOf("notifications", "recents")

    /** How long after a PC's tap an answer to one of the phone's questions counts as that tap. */
    internal const val PC_TAP_MS = 2_000L
    private const val TOAST_EVERY_MS = 5_000L

    /** The PC whose mouse is over the phone's screen, between pointer.enter and pointer.leave. */
    @Volatile private var pointerFrom: String? = null
    @Volatile private var lastTapMs = 0L
    @Volatile private var lastToastMs = 0L

    /** The fingers a PC has down on the phone's screen. */
    private val fingersDown: MutableSet<UByte> = java.util.concurrent.ConcurrentHashMap.newKeySet()

    /** NectarLink's screens in front on the phone's own display. */
    private val ownScreens = java.util.Collections.newSetFromMap(java.util.WeakHashMap<Activity, Boolean>())

    /** Whether [pcId] may use its mouse and keyboard here now, going by "Ask before sharing my screen". */
    fun mayControl(context: Context, pcId: String): Boolean =
        mayControl(asks = MirrorAsk.isOn(context, pcId), shared = MirrorService.sharesScreenWith(pcId))

    internal fun mayControl(asks: Boolean, shared: Boolean): Boolean = !asks || shared

    fun pointerEntered(pcId: String) {
        pointerFrom = pcId
    }

    /** The mouse of [pcId] went back, or that PC is gone; whether its mouse was here. */
    fun pointerLeft(pcId: String): Boolean {
        if (pointerFrom != pcId) return false
        pointerFrom = null
        return true
    }

    /**
     * The phone's screen isn't shared with [pcId] any more. If its mouse is here and only that
     * let it act, the mouse goes, with any button it holds: a press must not stay down.
     */
    fun sharingEnded(context: Context, pcId: String) {
        if (mayControl(context, pcId) || !pointerLeft(pcId)) return
        Elevated.liftFingers(null)
        AssistOnDemand.pointer(context, pcId, false)
        Elevated.pointerStop()
    }

    /** Whether [input] from [pcId] goes to the phone's screen now; [typing]: "Typing from" that PC shows. */
    fun takes(context: Context, pcId: String, input: MirrorInputEvent, typing: Boolean): Boolean {
        val touch = input as? MirrorInputEvent.Touch
        val control = mayControl(context, pcId)
        val verdict = verdict(
            input,
            shared = MirrorService.sharesScreenWith(pcId),
            pointer = control && pointerFrom == pcId,
            typing = control && typing,
            ownScreen = ownScreenInFront(),
            fingerDown = touch != null && touch.pointer in fingersDown,
        )
        if (touch?.action == TouchPhase.UP) {
            fingersDown -= touch.pointer
        } else if (touch?.action == TouchPhase.DOWN && verdict == Verdict.TAKE) {
            fingersDown += touch.pointer
        }
        when (verdict) {
            Verdict.TAKE -> if (presses(input)) lastTapMs = SystemClock.elapsedRealtime()
            Verdict.OWN_SCREEN -> sayOwnScreen(context)
            Verdict.NOT_SHARED -> Unit
        }
        return verdict == Verdict.TAKE
    }

    /** The mouse [buttons] a PC's pointer may press now: none on NectarLink's own screens. */
    fun buttons(context: Context, buttons: Int): Int {
        if (buttons == 0) return 0
        if (ownScreenInFront()) {
            sayOwnScreen(context)
            return 0
        }
        lastTapMs = SystemClock.elapsedRealtime()
        return buttons
    }

    internal fun verdict(
        input: MirrorInputEvent,
        shared: Boolean,
        pointer: Boolean,
        typing: Boolean,
        ownScreen: Boolean,
        fingerDown: Boolean = false,
    ): Verdict {
        // A finger that went down has to come up again, whatever changed meanwhile.
        if (input is MirrorInputEvent.Touch && input.action == TouchPhase.UP && fingerDown) return Verdict.TAKE
        // A controller let go of: a stick held until now must not stay held.
        if (isAtRest(input)) return Verdict.TAKE
        // These say when typing starts and stops: "Typing from" shows or goes with them.
        if (input is MirrorInputEvent.Key && (input.key == "keyboard_on" || input.key == "keyboard_off")) return Verdict.TAKE
        if (input is MirrorInputEvent.Key && input.key == "lock") return Verdict.TAKE
        val allowed = shared || pointer || (typing && types(input))
        return when {
            !allowed -> Verdict.NOT_SHARED
            ownScreen && !(input is MirrorInputEvent.Key && input.key in LEAVING_KEYS) -> Verdict.OWN_SCREEN
            else -> Verdict.TAKE
        }
    }

    private fun types(input: MirrorInputEvent): Boolean = when (input) {
        is MirrorInputEvent.Text -> true
        is MirrorInputEvent.Key -> input.key !in NOT_TYPING_KEYS
        else -> false
    }

    /** A controller with nothing pressed or pushed. */
    private fun isAtRest(input: MirrorInputEvent): Boolean = input is MirrorInputEvent.Gamepad &&
        input.buttons.toInt() == 0 && input.lt.toInt() == 0 && input.rt.toInt() == 0 &&
        listOf(input.lx, input.ly, input.rx, input.ry).all { it.toInt() == 0 }

    /** Whether [input] can press a button on the phone. */
    internal fun presses(input: MirrorInputEvent): Boolean = when (input) {
        is MirrorInputEvent.Touch -> true
        is MirrorInputEvent.Key -> input.key == "enter" || input.key == "send"
        is MirrorInputEvent.Text -> input.text.any { it == '\n' || it == ' ' }
        is MirrorInputEvent.Gamepad -> !isAtRest(input)
        else -> false
    }

    /**
     * Whether the yes just given to one of the phone's questions may be a PC's own tap. It
     * then doesn't count, and the phone says to tap it here. For the answers themselves:
     * call it as the answer arrives.
     */
    fun answeredByPc(context: Context): Boolean {
        if (!isPcTap(lastTapMs, SystemClock.elapsedRealtime())) return false
        toast(context, R.string.pc_input_answer_here)
        return true
    }

    internal fun isPcTap(tapMs: Long, nowMs: Long): Boolean = tapMs != 0L && nowMs - tapMs < PC_TAP_MS

    private fun ownScreenInFront(): Boolean = synchronized(ownScreens) { ownScreens.isNotEmpty() }

    private fun sayOwnScreen(context: Context) {
        val now = SystemClock.elapsedRealtime()
        if (lastToastMs != 0L && now - lastToastMs < TOAST_EVERY_MS) return
        lastToastMs = now
        toast(context, R.string.pc_input_own_screen)
    }

    private fun toast(context: Context, text: Int) {
        val app = context.applicationContext
        Handler(Looper.getMainLooper()).post { Toast.makeText(app, text, Toast.LENGTH_LONG).show() }
    }

    /**
     * Knows NectarLink's screens in front. One that opens inside an app window on a PC (from
     * a link in another app there) closes again: its settings are for the phone's own screen.
     */
    object Screens : Application.ActivityLifecycleCallbacks {
        override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) = closeInAppWindow(activity)

        override fun onActivityResumed(activity: Activity) {
            closeInAppWindow(activity)
            if (displayOf(activity) == Display.DEFAULT_DISPLAY) synchronized(ownScreens) { ownScreens += activity }
        }

        override fun onActivityPaused(activity: Activity) {
            synchronized(ownScreens) { ownScreens -= activity }
        }

        override fun onActivityStarted(activity: Activity) = Unit

        override fun onActivityStopped(activity: Activity) = Unit

        override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) = Unit

        override fun onActivityDestroyed(activity: Activity) = Unit

        private fun closeInAppWindow(activity: Activity) {
            if (!activity.isFinishing && AppWindows.isWindowDisplay(displayOf(activity))) activity.finish()
        }

        @Suppress("DEPRECATION")
        private fun displayOf(activity: Activity): Int = activity.windowManager.defaultDisplay.displayId
    }
}
