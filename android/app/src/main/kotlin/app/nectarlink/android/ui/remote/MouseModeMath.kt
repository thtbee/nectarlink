// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.content.Context
import android.content.SharedPreferences

/** How the phone's full-screen PC viewer controls the pointer. */
enum class PcControlMode {
    /** Tap and drag directly on the picture. */
    Touch,

    /** Drag anywhere to move a pointer ring on the picture; tap to click. */
    Mouse,
}

/** Pointer position in normalized PC screen coordinates (`0f..1f` on each axis). */
data class PointerPos(val x: Float = 0.5f, val y: Float = 0.5f)

/**
 * Pure math for full-screen Mouse mode in [PcMirrorView]: relative pointer
 * movement scaled by zoom and speed, panning to keep the pointer inside the
 * middle 80% of the zoomed picture, hold-then-drag thresholds, and move throttling.
 */
object MouseModeMath {
    /** How long a still finger holds before left-button drag begins (ms). */
    const val HOLD_DRAG_MS = 400L

    /** Minimum interval between outgoing pointer move updates (ms, ~60 Hz). */
    const val MOVE_THROTTLE_MS = 16L

    /** Margin on each edge of the zoomed viewport: pointer stays inside the middle 80%. */
    const val PAN_MARGIN = 0.10f

    /**
     * Moves [pos] by a finger delta `([dxPx], [dyPx])` in screen pixels, scaled by
     * the visible picture size (`viewportWidth * zoomScale`, `viewportHeight * zoomScale`)
     * and [sensitivity], clamped to `[0f, 1f]`.
     */
    fun movePointer(
        pos: PointerPos,
        dxPx: Float,
        dyPx: Float,
        viewportWidth: Float,
        viewportHeight: Float,
        zoomScale: Float,
        sensitivity: Float,
    ): PointerPos {
        val dx = if (dxPx.isFinite()) dxPx else 0f
        val dy = if (dyPx.isFinite()) dyPx else 0f
        val vw = viewportWidth.coerceAtLeast(1f)
        val vh = viewportHeight.coerceAtLeast(1f)
        val scale = if (zoomScale.isFinite()) zoomScale.coerceAtLeast(1f) else 1f
        val speed = if (sensitivity.isFinite() && sensitivity > 0f) sensitivity else 1f
        return PointerPos(
            x = (pos.x + (dx * speed) / (vw * scale)).coerceIn(0f, 1f),
            y = (pos.y + (dy * speed) / (vh * scale)).coerceIn(0f, 1f),
        )
    }

    /**
     * Adjusts a zoomed [zoom] so [pos] stays inside the middle 80% of the view, while keeping
     * the picture covering the view where it's bigger than it, and centred in it where it's
     * smaller, as [PcMirrorMath.clampZoom] keeps it. The view is the picture's own frame, or
     * [bounds] (in the same pixels as [viewport]) when the zoom may spill past it, as in full
     * screen. Unzoomed views are returned unchanged.
     */
    fun panToKeepPointer(
        zoom: PcZoom,
        pos: PointerPos,
        viewport: VideoViewportRect? = null,
        bounds: VideoViewportRect? = null,
    ): PcZoom {
        if (!zoom.zoomed) return zoom
        val scale = zoom.scale
        val (left, top, right, bottom) = viewEdges(viewport, bounds)
        fun adjust(p: Float, offset: Float, start: Float, end: Float): Float {
            val span = end - start
            if (scale <= span) return start + (span - scale) / 2f
            val margin = PAN_MARGIN * span
            val visible = p * scale + offset
            val target = when {
                visible < start + margin -> start + margin - p * scale
                visible > end - margin -> end - margin - p * scale
                else -> offset
            }
            return target.coerceIn(end - scale, start)
        }
        return PcZoom(
            scale = scale,
            x = adjust(pos.x, zoom.x, left, right),
            y = adjust(pos.y, zoom.y, top, bottom),
        )
    }

    /**
     * The view's edges (left, top, right, bottom) as fractions of the unzoomed picture:
     * `0, 0, 1, 1` for its own frame, more for [bounds] past it.
     */
    private fun viewEdges(viewport: VideoViewportRect?, bounds: VideoViewportRect?): List<Float> {
        if (viewport == null || bounds == null) return listOf(0f, 0f, 1f, 1f)
        val vw = viewport.width.coerceAtLeast(1f)
        val vh = viewport.height.coerceAtLeast(1f)
        return listOf(
            (bounds.left - viewport.left) / vw,
            (bounds.top - viewport.top) / vh,
            (bounds.right - viewport.left) / vw,
            (bounds.bottom - viewport.top) / vh,
        )
    }

    /**
     * Clamps [pos] into the portion of the PC screen currently shown by [zoom], so
     * pinching onto a different corner brings the pointer ring with the view.
     * The view is the picture's own frame, or [bounds] (in the same pixels as
     * [viewport]) when the zoom may spill past it, as in full screen.
     */
    fun clampPointerToVisible(
        pos: PointerPos,
        zoom: PcZoom,
        viewport: VideoViewportRect? = null,
        bounds: VideoViewportRect? = null,
    ): PointerPos {
        if (!zoom.zoomed) return PointerPos(pos.x.coerceIn(0f, 1f), pos.y.coerceIn(0f, 1f))
        val (left, top, right, bottom) = viewEdges(viewport, bounds)
        val minX = ((left - zoom.x) / zoom.scale).coerceIn(0f, 1f)
        val maxX = ((right - zoom.x) / zoom.scale).coerceIn(minX, 1f)
        val minY = ((top - zoom.y) / zoom.scale).coerceIn(0f, 1f)
        val maxY = ((bottom - zoom.y) / zoom.scale).coerceIn(minY, 1f)
        return PointerPos(
            x = pos.x.coerceIn(minX, maxX),
            y = pos.y.coerceIn(minY, maxY),
        )
    }

    /**
     * Maps [pos] through [zoom] into container pixel coordinates inside [viewport]
     * for drawing the pointer ring.
     */
    fun pointerInContainer(
        pos: PointerPos,
        viewport: VideoViewportRect,
        zoom: PcZoom,
    ): Pair<Float, Float> {
        val sx = pos.x * zoom.scale + zoom.x
        val sy = pos.y * zoom.scale + zoom.y
        return Pair(
            viewport.left + sx * viewport.width,
            viewport.top + sy * viewport.height,
        )
    }

    /**
     * Whether a one-finger press has held still long enough to begin a left-button drag.
     */
    fun isHoldDragReady(elapsedMs: Long, totalMovedPx: Float, holdSlopPx: Float): Boolean =
        elapsedMs >= HOLD_DRAG_MS && totalMovedPx.isFinite() && totalMovedPx <= holdSlopPx.coerceAtLeast(0f)

    /**
     * Whether enough time has elapsed since [lastSentMs] to send the next `Touch Move` update.
     */
    fun shouldSendMove(nowMs: Long, lastSentMs: Long): Boolean =
        lastSentMs <= 0L || (nowMs - lastSentMs) >= MOVE_THROTTLE_MS

    /**
     * Initial pointer placement when entering Mouse mode: the last Touch-mode tap on
     * this screen if any, otherwise the centre of the picture.
     */
    fun initialPointer(lastTouch: PointerPos?): PointerPos =
        lastTouch?.let { PointerPos(it.x.coerceIn(0f, 1f), it.y.coerceIn(0f, 1f)) } ?: PointerPos(0.5f, 0.5f)
}

/**
 * Per-PC preference for [PcControlMode] (`pc_mirror_mode_<pcId>`: `"touch"` or `"mouse"`)
 * and the one-time Mouse mode hint.
 */
object PcControlModePrefs {
    private const val PREFS = "pc_viewer"
    private const val MODE_PREFIX = "pc_mirror_mode_"
    private const val MOUSE_HINT = "mouse_mode_hint_shown"
    private const val VALUE_TOUCH = "touch"
    private const val VALUE_MOUSE = "mouse"

    internal interface Store {
        fun getString(key: String): String?
        fun putString(key: String, value: String)
        fun remove(key: String)
        fun getBoolean(key: String): Boolean
        fun putBoolean(key: String, value: Boolean)
    }

    fun prefKey(pcId: String): String = "$MODE_PREFIX$pcId"

    fun encode(mode: PcControlMode): String = when (mode) {
        PcControlMode.Touch -> VALUE_TOUCH
        PcControlMode.Mouse -> VALUE_MOUSE
    }

    fun decode(raw: String?): PcControlMode = when (raw) {
        VALUE_MOUSE -> PcControlMode.Mouse
        else -> PcControlMode.Touch
    }

    fun get(context: Context, pcId: String): PcControlMode =
        get(store(context), pcId)

    fun set(context: Context, pcId: String, mode: PcControlMode) {
        set(store(context), pcId, mode)
    }

    /** Removes the saved mode when a PC is unpaired so stale keys do not linger. */
    fun forget(context: Context, pcId: String) {
        forget(store(context), pcId)
    }

    /** The mode saved for the PC [old] is [new]'s, unless that one has its own. */
    fun move(context: Context, old: String, new: String) = move(store(context), old, new)

    /** Returns true once, the first time Mouse mode is entered on this phone. */
    fun takeMouseHint(context: Context): Boolean =
        takeMouseHint(store(context))

    internal fun get(store: Store, pcId: String): PcControlMode =
        decode(store.getString(prefKey(pcId)))

    internal fun set(store: Store, pcId: String, mode: PcControlMode) {
        store.putString(prefKey(pcId), encode(mode))
    }

    internal fun forget(store: Store, pcId: String) {
        store.remove(prefKey(pcId))
    }

    internal fun move(store: Store, old: String, new: String) {
        val mode = store.getString(prefKey(old)) ?: return
        if (store.getString(prefKey(new)) == null) store.putString(prefKey(new), mode)
        store.remove(prefKey(old))
    }

    internal fun takeMouseHint(store: Store): Boolean {
        if (store.getBoolean(MOUSE_HINT)) return false
        store.putBoolean(MOUSE_HINT, true)
        return true
    }

    private fun store(context: Context): Store = PrefsStore(
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE),
    )

    private class PrefsStore(private val prefs: SharedPreferences) : Store {
        override fun getString(key: String): String? = prefs.getString(key, null)
        override fun putString(key: String, value: String) {
            prefs.edit().putString(key, value).apply()
        }
        override fun remove(key: String) {
            prefs.edit().remove(key).apply()
        }
        override fun getBoolean(key: String): Boolean = prefs.getBoolean(key, false)
        override fun putBoolean(key: String, value: Boolean) {
            prefs.edit().putBoolean(key, value).apply()
        }
    }
}
