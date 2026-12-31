// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.content.BroadcastReceiver
import android.content.ClipData
import android.content.ClipboardManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Path
import android.graphics.PixelFormat
import android.graphics.Rect
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.PersistableBundle
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import android.view.Display
import android.view.Gravity
import android.view.View
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityWindowInfo
import androidx.core.content.ContextCompat
import app.nectarlink.android.NectarlinkApplication
import app.nectarlink.android.clipboard.PhoneClipboard
import app.nectarlink.android.core.PhoneDisplay
import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.TouchPhase
import kotlin.math.abs
import kotlin.math.hypot

/**
 * The PC's mouse and keyboard on this phone while its screen is mirrored
 * (Assist level, docs/protocol/mirror.md): an accessibility service, which
 * the user turns on once. Clicks become taps, holds long presses, drags
 * swipes (played when the button comes up: Android plays a gesture whole),
 * the wheel scrolls, and typing goes into the focused text field.
 */
class InputService : AccessibilityService() {
    private val main = Handler(Looper.getMainLooper())

    /** The finger's way so far, as fractions of the screen, and when it went down. */
    private val stroke = mutableListOf<Pair<Float, Float>>()
    private var downAt = 0L
    private var longPressFired = false

    private val longPressRunnable = Runnable {
        if (stroke.isEmpty() || longPressFired) return@Runnable
        val (w, h) = screen()
        val points = stroke.map { (px, py) -> clampScreenPoint(px, py, w, h) }
        if (isStationaryTapOrHold(points, w)) {
            longPressFired = true
            val start = points.first()
            gesture(Path().apply { moveTo(start.first, start.second) }, LONG_PRESS_DURATION_MS)
        }
    }

    // Wheel notches are gathered briefly into one swipe and queued while a gesture is in flight.
    private var scrollX = 0f
    private var scrollY = 0f
    private var scrollDx = 0f
    private var scrollDy = 0f
    private var gestureInFlight = false
    private val flushScroll = Runnable { flushScroll() }
    private val clearGestureInFlight = Runnable { onGestureFinished() }

    /** Drops what was typed into a password field once the screen goes off. */
    private var screenOff: BroadcastReceiver? = null

    /** Whether window changes are listened to now: only around a PC's input (#1420). */
    private val rest = AssistRest()
    private val restCheck = Runnable { restWhenIdle() }

    /** A PC types or taps through Assist: window changes matter again. */
    private fun wake() {
        if (!rest.used(SystemClock.uptimeMillis())) return
        listenToWindows(true)
        main.postDelayed(restCheck, AssistRest.AFTER_MS)
    }

    private fun restWhenIdle() {
        // What's in front matters for as long as another phone sees this screen.
        val left = rest.restIn(SystemClock.uptimeMillis(), secret.holding || ViewerTouches.viewed)
        if (left == null) listenToWindows(false) else main.postDelayed(restCheck, left)
    }

    /**
     * Asks Android for window changes, or for nothing. Only what's asked for changes: the
     * service stays on in Android's settings, so resting never costs the user the permission.
     */
    private fun listenToWindows(on: Boolean) {
        runCatching {
            val info = serviceInfo ?: return
            info.eventTypes = if (on) AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED else 0
            serviceInfo = info
        }.onFailure { Log.w(TAG, "couldn't change what Assist listens to", it) }
    }

    override fun onServiceConnected() {
        instance = this
        listenToWindows(rest.awake)
        // Connected again before it rested: the check stopped with the last connection.
        main.removeCallbacks(restCheck)
        if (rest.awake) main.postDelayed(restCheck, AssistRest.AFTER_MS)
        restoreSoftKeyboard()
        if (ViewerTouches.viewed) feel(true)
        listenForScreenOff()
        SoftKeyboardHider.onServiceConnected()
        (application as NectarlinkApplication).core.refreshNotificationAccess()
    }

    override fun onUnbind(intent: android.content.Intent?): Boolean {
        main.removeCallbacksAndMessages(null)
        gestureInFlight = false
        stopListeningForScreenOff()
        forgetFields()
        feel(false)
        restoreSoftKeyboard()
        if (instance === this) instance = null
        SoftKeyboardHider.onServiceDisconnected()
        (application as NectarlinkApplication).core.refreshNotificationAccess()
        return super.onUnbind(intent)
    }

    override fun onDestroy() {
        main.removeCallbacksAndMessages(null)
        gestureInFlight = false
        stopListeningForScreenOff()
        forgetFields()
        feel(false)
        restoreSoftKeyboard()
        if (instance === this) {
            instance = null
            SoftKeyboardHider.onServiceDisconnected()
        }
        super.onDestroy()
    }

    private fun listenForScreenOff() {
        if (screenOff != null) return
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                if (intent.action == Intent.ACTION_SCREEN_OFF) {
                    forgetFields()
                    SoftKeyboardHider.onReset()
                }
            }
        }
        runCatching {
            ContextCompat.registerReceiver(this, receiver, IntentFilter(Intent.ACTION_SCREEN_OFF), ContextCompat.RECEIVER_NOT_EXPORTED)
        }.onSuccess { screenOff = receiver }.onFailure { Log.w(TAG, "screen off receiver failed", it) }
    }

    private fun stopListeningForScreenOff() {
        val receiver = screenOff ?: return
        screenOff = null
        runCatching { unregisterReceiver(receiver) }
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        if (event?.eventType != AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED) return
        lookAgainAt = 0L
        notePage(event.packageName?.toString(), event.className?.toString())
        if (!secret.holding) return
        // Another window or screen came up: a password field it left keeps
        // nothing (the keyboard coming up keeps the focus where it was).
        val focus = runCatching { findFocus(AccessibilityNodeInfo.FOCUS_INPUT) }.getOrNull()
        if (focus == null || !secret.isFor(focus)) forgetSecret()
    }

    /** The app in front and its screen's class, as the last window change said. */
    @Volatile private var page: Pair<String?, String?> = null to null

    private fun notePage(pkg: String?, name: String?) {
        // A dialog or a list of the same app isn't another screen.
        val part = name == null || name.startsWith("android.")
        if (!(part && pkg == page.first)) page = pkg to name
    }

    /** Whether one of Android's [GuardedScreens] is on the phone's screen now, asked of the windows themselves. */
    private fun guardedNow(): Boolean {
        val apps = runCatching { windows }.getOrNull().orEmpty()
            .filter { it.type == AccessibilityWindowInfo.TYPE_APPLICATION }
            .mapNotNull { it.root?.packageName?.toString() }
        val (pkg, name) = page
        return (apps + listOfNotNull(rootInActiveWindow?.packageName?.toString(), pkg.takeIf { apps.isEmpty() }))
            .any { app -> GuardedScreens.guards(app, if (app == pkg) name else null) }
    }

    /** A window of one pixel that nobody sees, told of touches anywhere, never where. */
    private var feeler: View? = null

    /** Feels touches on the phone while another phone sees its screen ([ViewerTouches.felt]). Main thread only. */
    private fun feel(on: Boolean) {
        val windows = getSystemService(WindowManager::class.java) ?: return
        if (!on) {
            feeler?.let { view -> runCatching { windows.removeViewImmediate(view) } }
            feeler = null
            return
        }
        // The app in front is known from here on.
        wake()
        if (feeler != null) return
        val view = View(this).apply { setOnTouchListener(TouchFeeler) }
        val params = WindowManager.LayoutParams(
            1,
            1,
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            TouchFeeler.FLAGS,
            PixelFormat.TRANSLUCENT,
        ).apply { gravity = Gravity.TOP or Gravity.START }
        runCatching { windows.addView(view, params) }
            .onSuccess { feeler = view }
            .onFailure { Log.w(TAG, "can't feel touches", it) }
    }

    /**
     * Android asks to stop spoken feedback, which this service gives none of.
     * Any app can ask (`AccessibilityManager.interrupt()`), so it isn't the PC's
     * typing ending: the keyboard stays hidden until typing ends, the idle
     * timeout passes, or this service stops (#892). Bringing it back here
     * would show it again mid-typing whenever something asks.
     */
    override fun onInterrupt() {}

    /** Applies [hidden] to Android's soft keyboard controller (main thread only). */
    private fun setSoftKeyboardHidden(hidden: Boolean) {
        if (hidden) {
            if (keyboardHidden) return
            val ok = runCatching {
                softKeyboardController.setShowMode(SHOW_MODE_HIDDEN)
            }.onFailure {
                Log.w(TAG, "couldn't hide the soft keyboard", it)
            }.getOrDefault(false)
            if (ok) keyboardHidden = true
        } else {
            restoreSoftKeyboard()
        }
    }

    /** Restores `SHOW_MODE_AUTO` if this service hid the soft keyboard (main thread only). */
    private fun restoreSoftKeyboard() {
        if (!keyboardHidden || (instance != null && instance !== this)) return
        val restored = runCatching {
            softKeyboardController.setShowMode(SHOW_MODE_AUTO)
        }.onFailure {
            Log.w(TAG, "couldn't restore the soft keyboard", it)
        }.getOrDefault(false)
        if (restored) keyboardHidden = false
    }

    private fun handle(input: MirrorInputEvent) {
        if (!PcInput.mayPlay(input)) return dropStroke()
        wake()
        when (input) {
            is MirrorInputEvent.Touch -> {
                // A tap may give a box the focus.
                lookAgainAt = 0L
                touch(input.action, input.x, input.y)
            }
            is MirrorInputEvent.Scroll -> scroll(input.x, input.y, input.dx, input.dy)
            is MirrorInputEvent.Key -> key(input.key)
            is MirrorInputEvent.Text -> type(input.text)
            // Assist plays a finger's gestures only; a PC sends a mouse where Elevated takes it.
            is MirrorInputEvent.Mouse -> Unit
            is MirrorInputEvent.Gamepad -> {
                app.nectarlink.android.elevated.Elevated.sendGamepad(
                    input.buttons.toInt(),
                    input.lx.toInt(),
                    input.ly.toInt(),
                    input.rx.toInt(),
                    input.ry.toInt(),
                    input.lt.toInt(),
                    input.rt.toInt(),
                )
            }
        }
    }

    // ---- Touch ----

    /** Forgets the finger that's down, its long press and what the wheel gathered: none of it is played. */
    private fun dropStroke() {
        main.removeCallbacks(longPressRunnable)
        main.removeCallbacks(flushScroll)
        stroke.clear()
        longPressFired = false
        scrollDx = 0f
        scrollDy = 0f
    }

    private fun touch(action: TouchPhase, x: Float, y: Float) {
        when (action) {
            TouchPhase.DOWN -> {
                // A tap can move the cursor or the focus.
                forgetFields()
                main.removeCallbacks(longPressRunnable)
                stroke.clear()
                stroke.add(x to y)
                downAt = SystemClock.uptimeMillis()
                longPressFired = false
                main.postDelayed(longPressRunnable, LONG_PRESS_MS)
            }
            TouchPhase.MOVE -> if (stroke.isNotEmpty()) {
                stroke.add(x to y)
                if (!longPressFired) {
                    val (w, h) = screen()
                    val start = stroke.first().let { clampScreenPoint(it.first, it.second, w, h) }
                    val cur = clampScreenPoint(x, y, w, h)
                    if (hypot(cur.first - start.first, cur.second - start.second) >= TAP_SLOP_FRACTION * w) {
                        main.removeCallbacks(longPressRunnable)
                    }
                }
            }
            TouchPhase.UP -> {
                main.removeCallbacks(longPressRunnable)
                if (stroke.isEmpty()) return
                stroke.add(x to y)
                val held = SystemClock.uptimeMillis() - downAt
                val (w, h) = screen()
                val points = stroke.map { (px, py) -> clampScreenPoint(px, py, w, h) }
                stroke.clear()
                val wasLongPressFired = longPressFired
                longPressFired = false
                val start = points.first()
                if (isStationaryTapOrHold(points, w)) {
                    if (wasLongPressFired) return
                    val path = Path().apply { moveTo(start.first, start.second) }
                    val duration = if (held >= LONG_PRESS_MS) LONG_PRESS_DURATION_MS else TAP_MS
                    gesture(path, duration)
                } else {
                    val filtered = filterDragPoints(points)
                    val path = Path().apply {
                        moveTo(filtered.first().first, filtered.first().second)
                        filtered.drop(1).forEach { (px, py) -> lineTo(px, py) }
                    }
                    gesture(path, swipeDurationMs(held))
                }
            }
        }
    }

    private fun scroll(x: Float, y: Float, dx: Float, dy: Float) {
        scrollX = x
        scrollY = y
        scrollDx += dx
        scrollDy += dy
        main.removeCallbacks(flushScroll)
        if (!gestureInFlight) {
            main.postDelayed(flushScroll, SCROLL_GATHER_MS)
        }
    }

    private fun flushScroll() {
        main.removeCallbacks(flushScroll)
        if (gestureInFlight) return
        val (w, h) = screen()
        if (w < 2f || h < 2f) {
            scrollDx = 0f
            scrollDy = 0f
            return
        }
        val (rawX, rawY) = clampScreenPoint(scrollX, scrollY, w, h)
        val x = rawX.coerceIn(1f, (w - 1f).coerceAtLeast(1f))
        val y = rawY.coerceIn(1f, (h - 1f).coerceAtLeast(1f))
        // Wheel down shows what's below: the finger moves up.
        val dx = clampScrollDelta(x, -scrollDx * SCROLL_STEP_FRACTION * w, w)
        val dy = clampScrollDelta(y, -scrollDy * SCROLL_STEP_FRACTION * h, h)
        scrollDx = 0f
        scrollDy = 0f
        if (abs(dx) < 1f && abs(dy) < 1f) return
        gesture(Path().apply { moveTo(x, y); lineTo(x + dx, y + dy) }, SCROLL_MS)
    }

    private fun gesture(path: Path, durationMs: Long) {
        if (!PcInput.mayPlayGesture()) return
        ViewerTouches.played()
        val clampedDuration = durationMs.coerceAtLeast(1L)
        val description = GestureDescription.Builder()
            .addStroke(GestureDescription.StrokeDescription(path, 0, clampedDuration))
            .build()
        gestureInFlight = true
        main.removeCallbacks(clearGestureInFlight)
        main.postDelayed(clearGestureInFlight, maxOf(GESTURE_TIMEOUT_MS, clampedDuration + 150L))
        val dispatched = dispatchGesture(
            description,
            object : GestureResultCallback() {
                override fun onCompleted(gestureDescription: GestureDescription?) {
                    onGestureFinished()
                }

                override fun onCancelled(gestureDescription: GestureDescription?) {
                    onGestureFinished()
                }
            },
            main,
        )
        if (!dispatched) {
            Log.i(TAG, "a gesture wasn't played")
            onGestureFinished()
        }
    }

    private fun onGestureFinished() {
        main.removeCallbacks(clearGestureInFlight)
        gestureInFlight = false
        if (scrollDx != 0f || scrollDy != 0f) {
            flushScroll()
        }
    }

    /** The screen's size in pixels, as it's turned now. */
    private fun screen(): Pair<Float, Float> =
        PhoneDisplay.size(this).let { (w, h) -> w.toFloat() to h.toFloat() }

    // ---- Keys and text ----

    private fun key(key: String) {
        // Anything but moving and deleting in the field (Tab, Enter, Back...)
        // can change the focus or the field's text, so the next edit reads it.
        if (key !in FIELD_KEYS && key != "select_all") forgetFields()
        when (key) {
            "back" -> performGlobalAction(GLOBAL_ACTION_BACK)
            "home" -> performGlobalAction(GLOBAL_ACTION_HOME)
            "recents" -> performGlobalAction(GLOBAL_ACTION_RECENTS)
            "notifications" -> performGlobalAction(GLOBAL_ACTION_NOTIFICATIONS)
            "lock" -> if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                performGlobalAction(GLOBAL_ACTION_LOCK_SCREEN)
            }
            "enter" -> focused()?.let { node ->
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    node.performAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_IME_ENTER.id)
                }
            }
            "backspace" -> edit { text, start, end ->
                if (start != end) Edit(text.removeRange(start, end), start)
                else if (start > 0) {
                    val prev = text.offsetByCodePoints(start, -1)
                    Edit(text.removeRange(prev, start), prev)
                } else null
            }
            "delete" -> edit { text, start, end ->
                if (start != end) Edit(text.removeRange(start, end), start)
                else if (end < text.length) {
                    val next = text.offsetByCodePoints(end, 1)
                    Edit(text.removeRange(end, next), start)
                } else null
            }
            "left" -> edit { text, start, _ -> Edit(text, if (start > 0) text.offsetByCodePoints(start, -1) else 0) }
            "right" -> edit { text, _, end -> Edit(text, if (end < text.length) text.offsetByCodePoints(end, 1) else text.length) }
            "up" -> edit { text, start, _ ->
                val prevNewline = text.lastIndexOf('\n', (start - 1).coerceAtLeast(0))
                Edit(text, if (prevNewline >= 0) prevNewline else 0)
            }
            "down" -> edit { text, _, end ->
                val nextNewline = text.indexOf('\n', end)
                Edit(text, if (nextNewline >= 0) (nextNewline + 1).coerceAtMost(text.length) else text.length)
            }
            "tab" -> focused()?.focusSearch(android.view.View.FOCUS_FORWARD)?.performAction(AccessibilityNodeInfo.ACTION_FOCUS)
            "copy" -> focused()?.performAction(AccessibilityNodeInfo.ACTION_COPY)
            "cut" -> focused()?.performAction(AccessibilityNodeInfo.ACTION_CUT)
            "select_all" -> {
                typing.clear()
                val node = focused()?.takeIf { isNodeEditable(it) }
                if (node == null) {
                    forgetSecret()
                    return
                }
                runCatching { node.refresh() }
                val shown = node.fieldText().length
                // A password field may show no length: select what Assist typed there.
                val known = if (node.isPassword) secret.selectAll(node, SystemClock.uptimeMillis()) else null
                if (known == null) {
                    forgetSecret()
                } else {
                    main.removeCallbacks(secretIdle)
                    main.postDelayed(secretIdle, SecretField.IDLE_MS)
                }
                val length = known ?: shown
                node.performAction(
                    AccessibilityNodeInfo.ACTION_SET_SELECTION,
                    android.os.Bundle().apply {
                        putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, 0)
                        putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, length)
                    },
                )
            }
        }
    }

    private fun type(typed: String) = edit { text, start, end -> Edit(text.replaceRange(start, end, typed), start + typed.length) }

    private data class Edit(val text: String, val cursor: Int)

    /**
     * Types [typed] into the focused field. Where no field takes it, [otherwise] hands it to the
     * helper to paste; where the phone refuses the helper's input too (Xiaomi without USB
     * debugging (Security settings)), Assist pastes it into the field itself (#1509).
     */
    private fun typeOrPaste(typed: String, otherwise: (String) -> Boolean) {
        if (!PcInput.mayPlay()) return
        wake()
        PcTyping.writeOr({ type(typed) }) {
            Log.i(TAG, "no field took the text; handing it on")
            if (otherwise(typed)) {
                typing.clear()
            } else {
                focused()?.takeIf { isNodeEditable(it) && !it.isPassword }?.let { pasteWithAssist(it, typed) }
            }
        }
    }

    /** Puts [text] on the clipboard (marked as the phone's own copy) and pastes it into [node]. */
    private fun pasteWithAssist(node: AccessibilityNodeInfo, text: String) {
        if (text.isEmpty() || !setTypingClipboard(text)) return
        val pasted = runCatching { node.performAction(AccessibilityNodeInfo.ACTION_PASTE) }.getOrDefault(false)
        typing.clear()
        Log.i(TAG, "Assist paste ${if (pasted) "taken" else "refused"}")
    }

    private fun setTypingClipboard(text: String): Boolean = runCatching {
        val manager = getSystemService(ClipboardManager::class.java) ?: return false
        // Not sent back to the PC it came from.
        PhoneClipboard.recordLocalCopy(text, null)
        val clip = ClipData.newPlainText("Nectarlink", text)
        clip.description.extras = PersistableBundle().apply {
            putBoolean("com.android.systemui.SUPPRESS_CLIPBOARD_OVERLAY", true)
            putBoolean("android.content.extra.IS_REMOTE_DEVICE", true)
        }
        manager.setPrimaryClip(clip)
        true
    }.getOrDefault(false)

    /** What was just typed, while the field may still show its old text (main thread only). */
    private val typing = TypingCache()

    /** What was typed into a password field, which never shows it (main thread only). */
    private val secret = SecretField()

    /** Forgets what Assist typed: the next edit reads the field again. */
    private fun forgetFields() {
        typing.clear()
        forgetSecret()
    }

    private fun forgetSecret() {
        main.removeCallbacks(secretIdle)
        secret.clear()
    }

    /** Drops a password typed from the PC once nothing was typed for a while. */
    private val secretIdle = Runnable { secret.expire(SystemClock.uptimeMillis()) }

    /**
     * Changes the focused text field: its text and selection in, the new text and cursor out.
     * False when there's no field Assist can see, or the field didn't take the new text.
     */
    private fun edit(change: (String, Int, Int) -> Edit?): Boolean {
        val node = focused()?.takeIf { isNodeEditable(it) }
        if (node == null) {
            // No field to type into: a password field left behind keeps nothing.
            forgetSecret()
            return false
        }
        runCatching { node.refresh() }
        val rawText = node.fieldText()
        if (node.isPassword) return editSecret(node, rawText.length, change)
        return editPlain(node, rawText, change)
    }

    /**
     * Types [typed] into the focused editable field on [display] (an app window's
     * own display, API 30+). Never touches the default display or its clipboard (#1586).
     */
    private fun typeOn(display: Int, typed: String): DisplayTypeResult {
        wake()
        return editOn(display) { text, start, end -> Edit(text.replaceRange(start, end, typed), start + typed.length) }
    }

    private fun editOn(display: Int, change: (String, Int, Int) -> Edit?): DisplayTypeResult {
        if (display <= Display.DEFAULT_DISPLAY || Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
            return DisplayTypeResult.NO_FIELD
        }
        val node = focusedOn(display)?.takeIf { isNodeEditable(it) }
        if (node == null) {
            forgetFields()
            return DisplayTypeResult.NO_FIELD
        }
        runCatching { node.refresh() }
        val rawText = node.fieldText()
        if (node.isPassword) {
            return if (editSecretOnDisplay(node, rawText.length, change)) {
                DisplayTypeResult.WRITTEN
            } else {
                DisplayTypeResult.REFUSED
            }
        }
        return if (editPlain(node, rawText, change)) {
            DisplayTypeResult.WRITTEN
        } else {
            DisplayTypeResult.REFUSED
        }
    }

    private fun editPlain(node: AccessibilityNodeInfo, rawText: String, change: (String, Int, Int) -> Edit?): Boolean {
        // Focus left the password field.
        forgetSecret()
        val now = SystemClock.uptimeMillis()
        val lagging = typing.lagging(node, rawText, now)
        val usePending = lagging != null
        val text = lagging?.text ?: rawText
        val cachedCursor = lagging?.cursor ?: typing.cursorFor(node, rawText)
        val start = if (usePending || (cachedCursor != null && node.textSelectionStart <= 0)) {
            (cachedCursor ?: text.length).coerceIn(0, text.length)
        } else {
            node.textSelectionStart.takeIf { it in 0..text.length } ?: text.length
        }
        val end = if (usePending || (cachedCursor != null && node.textSelectionEnd <= 0)) {
            start
        } else {
            node.textSelectionEnd.takeIf { it in start..text.length } ?: start
        }
        val result = change(text, start, end) ?: return true
        if (!write(node, result, setText = result.text != text || usePending)) {
            typing.clear()
            return false
        }
        typing.remember(node, text, result.text, result.cursor, now)
        return true
    }

    /**
     * [edit] for a password field: its text is dots or nothing, so the edit
     * runs on what Assist typed there itself ([SecretField]). Never writes the
     * field's shown text back, and logs nothing of what's typed.
     */
    private fun editSecret(node: AccessibilityNodeInfo, shown: Int, change: (String, Int, Int) -> Edit?): Boolean {
        typing.clear()
        val decided = secret.edit(node, shown, node.textSelectionStart, node.textSelectionEnd, SystemClock.uptimeMillis()) { text, start, end ->
            change(text, start, end)?.let { SecretField.Typed(it.text, it.cursor) }
        }
        when (decided) {
            is SecretField.Edit.Write -> write(node, Edit(decided.typed.text, decided.typed.cursor), decided.setText)
            SecretField.Edit.Unchanged -> {}
            SecretField.Edit.Skipped -> Log.i(TAG, "password field changed outside typing; key skipped")
        }
        main.removeCallbacks(secretIdle)
        if (secret.holding) main.postDelayed(secretIdle, SecretField.IDLE_MS)
        // [SecretField] already counts the edit as made: nothing else types it again.
        return true
    }

    /**
     * [editSecret] for an app window's display: returns false when the edit was
     * skipped or ACTION_SET_TEXT failed so the caller can fall back to the helper.
     */
    private fun editSecretOnDisplay(
        node: AccessibilityNodeInfo,
        shown: Int,
        change: (String, Int, Int) -> Edit?,
    ): Boolean {
        typing.clear()
        val decided = secret.edit(node, shown, node.textSelectionStart, node.textSelectionEnd, SystemClock.uptimeMillis()) { text, start, end ->
            change(text, start, end)?.let { SecretField.Typed(it.text, it.cursor) }
        }
        val ok = when (decided) {
            is SecretField.Edit.Write -> {
                val wrote = write(node, Edit(decided.typed.text, decided.typed.cursor), decided.setText)
                if (!wrote) forgetSecret()
                wrote
            }
            SecretField.Edit.Unchanged -> true
            SecretField.Edit.Skipped -> {
                Log.i(TAG, "password field changed outside typing; handing text on")
                false
            }
        }
        main.removeCallbacks(secretIdle)
        if (secret.holding) main.postDelayed(secretIdle, SecretField.IDLE_MS)
        return ok
    }

    /** Puts [result] in [node]: its text when [setText], then the cursor. False if the text didn't go in. */
    private fun write(node: AccessibilityNodeInfo, result: Edit, setText: Boolean): Boolean {
        if (setText) {
            val took = runCatching {
                node.performAction(
                    AccessibilityNodeInfo.ACTION_SET_TEXT,
                    Bundle().apply { putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, result.text) },
                )
            }.getOrDefault(false)
            if (!took) return false
        }
        runCatching {
            node.performAction(
                AccessibilityNodeInfo.ACTION_SET_SELECTION,
                Bundle().apply {
                    putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, result.cursor)
                    putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, result.cursor)
                },
            )
        }
        return true
    }

    private fun isNodeEditable(node: AccessibilityNodeInfo): Boolean =
        node.isEditable ||
            node.className == "android.widget.EditText" ||
            node.actionList.any { it.id == AccessibilityNodeInfo.ACTION_SET_TEXT }

    /**
     * Presses the Send button by the focused box on [display] (an app window's
     * own display), or on the phone's screen when it's null. Logs what it
     * found, never what's typed, so a report can say where it stopped (#220).
     */
    private fun pressAction(display: Int?): Boolean {
        wake()
        // A sent box is emptied by its app: the next letter starts afresh.
        forgetFields()
        val field = (if (display == null) focused() else focusedOn(display))
        if (field == null) {
            Log.i(TAG, "send: no text box on display ${display ?: 0}")
            return false
        }
        // Chat boxes take the keyboard's action and do nothing with it, and
        // they don't all say they're multi-line (Messenger's, Telegram's and
        // WhatsApp's don't), so press a Send button by the box when there is
        // one. Without one, a multi-line box gets a plain Enter for its new
        // line, and any other box the keyboard's action.
        val pressed = SendButton.press(field, field.window?.root ?: rootInActiveWindow)
        Log.i(TAG, "send: display ${display ?: 0}, multi-line ${field.isMultiLine}, Send button pressed $pressed")
        if (pressed) return true
        if (field.isMultiLine || Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return false
        return field.performAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_IME_ENTER.id)
    }

    /**
     * Whether the focused box on [display] (the phone's screen when it's null) still holds
     * text, with a Send button beside it. Looks only, and keeps nothing.
     */
    private fun textBySend(display: Int?): Boolean {
        val field = (if (display == null) focused() else focusedOn(display)) ?: return false
        if (!isNodeEditable(field) || field.fieldText().isBlank()) return false
        return SendButton.find(field, field.window?.root ?: rootInActiveWindow) != null
    }

    /** The windows on [display] (the phone's screen when it's null) that have the point ([x], [y]) in them. */
    private fun rootsAt(display: Int?, x: Int, y: Int): List<AccessibilityNodeInfo> {
        val shown = when {
            display == null -> windows
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.R -> windowsOnAllDisplays.get(display)
            else -> null
        }
        return shown.orEmpty().mapNotNull { it.root }.filter { contains(it, x, y) }
    }

    /** The text box with focus on [display], from that display's own windows. */
    private fun focusedOn(display: Int): AccessibilityNodeInfo? {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return null
        val roots = runCatching { windowsOnAllDisplays.get(display) }.getOrNull().orEmpty().mapNotNull { it.root }
        for (root in roots) {
            root.findFocus(AccessibilityNodeInfo.FOCUS_INPUT)?.takeIf { isNodeEditable(it) }?.let { return it }
        }
        return findEditable(roots, focusedOnly = true)
    }

    private fun focused(): AccessibilityNodeInfo? {
        findFocus(AccessibilityNodeInfo.FOCUS_INPUT)?.takeIf { isNodeEditable(it) }?.let { return it }
        findFocus(AccessibilityNodeInfo.FOCUS_ACCESSIBILITY)?.takeIf { isNodeEditable(it) }?.let { return it }
        // Found nothing a moment ago: with letters coming in, not again for each of them.
        val now = SystemClock.uptimeMillis()
        if (now >= lookAgainAt) {
            val roots = buildList {
                rootInActiveWindow?.let { add(it) }
                runCatching { windows }.getOrNull()?.forEach { w -> w.root?.let { add(it) } }
            }
            findEditable(roots, focusedOnly = false)?.let { return it }
            lookAgainAt = SystemClock.uptimeMillis() + FieldSearch.LOOK_AGAIN_MS
        }
        return findFocus(AccessibilityNodeInfo.FOCUS_INPUT)
    }

    /** When [focused] may go through the windows again after finding no text box (main thread only). */
    private var lookAgainAt = 0L

    private fun findEditable(roots: List<AccessibilityNodeInfo>, focusedOnly: Boolean): AccessibilityNodeInfo? =
        FieldSearch.find(
            roots,
            focusedOnly,
            children = { it.childCount },
            child = { node, i -> node.getChild(i) },
            editable = ::isNodeEditable,
            focused = { it.isFocused },
        )

    /** Why [typeOnOr] did or did not write into an app window's focused field (#1586). */
    internal enum class DisplayTypeResult {
        WRITTEN,
        NO_FIELD,
        REFUSED,
        UNAVAILABLE,
    }

    companion object {
        private const val TAG = "InputService"
        internal const val TAP_MS = 40L
        internal const val LONG_PRESS_MS = 520L
        internal const val LONG_PRESS_DURATION_MS = 550L
        internal const val SWIPE_MIN_MS = 80L
        internal const val SWIPE_MAX_MS = 600L
        internal const val GESTURE_TIMEOUT_MS = 700L
        internal const val TAP_SLOP_FRACTION = 0.015f
        internal const val DRAG_MIN_STEP_PX = 1.5f
        internal const val SCROLL_STEP_FRACTION = 0.12f
        internal const val SCROLL_MS = 75L
        internal const val SCROLL_GATHER_MS = 24L

        /** How long an app has to send on its own Enter before [afterEnter] looks. */
        private const val AFTER_ENTER_MS = 600L

        /** Keys that only move or delete in the focused field, which the typing cache follows. */
        private val FIELD_KEYS = setOf("backspace", "delete", "left", "right", "up", "down", "copy")

        @Volatile private var instance: InputService? = null

        // A failed restore at unbind belongs to the next connection, even
        // if Android creates a new service object (main thread only).
        private var keyboardHidden = false

        /** What Assist sees at a point of [display], for [WheelOverSlider]: nothing while it's off. On any thread. */
        internal fun rootsAt(display: Int?, x: Int, y: Int): List<AccessibilityNodeInfo> =
            instance?.rootsAt(display, x, y).orEmpty()

        internal fun contains(node: AccessibilityNodeInfo, x: Int, y: Int): Boolean =
            Rect().also(node::getBoundsInScreen).contains(x, y)

        /** Whether [node] is a bar whose value a finger sets: Android's own, or one that says it can be set. */
        internal fun isSlider(node: AccessibilityNodeInfo): Boolean =
            node.className == "android.widget.SeekBar" || node.className == "android.widget.RatingBar" ||
                node.actionList.any { it.id == AccessibilityNodeInfo.AccessibilityAction.ACTION_SET_PROGRESS.id }

        /** Whether the user turned it on (and Android has it running). */
        val running: Boolean get() = instance != null

        /** What Assist still has to do on the main thread, and what waits behind it. */
        private val order = EditOrder { step -> Handler(Looper.getMainLooper()).post(step) }

        /**
         * Runs [step], input for the helper, at once, or behind what Assist still has to
         * write, so a plain letter or a tap never overtakes an accented one (#1645).
         */
        fun behindEdits(step: () -> Unit) = order.behind(step)

        /** Queue Send behind typed text. Keep a plain Enter in the same queue slot. */
        fun pressSend(display: Int?, otherwise: () -> Boolean): Boolean {
            val service = instance ?: return false
            return order.queue {
                if (display == null && !PcInput.mayPlay()) return@queue
                if (!service.pressAction(display) && !otherwise()) {
                    service.handle(MirrorInputEvent.Key("enter"))
                }
            }
        }

        /**
         * Looks a moment after an Enter from a PC whether its text still stands by a Send
         * button on [display], and then runs [found] (on the main thread). An app whose own
         * Enter sends has emptied its box by then. The Enter itself doesn't wait for this.
         */
        fun afterEnter(display: Int?, found: () -> Unit) {
            val service = instance ?: return
            Handler(Looper.getMainLooper()).postDelayed(
                { if (instance === service && runCatching { service.textBySend(display) }.getOrDefault(false)) found() },
                AFTER_ENTER_MS,
            )
        }

        /** Whether one of Android's [GuardedScreens] is in front, as far as Assist sees. */
        fun guardedInFront(): Boolean = instance?.guardedNow() == true

        /** A view of this phone's screen began or ended. */
        fun feelTouches() {
            val service = instance ?: return
            service.main.post { service.feel(ViewerTouches.viewed) }
        }

        /** One of NectarLink's screens came to the front: a gesture begun before isn't finished on it. */
        fun dropUnfinished() {
            val service = instance ?: return
            service.main.post { service.dropStroke() }
        }

        fun handle(input: MirrorInputEvent) {
            val service = instance ?: return
            order.queue { service.handle(input) }
        }

        /**
         * Types [text] into the focused field, or runs [otherwise] (on the main thread) when
         * there's no field Assist can see or it didn't take the text: some apps' text boxes
         * don't show to accessibility services, or don't take text from them (#1249). Queued
         * behind earlier input. Logs nothing of what's typed.
         */
        fun typeOr(text: String, otherwise: (String) -> Boolean) {
            val service = instance ?: run {
                otherwise(text)
                return
            }
            order.queue { service.typeOrPaste(text, otherwise) }
        }

        /**
         * Types [text] into the focused editable field on an app window's [display]
         * (never display 0 / the phone's own screen), or runs [otherwise] with the
         * reason when Assist isn't running, sees no editable field on [display], or
         * the field didn't take the text (#1586). Queued behind earlier Assist input,
         * mirroring [typeOr]. Logs nothing of [text].
         */
        internal fun typeOnOr(display: Int, text: String, otherwise: (DisplayTypeResult) -> Unit) {
            if (display <= Display.DEFAULT_DISPLAY || Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
                otherwise(DisplayTypeResult.NO_FIELD)
                return
            }
            val service = instance ?: run {
                otherwise(DisplayTypeResult.UNAVAILABLE)
                return
            }
            val posted = order.queue {
                val result = if (instance === service) {
                    service.typeOn(display, text)
                } else {
                    DisplayTypeResult.UNAVAILABLE
                }
                if (result != DisplayTypeResult.WRITTEN) {
                    Log.i(TAG, "no field on display $display took the text ($result); handing it on")
                    otherwise(result)
                }
            }
            if (!posted) otherwise(DisplayTypeResult.UNAVAILABLE)
        }

        /**
         * Another path (the Elevated helper) typed, pressed a key or tapped,
         * so the field may have changed under Assist's typing cache: the next
         * edit here reads the field afresh. Queued behind earlier input.
         */
        fun forgetTyping() {
            val service = instance ?: return
            order.note { service.forgetFields() }
        }

        /** Applies [hidden] on the running service (must be called on the main thread). */
        internal fun setSoftKeyboardHidden(hidden: Boolean) {
            instance?.setSoftKeyboardHidden(hidden)
        }

        /** Whether it's turned on in Settings (it may not be running yet). */
        fun enabled(context: Context): Boolean {
            val enabled = Settings.Secure.getString(context.contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES).orEmpty()
            val me = ComponentName(context, InputService::class.java)
            return enabled.split(':').any { ComponentName.unflattenFromString(it) == me }
        }

        /** Android's accessibility settings, where the user turns it on. */
        fun settingsIntent(): android.content.Intent =
            android.content.Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK)

        /**
         * Opens [settingsIntent]. NectarLink keeps the service hidden from
         * Android while it's off (#931), so it's listed first: Android's
         * settings only show a listed one. On HarmonyOS the visit is noted, so
         * coming back with it still off counts towards "the system won't run
         * it" (#541).
         */
        fun openSettings(context: Context) {
            val appContext = context.applicationContext
            app.nectarlink.android.core.HarmonyOs.noteSettingsOpened(appContext)
            AssistListing.beforeSetupThen(appContext) {
                runCatching { context.startActivity(settingsIntent()) }
                    .onFailure { runCatching { appContext.startActivity(settingsIntent()) } }
            }
        }
    }
}

internal fun maxTravelledFromStart(points: List<Pair<Float, Float>>): Float {
    val start = points.firstOrNull() ?: return 0f
    var maxDist = 0f
    for (i in 1 until points.size) {
        val pt = points[i]
        val d = hypot(pt.first - start.first, pt.second - start.second)
        if (d > maxDist) maxDist = d
    }
    return maxDist
}

internal fun isStationaryTapOrHold(points: List<Pair<Float, Float>>, screenWidthPx: Float): Boolean =
    maxTravelledFromStart(points) < InputService.TAP_SLOP_FRACTION * screenWidthPx

internal fun filterDragPoints(
    points: List<Pair<Float, Float>>,
    minStepPx: Float = InputService.DRAG_MIN_STEP_PX,
): List<Pair<Float, Float>> {
    if (points.isEmpty()) return emptyList()
    val result = ArrayList<Pair<Float, Float>>(points.size)
    var prev = points.first()
    result.add(prev)
    for (i in 1 until points.size) {
        val pt = points[i]
        if (hypot(pt.first - prev.first, pt.second - prev.second) >= minStepPx) {
            result.add(pt)
            prev = pt
        }
    }
    return result
}

internal fun swipeDurationMs(heldMs: Long): Long =
    heldMs.coerceIn(InputService.SWIPE_MIN_MS, InputService.SWIPE_MAX_MS)

internal fun clampScreenPoint(normX: Float, normY: Float, screenW: Float, screenH: Float): Pair<Float, Float> {
    val safeW = screenW.takeIf { it.isFinite() && it > 0f } ?: 1f
    val safeH = screenH.takeIf { it.isFinite() && it > 0f } ?: 1f
    val maxW = (safeW - 1f).coerceAtLeast(0f)
    val maxH = (safeH - 1f).coerceAtLeast(0f)
    val nx = if (normX.isFinite()) normX.coerceIn(0f, 1f) else 0f
    val ny = if (normY.isFinite()) normY.coerceIn(0f, 1f) else 0f
    return (nx * safeW).coerceIn(0f, maxW) to (ny * safeH).coerceIn(0f, maxH)
}

internal fun clampScrollDelta(pos: Float, rawDelta: Float, screenExtent: Float): Float {
    val safeExtent = screenExtent.takeIf { it.isFinite() && it >= 2f } ?: return 0f
    val maxExtent = (safeExtent - 1f).coerceAtLeast(1f)
    val clampedPos = if (pos.isFinite()) pos.coerceIn(1f, maxExtent) else 1f
    val minDelta = (-clampedPos + 1f).coerceAtMost(0f)
    val maxDelta = (maxExtent - clampedPos).coerceAtLeast(0f)
    val safeRaw = if (rawDelta.isFinite()) rawDelta else 0f
    return safeRaw.coerceIn(minDelta, maxDelta)
}
