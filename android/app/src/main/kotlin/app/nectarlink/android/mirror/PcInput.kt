// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.annotation.SuppressLint
import android.app.Activity
import android.app.Application
import android.app.KeyguardManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.Display
import android.widget.Toast
import androidx.core.content.ContextCompat
import app.nectarlink.android.R
import app.nectarlink.android.banking.AssistOnDemand
import app.nectarlink.android.elevated.Elevated
import app.nectarlink.core.DeviceInput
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
 * PC's own tap isn't taken for the owner's. The exception is a PC that shows it has USB
 * debugging access to this phone ([PcAdbAccess], #1699): it can do all of that anyway, and
 * a phone whose screen is broken has no other way in.
 */
@SuppressLint("StaticFieldLeak") // [phone] is the app's own context.
internal object PcInput {
    internal enum class Verdict { TAKE, NOT_SHARED, OWN_SCREEN }

    /** Keys that leave or don't touch what's on the screen, so they work on NectarLink's screens too. */
    private val LEAVING_KEYS = setOf("back", "home", "recents", "lock", "keyboard_on", "keyboard_off")

    /** Keys that open something to tap: not part of typing. */
    private val NOT_TYPING_KEYS = setOf("notifications", "recents")

    /** How long after a PC's tap an answer to one of the phone's questions counts as that tap. */
    internal const val PC_TAP_MS = 2_000L
    private const val TOAST_EVERY_MS = 5_000L
    /** A PC held back while it's being asked for its USB debugging access: how long before the phone says so. */
    private const val ASKING_MS = 2_000L

    /** The PC whose mouse is over the phone's screen, between pointer.enter and pointer.leave. */
    @Volatile private var pointerFrom: String? = null
    /** The last tap of a PC without USB debugging access, and that PC. */
    @Volatile private var lastTapMs = 0L
    @Volatile private var lastTapFrom: String? = null
    @Volatile private var lastToastMs = 0L
    @Volatile private var lastToast = 0

    /** The app's own context, for what a tap means while the phone is locked; set once the core runs. */
    @Volatile var phone: Context? = null

    /**
     * A device tapped here while the phone was locked. What it tapped opens only after the
     * unlock, so until 2 s after that an answer that opens a screen counts as its tap.
     */
    @Volatile private var tappedLocked = false
    private val unlocks by lazy {
        object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) = unlocked()
        }
    }

    /** The fingers PCs have down on the phone's screen, each with its PC. */
    private val fingersDown: MutableMap<UByte, String> = java.util.concurrent.ConcurrentHashMap()

    /** The PC whose mouse holds a button down here, and the one whose controller isn't at rest. */
    @Volatile private var mouseHeldBy: String? = null
    @Volatile private var padHeldBy: String? = null
    /** Their buttons that are down, to tell a press from a move. */
    @Volatile private var mouseButtons = 0
    @Volatile private var padButtons = 0

    /** The PC whose mouse, as a mouse in its mirror window (#1856), holds buttons down here, and which. */
    @Volatile private var mirrorMouseHeldBy: String? = null
    @Volatile private var mirrorMouseButtons = 0

    /** The device whose input was taken last: what Assist still has to play is its. */
    @Volatile private var playsFor: String? = null

    /** NectarLink's screens in front on the phone's own display. */
    private val ownScreens = java.util.Collections.newSetFromMap(java.util.WeakHashMap<Activity, Boolean>())

    /** Whether [pcId] may use its mouse and keyboard here now, going by "Ask before sharing my screen". */
    fun mayControl(context: Context, pcId: String): Boolean =
        mayControl(asks = MirrorAsk.asks(context, pcId), shared = MirrorService.sharesScreenWith(pcId))

    internal fun mayControl(asks: Boolean, shared: Boolean): Boolean = !asks || shared

    fun pointerEntered(context: Context, pcId: String) {
        pointerEntered(pcId)
        PcAdbAccess.refresh(context, pcId)
    }

    internal fun pointerEntered(pcId: String) {
        pointerFrom = pcId
    }

    /** This phone's screen is shared with [pcId] now: what it may reach is known before its first tap. */
    fun sharingStarted(context: Context, pcId: String) = PcAdbAccess.refresh(context, pcId)

    /** Whether [pcId] acts on the phone's screen now, with one of NectarLink's screens in front. */
    fun usesOwnScreen(pcId: String): Boolean =
        ownScreenInFront() && (pointerFrom == pcId || MirrorService.sharesScreenWith(pcId))

    /** Whether the mouse over the phone's screen is another PC's than [pcId]. */
    fun pointerFromAnother(pcId: String): Boolean = pointerFrom.let { it != null && it != pcId }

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
        liftFingers()
        SoftKeyboardHider.onSessionEnded(pcId)
        AssistOnDemand.pointer(context, pcId, false)
        stopPointer()
    }

    /** Lifts every finger PCs hold down here. A tap ends as its finger lifts, so it counts as one then. */
    fun liftFingers() {
        fingersDown.values.forEach(::tapped)
        fingersDown.clear()
        mirrorMouseHeldBy?.let(::tapped)
        mirrorMouseHeldBy = null
        mirrorMouseButtons = 0
        Elevated.liftFingers(null)
    }

    /** Takes the PC's pointer away, with any button it holds. */
    fun stopPointer() {
        mouseHeldBy?.let(::tapped)
        mouseHeldBy = null
        mouseButtons = 0
        Elevated.pointerStop()
    }

    /** Whether [input] from [pcId] goes to the phone's screen now; [typing]: "Typing from" that PC shows. */
    fun takes(context: Context, pcId: String, input: MirrorInputEvent, typing: Boolean): Boolean {
        val touch = input as? MirrorInputEvent.Touch
        val mouse = input as? MirrorInputEvent.Mouse
        val mouseHeld = mirrorMouseHeldBy == pcId
        val control = mayControl(context, pcId)
        val hasAdb = PcAdbAccess.holds(pcId)
        val verdict = verdict(
            input,
            shared = MirrorService.sharesScreenWith(pcId),
            pointer = control && pointerFrom == pcId,
            typing = control && typing,
            ownScreen = ownScreenInFront(),
            hasAdb = hasAdb,
            fingerDown = (touch != null && touch.pointer in fingersDown) || (mouse != null && mouseHeld),
        )
        if (touch?.action == TouchPhase.UP) {
            fingersDown -= touch.pointer
        } else if (touch?.action == TouchPhase.DOWN && verdict == Verdict.TAKE) {
            fingersDown[touch.pointer] = pcId
        }
        if (verdict == Verdict.TAKE) playsFor = pcId
        // A button of a controller acts as it's let go.
        val letGo = (isAtRest(input) && padHeldBy != null) || (mouse != null && mouseHeld && mouse.buttons.toInt() == 0)
        // Dragging with the same buttons, as a finger that moves.
        val drags = mouse != null && mouseHeld && mouse.buttons.toInt() == mirrorMouseButtons
        val pad = (input as? MirrorInputEvent.Gamepad)?.buttons?.toInt()
        val padMoves = pad != null && pad == padButtons && padHeldBy != null && !letGo
        if (pad != null) padButtons = pad
        if (input is MirrorInputEvent.Gamepad && verdict == Verdict.TAKE) padHeldBy = pcId.takeUnless { isAtRest(input) }
        if (mouse != null && verdict == Verdict.TAKE) {
            mirrorMouseButtons = mouse.buttons.toInt()
            mirrorMouseHeldBy = pcId.takeIf { mirrorMouseButtons != 0 }
        }
        when (verdict) {
            Verdict.TAKE -> if (presses(input) || letGo) {
                pressed(context, pcId, hasAdb, moving = touch?.action == TouchPhase.MOVE || drags, held = padMoves)
            }
            Verdict.OWN_SCREEN -> heldBack(context, pcId)
            Verdict.NOT_SHARED -> Unit
        }
        return verdict == Verdict.TAKE
    }

    /**
     * Whether Assist may play [input] now. It plays a tap once the finger lifts and types a
     * moment after the text came, and one of NectarLink's screens may have come up since.
     */
    fun mayPlay(input: MirrorInputEvent? = null): Boolean =
        !ownScreenInFront() || playsFor?.let(PcAdbAccess::holds) == true ||
            (input is MirrorInputEvent.Key && input.key in LEAVING_KEYS) || (input != null && isAtRest(input))

    /**
     * Whether [input] from another phone's touchpad page goes to this one now: as for a PC's
     * mouse, no click, key or text on NectarLink's own screens. The pointer moves there, a held
     * button is let go, and its Home key leaves them.
     */
    fun takesFromTouchpad(context: Context, input: DeviceInput): Boolean {
        val harmless = when (input) {
            is DeviceInput.Move, is DeviceInput.Scroll -> true
            is DeviceInput.Button -> input.action == "up"
            is DeviceInput.Key -> input.key == "win" && input.mods.isEmpty()
            is DeviceInput.Text -> false
        }
        if (harmless || !ownScreenInFront()) return true
        sayOwnScreen(context)
        return false
    }

    /** Whether [key] only leaves the screen in front. */
    fun leaves(key: MirrorInputEvent.Key): Boolean = key.key in LEAVING_KEYS

    /** Whether Assist may play a gesture now: [mayPlay], and a viewer's not on Android's [GuardedScreens]. */
    fun mayPlayGesture(): Boolean =
        mayPlay() && !(playsFor?.let(PhoneScreenShare::shownTo) == true && InputService.guardedInFront())

    /**
     * Whether [input] from [peerId], a phone or tablet that sees this phone's screen, goes to it
     * now: only where the question said it can use the screen, whatever came on since. As for a PC
     * without USB debugging access: never on NectarLink's own screens, and a question answered
     * right after its tap isn't answered. Nor on Android's [GuardedScreens].
     */
    fun takesFromViewer(context: Context, peerId: String, input: MirrorInputEvent): Boolean {
        val touch = input as? MirrorInputEvent.Touch
        val asked = verdict(
            input,
            shared = PhoneScreenShare.usedBy(peerId),
            pointer = false,
            typing = false,
            ownScreen = ownScreenInFront(),
            fingerDown = touch != null && touch.pointer in fingersDown,
        )
        val guarded = asked == Verdict.TAKE && GuardedScreens.matters(input) && InputService.guardedInFront()
        val verdict = if (guarded) Verdict.OWN_SCREEN else asked
        if (touch?.action == TouchPhase.UP) {
            fingersDown -= touch.pointer
        } else if (touch?.action == TouchPhase.DOWN && verdict == Verdict.TAKE) {
            fingersDown[touch.pointer] = peerId
        }
        if (verdict == Verdict.TAKE) {
            playsFor = peerId
            ViewerTouches.viewer()
            if (presses(input)) noteTap(peerId, goesOn = touch?.action == TouchPhase.MOVE)
        }
        if (verdict == Verdict.OWN_SCREEN) sayHere(context)
        return verdict == Verdict.TAKE
    }

    /** Nobody sees this phone's screen any more: no finger from there stays down. */
    fun viewerGone() {
        if (fingersDown.isNotEmpty()) liftFingers()
        Elevated.viewerGone()
    }

    /** Another phone clicked or typed here with its touchpad page. */
    fun tappedFromTouchpad(peerId: String) = noteTap(peerId)

    /**
     * [pcId] pressed something, or let it go, on this phone's desktop in its window. The desktop
     * shows the phone's notifications, NectarLink's questions among them: a yes there is that PC's.
     */
    fun tappedOnDesktop(pcId: String) = tapped(pcId)

    /**
     * The mouse [buttons] the pointer of [pcId] may press now: none on NectarLink's own screens,
     * unless that PC has USB debugging access to this phone. Letting a button go counts as a
     * press too, however long it was held: that's when Android clicks.
     */
    fun buttons(context: Context, pcId: String, buttons: Int): Int {
        val hasAdb = PcAdbAccess.holds(pcId)
        val refused = buttons != 0 && ownScreenInFront() && !hasAdb
        val taken = if (refused) 0 else buttons
        if (taken != 0 || mouseHeldBy != null) pressed(context, pcId, hasAdb, held = taken == mouseButtons)
        mouseButtons = taken
        mouseHeldBy = pcId.takeIf { taken != 0 }
        if (refused) heldBack(context, pcId)
        return taken
    }

    /**
     * [pcId] pressed something here. An answer right after it counts as that PC's ([answeredByPc]),
     * unless the PC [hasAdb]. That is asked again while the PC goes on, [moving] a finger aside.
     * [held]: only what it pressed before goes on.
     */
    private fun pressed(context: Context, pcId: String, hasAdb: Boolean, moving: Boolean = false, held: Boolean = false) {
        if (!hasAdb) noteTap(pcId, goesOn = moving || held)
        if (!moving) PcAdbAccess.refresh(context, pcId)
    }

    /** What [pcId] held down here is let go without it saying so. */
    private fun tapped(pcId: String) {
        if (!PcAdbAccess.holds(pcId)) noteTap(pcId)
    }

    /** [goesOn]: neither a press nor its end, and too often to ask Android each time whether it's locked. */
    private fun noteTap(pcId: String, goesOn: Boolean = false) {
        if (!goesOn) keepWhileLocked()
        lastTapMs = SystemClock.elapsedRealtime()
        lastTapFrom = pcId
        ViewerTouches.played()
    }

    /**
     * [pcId] pressed something on one of NectarLink's screens and may not. If it hasn't shown
     * whether it has USB debugging access, that is asked, and the phone says what's missing only
     * when it hasn't, or takes long to answer.
     */
    private fun heldBack(context: Context, pcId: String) {
        val sayWhy = { say(context, PcAdbAccess.missing(context, pcId).message) }
        PcAdbAccess.refresh(context, pcId, blocked = true, onRefused = sayWhy)
        if (!PcAdbAccess.justAsked(pcId, ASKING_MS)) sayWhy()
    }

    internal fun verdict(
        input: MirrorInputEvent,
        shared: Boolean,
        pointer: Boolean,
        typing: Boolean,
        ownScreen: Boolean,
        hasAdb: Boolean = false,
        fingerDown: Boolean = false,
    ): Verdict {
        // A finger that went down has to come up again, whatever changed meanwhile.
        if (input is MirrorInputEvent.Touch && input.action == TouchPhase.UP && fingerDown) return Verdict.TAKE
        // The same for a mouse's button.
        if (isIdle(input) && fingerDown) return Verdict.TAKE
        // A controller let go of: a stick held until now must not stay held.
        if (isAtRest(input)) return Verdict.TAKE
        // These say when typing starts and stops: "Typing from" shows or goes with them.
        if (input is MirrorInputEvent.Key && (input.key == "keyboard_on" || input.key == "keyboard_off")) return Verdict.TAKE
        if (input is MirrorInputEvent.Key && input.key == "lock") return Verdict.TAKE
        val allowed = shared || pointer || (typing && types(input))
        return when {
            !allowed -> Verdict.NOT_SHARED
            // A mouse that only moves presses nothing, there either.
            isIdle(input) -> Verdict.TAKE
            ownScreen && !hasAdb && !(input is MirrorInputEvent.Key && input.key in LEAVING_KEYS) -> Verdict.OWN_SCREEN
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

    /** A mouse with no button down and its wheel still. */
    private fun isIdle(input: MirrorInputEvent): Boolean =
        input is MirrorInputEvent.Mouse && input.buttons.toInt() == 0 && input.dx == 0f && input.dy == 0f

    /** Whether [input] can press a button on the phone. */
    internal fun presses(input: MirrorInputEvent): Boolean = when (input) {
        is MirrorInputEvent.Touch -> true
        is MirrorInputEvent.Key -> input.key == "enter" || input.key == "send"
        is MirrorInputEvent.Text -> input.text.any { it == '\n' || it == ' ' }
        is MirrorInputEvent.Gamepad -> !isAtRest(input)
        is MirrorInputEvent.Mouse -> input.buttons.toInt() != 0
        else -> false
    }

    /** Remembers that a device taps here while the phone is locked, until the unlock. */
    private fun keepWhileLocked() {
        val phone = phone ?: return
        if (tappedLocked || !locked(phone)) return
        tappedLocked = true
        ContextCompat.registerReceiver(phone, unlocks, IntentFilter(Intent.ACTION_USER_PRESENT), ContextCompat.RECEIVER_NOT_EXPORTED)
    }

    private fun locked(context: Context): Boolean =
        context.getSystemService(KeyguardManager::class.java)?.isKeyguardLocked == true

    /** The phone was unlocked: a tap from before that counts as one of now. */
    @Synchronized
    private fun unlocked() {
        if (!tappedLocked) return
        tappedLocked = false
        lastTapMs = SystemClock.elapsedRealtime()
        runCatching { phone?.unregisterReceiver(unlocks) }
    }

    /**
     * Whether the yes just given to one of the phone's questions may be a PC's own tap. It
     * then doesn't count, and the phone says to tap it here. For the answers themselves:
     * call it as the answer arrives. The tap of a PC with USB debugging access counts as
     * the owner's. An answer that opens a screen waited for the unlock, so a tap from before that
     * counts there. One that a button of a notification gives on the lock screen came at once.
     */
    fun answeredByPc(context: Context): Boolean {
        // Android may say only later that the phone was unlocked.
        if (tappedLocked && !locked(context)) unlocked()
        val waited = tappedLocked && context is Activity
        if (!waited && !isPcTap(lastTapMs, SystemClock.elapsedRealtime())) return false
        // It may have the access and only not have shown it yet: its next tap counts then.
        lastTapFrom?.let { PcAdbAccess.refresh(context, it, blocked = true) }
        toast(context, R.string.pc_input_answer_here)
        return true
    }

    internal fun isPcTap(tapMs: Long, nowMs: Long): Boolean = tapMs != 0L && nowMs - tapMs < PC_TAP_MS

    /** The PCs that act on the phone's screen now. */
    private fun controllingPcs(): Set<String> = setOfNotNull(pointerFrom, MirrorService.sharesScreenWith())

    private fun ownScreenInFront(): Boolean = synchronized(ownScreens) { ownScreens.isNotEmpty() }

    private fun sayOwnScreen(context: Context) = say(context, R.string.pc_input_own_screen)

    /** A viewer tried to tap or type where only someone here may. */
    fun sayHere(context: Context) = say(context, R.string.phone_screen_tap_here)

    private fun say(context: Context, text: Int) {
        val now = SystemClock.elapsedRealtime()
        if (text == lastToast && lastToastMs != 0L && now - lastToastMs < TOAST_EVERY_MS) return
        lastToastMs = now
        lastToast = text
        toast(context, text)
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
            if (displayOf(activity) != Display.DEFAULT_DISPLAY) return
            synchronized(ownScreens) { ownScreens += activity }
            // A finger that went down on another app doesn't come up on this screen.
            if (!mayPlay()) InputService.dropUnfinished()
            controllingPcs().forEach { PcAdbAccess.refresh(activity, it) }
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
