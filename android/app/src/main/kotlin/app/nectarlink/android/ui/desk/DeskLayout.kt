// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.desk

import app.nectarlink.android.core.Device
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sin

/**
 * Burn-in protection (#1219): everything lit on Desk clock moves together,
 * once a minute, along a 16-step figure eight, up to [X_DP] sideways and
 * [Y_DP] up and down, so no pixel shows the same thing all night.
 */
internal object DeskDrift {
    const val STEPS = 16
    const val X_DP = 14
    const val Y_DP = 12

    /** The offset in dp for minute [step] (any number; the path repeats every [STEPS]). */
    fun offset(step: Long): Pair<Int, Int> {
        val a = Math.floorMod(step, STEPS.toLong()) * PI / (STEPS / 2)
        return (sin(a) * X_DP).roundToInt() to (sin(2 * a) * Y_DP).roundToInt()
    }
}

/** The controls tray: it slips away [HIDE_AFTER_MS] after the last touch, never while something is held. */
internal object DeskTray {
    const val HIDE_AFTER_MS = 6_000L

    /**
     * How long until the tray hides, given the last touch at [lastTouchMs]: null while
     * [holding] (dragging the volume, holding Lock PC) or when it never hides by itself
     * ([hideAfterMs] null, under TalkBack), else never less than 0.
     */
    fun remaining(nowMs: Long, lastTouchMs: Long, holding: Boolean, hideAfterMs: Long? = HIDE_AFTER_MS): Long? =
        if (holding || hideAfterMs == null) null else max(0L, lastTouchMs + hideAfterMs - nowMs)
}

/** Night: the screen as dim as Android lets an app make it, chosen by hand or by the light sensor. */
internal object DeskNight {
    /** Window brightness at night, and while the tray is up at night. */
    const val BRIGHTNESS = 0.03f
    const val BRIGHTNESS_AWAKE = 0.15f

    /** Darker than this and the room is dark; it has to get brighter than [LEAVE_LUX] to count as lit again. */
    const val ENTER_LUX = 5f
    const val LEAVE_LUX = 15f

    /** A change has to hold this long before Desk clock follows it, so a passing hand or a car's lights don't. */
    const val SETTLE_MS = 4_000L

    /** Whether the room is dark now, given whether it was and the light sensor's [lux]. */
    fun dark(wasDark: Boolean, lux: Float): Boolean = if (wasDark) lux <= LEAVE_LUX else lux < ENTER_LUX
}

/**
 * How big the time is: as wide as the screen allows, after the safe insets and
 * the drift's room either side, for the font's width (Space Mono is widest).
 */
internal object DeskClockSize {
    /** The time's width per font size, by font, for "00:00"; AM/PM or seconds add [EXTRA]. */
    private val WIDE = mapOf(DeskStyle.Face.Sans to 2.45f, DeskStyle.Face.Serif to 2.1f, DeskStyle.Face.Mono to 2.85f)
    private const val EXTRA = 0.55f

    /** Stacked digits: "00" per font size, and the two rows' height. */
    private val TALL = mapOf(DeskStyle.Face.Sans to 1.25f, DeskStyle.Face.Serif to 1.05f, DeskStyle.Face.Mono to 1.42f)
    private const val STACKED_ROWS = 1.7f

    /**
     * The font size in dp for a screen of [widthDp] by [heightDp] with [insetX] and
     * [insetY] taken off in all, the clock in [face], with AM/PM ([h12]) or [seconds].
     * In landscape with [media] the clock has the left 58%, and with the to-do list ([tasks])
     * the left [DeskTaskLayout.CLOCK_FRACTION]; stacked digits then leave the list some height.
     */
    fun dp(
        widthDp: Float,
        heightDp: Float,
        insetX: Float,
        insetY: Float,
        face: DeskStyle.Face,
        h12: Boolean,
        seconds: Boolean,
        landscape: Boolean,
        media: Boolean,
        stacked: Boolean,
        tasks: Boolean = false,
    ): Float {
        val w = max(0f, widthDp - insetX - 2 * DeskDrift.X_DP)
        val h = max(0f, heightDp - insetY)
        if (!landscape && stacked) return min(w / TALL.getValue(face), h * (if (tasks) 0.44f else 0.55f) / STACKED_ROWS)
        val ems = WIDE.getValue(face) + (if (h12) EXTRA else 0f) + (if (seconds) EXTRA else 0f)
        if (!landscape) return min(w / ems, heightDp * 0.17f)
        val beside = when {
            tasks -> DeskTaskLayout.CLOCK_FRACTION
            media -> 0.58f
            else -> 1f
        }
        return min(w * beside / ems, h * 0.42f)
    }
}

/** How much of the to-do list (#1470) fits beside or under the time, which stays the biggest thing there. */
internal object DeskTaskLayout {
    /** The time's share of the width in landscape while the list is beside it. */
    const val CLOCK_FRACTION = 0.54f

    /** The most rows at rest, and with what the PC plays under them. */
    private const val MAX_ROWS = 4
    private const val MAX_ROWS_WITH_MEDIA = 3

    /** What's shown: [rows] tasks, then a line for the [more] open ones that aren't. */
    data class Fit(val rows: Int, val more: Int)

    /**
     * What fits in [room], with rows (and the line for the rest) of [row] each, for [open]
     * tasks still to do followed by [done] ones. Only whole rows: with too little room for
     * one there's just the line, and with none for that either nothing.
     */
    fun fit(room: Float, row: Float, open: Int, done: Int, media: Boolean): Fit {
        if (row <= 0f || open + done <= 0) return Fit(0, 0)
        val lines = (room / row).toInt().coerceAtLeast(0)
        val rows = minOf(open + done, lines, if (media) MAX_ROWS_WITH_MEDIA else MAX_ROWS)
        val more = max(0, open - rows)
        if (more == 0 || rows + 1 <= lines) return Fit(rows, more)
        if (lines == 0) return Fit(0, 0)
        // The last row makes way for the line that says how many there are.
        return Fit(rows - 1, open - (rows - 1))
    }

    /** A row's height for a line of text [line] high: a finger's 48 dp, more for large text. */
    fun rowHeight(line: Float): Float = max(48f, line + 12f)
}

/** The pages in the Desk clock's horizontal pager (#1356): the clock is always first. */
enum class DeskPage { Clock, Deck, Remote }

/** Page list, index mapping, gesture arbitration, and Back handling for the Desk clock pager (#1356). */
internal object DeskPages {
    /**
     * How long the pager keeps Deck and Remote after the PC drops offline before
     * shrinking back to Clock only, so a brief Wi-Fi roam doesn't dispose the
     * Remote page and its keyboard text.
     */
    const val OFFLINE_GRACE_MS = 5_000L

    /** Fractional page offset beyond which a stopped pager is considered between pages. */
    private const val SETTLE_EPSILON = 0.001f

    /** Pages the pager shows for a PC: Clock only while offline, Clock -> Deck -> Remote while online. */
    fun forDevice(online: Boolean): List<DeskPage> =
        if (online) listOf(DeskPage.Clock, DeskPage.Deck, DeskPage.Remote) else listOf(DeskPage.Clock)

    /** Index of [page] within [pages], or 0 (Clock) when it isn't present. */
    fun indexOf(pages: List<DeskPage>, page: DeskPage): Int =
        pages.indexOf(page).takeIf { it >= 0 } ?: 0

    /** Page at [index] within [pages], falling back to Clock. */
    fun at(pages: List<DeskPage>, index: Int): DeskPage =
        pages.getOrElse(index) { DeskPage.Clock }

    /**
     * How long in ms until the full page set should shrink to Clock only at [nowMs],
     * or null when [online] or not currently holding the full pages open offline.
     */
    fun offlineGraceRemaining(online: Boolean, offlineSinceMs: Long?, nowMs: Long): Long? {
        if (online || offlineSinceMs == null) return null
        return max(0L, offlineSinceMs + OFFLINE_GRACE_MS - nowMs)
    }

    /**
     * Whether horizontal pager swiping is locked by the settled page.
     * Always false while a scroll is already in progress, so crossing a page
     * midpoint mid-drag never disables `userScrollEnabled` under the finger.
     */
    fun swipeLocked(
        settledPage: DeskPage,
        scrollInProgress: Boolean,
        deckSwipeLock: Boolean,
        remoteSwipeLock: Boolean,
    ): Boolean {
        if (scrollInProgress) return false
        return when (settledPage) {
            DeskPage.Clock -> false
            DeskPage.Deck -> deckSwipeLock
            DeskPage.Remote -> remoteSwipeLock
        }
    }

    /** Whether a stopped pager with [offsetFraction] was left between pages and needs to settle. */
    fun needsSettle(offsetFraction: Float): Boolean = abs(offsetFraction) > SETTLE_EPSILON

    /** Nearest valid page index for a pager stopped at [currentPage] + [offsetFraction]. */
    fun nearestIndex(currentPage: Int, offsetFraction: Float, pageCount: Int): Int {
        if (pageCount <= 1) return 0
        return (currentPage + offsetFraction).roundToInt().coerceIn(0, pageCount - 1)
    }

    enum class BackAction { CloseTasks, CloseCustomize, HideTray, ReturnToClock, ExitDesk }

    /**
     * What Back does inside the Desk pager: returns to Clock from any other page;
     * on Clock closes Tasks or Customize, then hides the tray, then leaves Desk clock.
     */
    fun backAction(page: DeskPage, customizing: Boolean, awake: Boolean, tasks: Boolean = false): BackAction = when {
        page != DeskPage.Clock -> BackAction.ReturnToClock
        tasks -> BackAction.CloseTasks
        customizing -> BackAction.CloseCustomize
        awake -> BackAction.HideTray
        else -> BackAction.ExitDesk
    }
}

/**
 * Auto-return to the clock page (#1356): slides back from another page after
 * the chosen idle time, never while something on that page is in use.
 */
internal object DeskAutoReturn {
    /**
     * Whether auto-return must stay paused: while a finger is down, the pager is
     * scrolling or sliding back to the clock (including passing over Deck from
     * Remote), the settled page is busy, or the keyboard is open.
     */
    fun isBusy(
        pointerDown: Boolean,
        scrollInProgress: Boolean,
        returningToClock: Boolean,
        pageBusy: Boolean,
        imeVisible: Boolean,
    ): Boolean = pointerDown || scrollInProgress || returningToClock || pageBusy || imeVisible

    /**
     * How long in ms until the pager should slide back to the clock, or null when
     * it shouldn't (already on the clock, setting is Off, or something is busy).
     */
    fun remaining(
        nowMs: Long,
        lastTouchMs: Long,
        timeoutSeconds: Int?,
        onClock: Boolean,
        busy: Boolean,
    ): Long? {
        if (onClock || busy || timeoutSeconds == null || timeoutSeconds <= 0) return null
        return max(0L, lastTouchMs + timeoutSeconds * 1_000L - nowMs)
    }
}

/** What the Desk clock's lock/unlock button shows (#1341). */
internal enum class DeskLockAction { Hidden, Lock, Unlock }

/**
 * Picks Lock PC, Unlock PC, or Hidden from the PC's connection, lock state, and
 * capabilities (#1341). Uses the same rules as the app's Lock PC and Unlock PC
 * widget (`device.pc_actions`, `device.unlock_from_phone` + `unlockEnabled`).
 */
internal object DeskLock {
    const val PC_ACTIONS = "device.pc_actions"
    const val UNLOCK_FROM_PHONE = "device.unlock_from_phone"

    fun action(
        online: Boolean,
        locked: Boolean?,
        canLock: Boolean,
        canUnlock: Boolean,
    ): DeskLockAction {
        if (!online) return DeskLockAction.Hidden
        return when (locked) {
            true -> if (canUnlock) DeskLockAction.Unlock else DeskLockAction.Hidden
            false -> if (canLock) DeskLockAction.Lock else DeskLockAction.Hidden
            null -> when {
                canLock -> DeskLockAction.Lock
                canUnlock -> DeskLockAction.Unlock
                else -> DeskLockAction.Hidden
            }
        }
    }

    fun action(device: Device): DeskLockAction = action(
        online = device.online,
        locked = device.deckState?.locked,
        canLock = device.has(PC_ACTIONS),
        canUnlock = device.has(UNLOCK_FROM_PHONE) && device.unlockEnabled,
    )
}

/**
 * Direction-aware geometry helpers for the Desk clock screen (#1600):
 * - The landscape sheets (Customize, Tasks) slide from the `CenterEnd` edge they align to.
 * - Hold-to-lock fill grows from the reading start edge.
 */
internal object DeskDirection {
    /** Horizontal slide-in/out offset for a landscape sheet aligned to `CenterEnd`. */
    fun customizeSlideOffset(widthPx: Int, rtl: Boolean): Int = if (rtl) -widthPx else widthPx

    /** Left edge (x) of the hold-to-lock fill rect of width [fillWidthPx] inside [totalWidthPx]. */
    fun holdFillStartX(totalWidthPx: Float, fillWidthPx: Float, rtl: Boolean): Float =
        if (rtl) totalWidthPx - fillWidthPx else 0f
}
