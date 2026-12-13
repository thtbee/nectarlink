// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.desk

import android.app.Activity
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.os.SystemClock
import android.text.format.DateFormat
import android.view.WindowManager
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.absolutePadding
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.positionInParent
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalLocale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.max
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.Device
import app.nectarlink.android.core.batteryFrom
import app.nectarlink.android.notifications.BatteryLimits
import app.nectarlink.android.notifications.PhoneBatteryAlerts
import app.nectarlink.android.ui.deck.DeckScreen
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.remote.RemoteMode
import app.nectarlink.android.ui.remote.RemoteScreen
import app.nectarlink.android.ui.theme.AppFonts
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.LocalAppFonts
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.NectarlinkTheme
import app.nectarlink.android.ui.theme.Tokens
import app.nectarlink.core.Battery
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import kotlinx.coroutines.Job
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * Desk clock (#1219): a phone on a stand as a bedside or desk clock. At rest
 * it shows only the time, the date, one status line and what the PC plays,
 * with nothing to press. A tap raises one tray from the bottom with every
 * control; it slips away 6 seconds after the last touch. Night takes the
 * screen as dim as it goes, by hand or by the light sensor. Everything lit
 * drifts together once a minute against burn-in. It opens with the PC asleep
 * too, and offers Wake then.
 *
 * The clock is page 0 of a horizontal pager alongside Deck and Remote (#1356),
 * so someone working beside the phone can swipe between them without tapping.
 * Full-screen flows that lock orientation or own the screen (PC mirror Screen
 * mode, Gamepad) still open over the clock and return to it via [session].
 */
@Composable
fun DeskScreen(
    device: Device,
    core: Core,
    appearance: Appearance,
    session: DeskSession,
    settled: Boolean,
    touchpadSensitivity: Float,
    defaultScreenResolution: Int,
    defaultScreenFrameRate: Int,
    slideKeyTick: Int,
    onOpenRemote: (RemoteMode) -> Unit,
    onOpenGamepad: () -> Unit,
    onActiveRemotePageChanged: (Boolean) -> Unit,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val controller = remember(context) {
        (context as? Activity)?.window?.let { WindowCompat.getInsetsController(it, it.decorView) }
    }
    DisposableEffect(controller) {
        // Desk clock is always dark; the app's own bar colors come back with the bars.
        val lightStatus = controller?.isAppearanceLightStatusBars
        val lightNavigation = controller?.isAppearanceLightNavigationBars
        controller?.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        controller?.hide(WindowInsetsCompat.Type.systemBars())
        onDispose {
            controller?.show(WindowInsetsCompat.Type.systemBars())
            lightStatus?.let { controller.isAppearanceLightStatusBars = it }
            lightNavigation?.let { controller.isAppearanceLightNavigationBars = it }
        }
    }
    // The remote's mirror and gamepad show the bars as they leave, which lands after
    // the clock came in; hide them again once it's settled.
    LaunchedEffect(controller, settled) {
        if (settled) controller?.hide(WindowInsetsCompat.Type.systemBars())
    }
    // The app's theme, dark. Glass's see-through surfaces would show the clock through the tray.
    val deskAppearance = remember(appearance) {
        appearance.copy(mode = "dark", theme = if (appearance.theme == "glass") "bloom" else appearance.theme)
    }
    NectarlinkTheme(appearance = deskAppearance) {
        val look = DeskLook(
            graphite = appearance.theme == "graphite",
            fonts = LocalAppFonts.current,
            warning = if (appearance.theme == "graphite") GRAPHITE_SLATE_WARNING else Tokens.warningDark,
        )
        CompositionLocalProvider(LocalDeskLook provides look) {
            DeskContent(
                device = device,
                core = core,
                session = session,
                settled = settled,
                touchpadSensitivity = touchpadSensitivity,
                defaultScreenResolution = defaultScreenResolution,
                defaultScreenFrameRate = defaultScreenFrameRate,
                slideKeyTick = slideKeyTick,
                onOpenRemote = onOpenRemote,
                onOpenGamepad = onOpenGamepad,
                onActiveRemotePageChanged = onActiveRemotePageChanged,
                onBack = onBack,
                modifier = modifier,
            )
        }
    }
}

/** Graphite Slate's warning (docs/design/tokens.json, themes.graphite.slate.warning). */
private val GRAPHITE_SLATE_WARNING = Color(0xFFE2C47A)

/** What the Desk clock's pieces share of the theme: Graphite draws labels in Space Mono capitals. */
@Immutable
internal class DeskLook(val graphite: Boolean, val fonts: AppFonts, val warning: Color) {
    /** A label in the theme's voice: [size] in Figtree, or a smaller spaced mono in Graphite. */
    fun label(size: TextUnit, weight: FontWeight = FontWeight.SemiBold): TextStyle =
        if (graphite) {
            TextStyle(fontFamily = fonts.mono, fontSize = size * 0.8f, letterSpacing = 0.1.em)
        } else {
            TextStyle(fontFamily = fonts.sans, fontSize = size, fontWeight = weight)
        }

    fun caps(text: String, locale: Locale): String = if (graphite) text.uppercase(locale) else text
}

internal val LocalDeskLook = staticCompositionLocalOf<DeskLook> { error("DeskScreen provides the look") }

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun DeskContent(
    device: Device,
    core: Core,
    session: DeskSession,
    settled: Boolean,
    touchpadSensitivity: Float,
    defaultScreenResolution: Int,
    defaultScreenFrameRate: Int,
    slideKeyTick: Int,
    onOpenRemote: (RemoteMode) -> Unit,
    onOpenGamepad: () -> Unit,
    onActiveRemotePageChanged: (Boolean) -> Unit,
    onBack: () -> Unit,
    modifier: Modifier,
) {
    val context = LocalContext.current
    val look = LocalDeskLook.current
    val reduced = LocalReducedMotion.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val scope = rememberCoroutineScope()

    var style by remember { mutableStateOf(DeskStyle.load(context)) }
    val limits by BatteryLimits.flow(context).collectAsStateWithLifecycle()
    val battery = rememberPhoneBattery()
    val powered = battery != null && (battery.charging || battery.plugged != null)
    val reached = battery?.let { limits.reached(it.level.toInt(), powered) }

    var pagesOnline by remember(device.id) { mutableStateOf(device.online) }
    val pages = remember(pagesOnline) { DeskPages.forDevice(pagesOnline) }
    val initialPageIndex = remember { DeskPages.indexOf(pages, session.page) }
    val pagerState = rememberPagerState(initialPage = initialPageIndex, pageCount = { pages.size })
    val currentPage = DeskPages.at(pages, pagerState.currentPage)
    val settledPage = DeskPages.at(pages, pagerState.settledPage)

    var awake by remember { mutableStateOf(false) }
    var customizing by remember { mutableStateOf(false) }
    var lastTouch by remember { mutableLongStateOf(System.currentTimeMillis()) }
    var holding by remember { mutableStateOf(false) }
    val touch = { lastTouch = System.currentTimeMillis() }

    // Non-clock page state for auto-return and pager gesture arbitration (#1356).
    var pointerDown by remember { mutableStateOf(false) }
    var lastPageTouch by remember { mutableLongStateOf(SystemClock.uptimeMillis()) }
    var deckBusy by remember { mutableStateOf(false) }
    var deckSwipeLock by remember { mutableStateOf(false) }
    var remoteBusy by remember { mutableStateOf(false) }
    var remoteSwipeLock by remember { mutableStateOf(false) }
    var notice by remember { mutableStateOf<String?>(null) }
    var scrollJob by remember { mutableStateOf<Job?>(null) }
    var scrollToken by remember { mutableLongStateOf(0L) }
    var returningToClock by remember { mutableStateOf(false) }

    fun launchPageScroll(index: Int, durationMs: Int, toClock: Boolean = false) {
        val targetIndex = index.coerceIn(0, (pages.size - 1).coerceAtLeast(0))
        val token = scrollToken + 1L
        scrollToken = token
        val previous = scrollJob
        returningToClock = toClock
        scrollJob = scope.launch {
            previous?.cancel()
            try {
                if (reduced) {
                    pagerState.scrollToPage(targetIndex)
                } else {
                    pagerState.animateScrollToPage(
                        targetIndex,
                        animationSpec = tween(durationMs, easing = FastOutSlowInEasing),
                    )
                }
            } finally {
                if (scrollToken == token) {
                    returningToClock = false
                }
            }
        }
    }

    fun goToPage(target: DeskPage) {
        val index = DeskPages.indexOf(pages, target)
        awake = false
        customizing = false
        lastPageTouch = SystemClock.uptimeMillis()
        launchPageScroll(index, durationMs = 280, toClock = target == DeskPage.Clock)
    }

    // Keep Deck and Remote alive through a short disconnect (e.g. Wi-Fi roam) before shrinking to Clock only.
    LaunchedEffect(device.id, device.online) {
        if (device.online) {
            pagesOnline = true
        } else if (pagesOnline) {
            val offlineSince = SystemClock.uptimeMillis()
            val wait = DeskPages.offlineGraceRemaining(
                online = false,
                offlineSinceMs = offlineSince,
                nowMs = SystemClock.uptimeMillis(),
            ) ?: 0L
            delay(wait)
            if (pagerState.currentPage != 0 || DeskPages.needsSettle(pagerState.currentPageOffsetFraction)) {
                scrollJob?.cancel()
                pagerState.scrollToPage(0)
            }
            pagesOnline = false
        }
    }
    LaunchedEffect(pages.size) {
        if (pagerState.currentPage >= pages.size) {
            scrollJob?.cancel()
            pagerState.scrollToPage(0)
        }
    }
    // If a programmatic scroll was cancelled mid-way without a drag taking over, settle to the nearest page.
    LaunchedEffect(pagerState.isScrollInProgress, pointerDown, pages.size) {
        if (!pagerState.isScrollInProgress && !pointerDown &&
            DeskPages.needsSettle(pagerState.currentPageOffsetFraction)
        ) {
            val nearest = DeskPages.nearestIndex(
                currentPage = pagerState.currentPage,
                offsetFraction = pagerState.currentPageOffsetFraction,
                pageCount = pages.size,
            )
            launchPageScroll(nearest, durationMs = 200, toClock = nearest == 0)
        }
    }
    LaunchedEffect(settledPage) {
        session.page = settledPage
        if (settledPage != DeskPage.Clock) {
            lastPageTouch = SystemClock.uptimeMillis()
        }
    }
    LaunchedEffect(currentPage) {
        if (currentPage != DeskPage.Clock) {
            awake = false
            customizing = false
        }
    }
    LaunchedEffect(settled) {
        if (settled) lastPageTouch = SystemClock.uptimeMillis()
    }
    LaunchedEffect(currentPage, device.online) {
        onActiveRemotePageChanged(device.online && currentPage == DeskPage.Remote)
    }
    DisposableEffect(Unit) {
        onDispose { onActiveRemotePageChanged(false) }
    }
    LaunchedEffect(slideKeyTick) {
        if (slideKeyTick > 0) lastPageTouch = SystemClock.uptimeMillis()
    }
    LaunchedEffect(notice) {
        if (notice != null) {
            delay(4_000L)
            notice = null
        }
    }

    // The tray slips away 6 s after the last touch, never while the volume or Lock PC is held.
    LaunchedEffect(awake, lastTouch, holding, customizing, pointerDown) {
        if (!awake || customizing || pointerDown) return@LaunchedEffect
        val wait = DeskTray.remaining(System.currentTimeMillis(), lastTouch, holding) ?: return@LaunchedEffect
        delay(wait)
        awake = false
    }

    // Auto-return to the clock page after the chosen idle time, never interrupting an active task.
    // The scroll itself runs in [scope] so changing pager state can't cancel its own animation.
    val imeVisible = WindowInsets.isImeVisible
    val pageBusy = when (settledPage) {
        DeskPage.Clock -> false
        DeskPage.Deck -> deckBusy
        DeskPage.Remote -> remoteBusy
    }
    val pageLocksSwipe = DeskPages.swipeLocked(
        settledPage = settledPage,
        scrollInProgress = pagerState.isScrollInProgress,
        deckSwipeLock = deckSwipeLock,
        remoteSwipeLock = remoteSwipeLock,
    )
    val autoReturnBusy = DeskAutoReturn.isBusy(
        pointerDown = pointerDown,
        scrollInProgress = pagerState.isScrollInProgress,
        returningToClock = returningToClock,
        pageBusy = pageBusy,
        imeVisible = imeVisible,
    )
    LaunchedEffect(autoReturnBusy) {
        if (!autoReturnBusy && settledPage != DeskPage.Clock) {
            lastPageTouch = SystemClock.uptimeMillis()
        }
    }
    LaunchedEffect(lifecycle, settledPage, lastPageTouch, style.autoReturn, autoReturnBusy, settled) {
        if (!settled) return@LaunchedEffect
        if (DeskAutoReturn.remaining(
                nowMs = SystemClock.uptimeMillis(),
                lastTouchMs = lastPageTouch,
                timeoutSeconds = style.autoReturn.seconds,
                onClock = settledPage == DeskPage.Clock,
                busy = autoReturnBusy,
            ) == null
        ) {
            return@LaunchedEffect
        }
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            val remaining = DeskAutoReturn.remaining(
                nowMs = SystemClock.uptimeMillis(),
                lastTouchMs = lastPageTouch,
                timeoutSeconds = style.autoReturn.seconds,
                onClock = settledPage == DeskPage.Clock,
                busy = autoReturnBusy,
            ) ?: return@repeatOnLifecycle
            delay(remaining)
            if (pagerState.currentPage != 0 || DeskPages.needsSettle(pagerState.currentPageOffsetFraction)) {
                launchPageScroll(index = 0, durationMs = 360, toClock = true)
            }
        }
    }

    // Night: by hand from the tray, or by the light sensor when "Dim in the dark" is on.
    // A change in the room hands it back to the sensor. Both live in [session], so
    // coming back from full-screen overlays or swiping pages keeps day or night as it was.
    val roomDark = rememberDarkRoom(style.autoNight, session.roomDark)
    LaunchedEffect(roomDark, style.autoNight) { session.sensor(roomDark, style.autoNight) }
    val night = session.nightByHand ?: (style.autoNight && roomDark)
    WindowBrightness(
        when {
            !night -> null
            currentPage != DeskPage.Clock || awake || customizing -> DeskNight.BRIGHTNESS_AWAKE
            else -> DeskNight.BRIGHTNESS
        },
    )
    LifecycleStartEffect(night) {
        PhoneBatteryAlerts.deskNight = night
        PhoneBatteryAlerts.deskShowing = true
        onStopOrDispose {
            PhoneBatteryAlerts.deskShowing = false
            PhoneBatteryAlerts.deskNight = false
        }
    }

    // On a charger it stays up all night; on battery only while used, and not once it's at the lower limit.
    val touched = app.nectarlink.android.ui.rememberTouchedRecently()
    val low = reached == BatteryLimits.Reached.PlugIn || reached == BatteryLimits.Reached.Critical
    app.nectarlink.android.ui.KeepScreenOn(powered || (touched && !low))

    // A minute clock for the time, the date and the drift.
    var minute by remember { mutableLongStateOf(System.currentTimeMillis() / 60_000L) }
    LaunchedEffect(lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                val now = System.currentTimeMillis()
                minute = now / 60_000L
                delay((60_000L - (now % 60_000L)).coerceIn(1_000L, 60_000L))
            }
        }
    }
    val (driftX, driftY) = DeskDrift.offset(minute)
    val driftSpec = tween<Float>(if (reduced) 0 else 1_600, easing = FastOutSlowInEasing)
    val dx by animateFloatAsState(driftX.toFloat(), driftSpec, label = "driftX")
    val dy by animateFloatAsState(driftY.toFloat(), driftSpec, label = "driftY")

    // What the PC plays.
    val summaries by core.pcMedia.summaries.collectAsStateWithLifecycle()
    val summary = summaries[device.id]?.takeIf { device.online && style.media }
    val deckState = device.deckState?.takeIf { device.online && style.media }
    val hasMedia = summary != null && summary.title.isNotBlank()
    val lockAction = DeskLock.action(device)

    val backAction = DeskPages.backAction(currentPage, customizing, awake)
    BackHandler(enabled = backAction != DeskPages.BackAction.ExitDesk) {
        when (backAction) {
            DeskPages.BackAction.ReturnToClock -> goToPage(DeskPage.Clock)
            DeskPages.BackAction.CloseCustomize -> customizing = false
            DeskPages.BackAction.HideTray -> awake = false
            DeskPages.BackAction.ExitDesk -> onBack()
        }
    }

    var dismissedAlert by remember { mutableStateOf<BatteryLimits.Reached?>(null) }
    LaunchedEffect(reached) { if (reached == null) dismissedAlert = null }

    val cutout = WindowInsets.displayCutout.asPaddingValues()
    val layoutDirection = LocalLayoutDirection.current
    val cutoutTop = cutout.calculateTopPadding()
    val cutoutLeft = cutout.calculateLeftPadding(layoutDirection)
    val cutoutRight = cutout.calculateRightPadding(layoutDirection)
    val cutoutBottom = cutout.calculateBottomPadding()
    val indicatorTop = max(8.dp, cutoutTop + 4.dp) + DeskDrift.Y_DP.dp
    val pageTopClearance = indicatorTop + 20.dp

    Box(
        modifier = modifier
            .fillMaxSize()
            .background(style.brush(MaterialTheme.colorScheme.primary))
            .pointerInput(Unit) {
                awaitEachGesture {
                    awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                    if (returningToClock) scrollJob?.cancel()
                    pointerDown = true
                    lastPageTouch = SystemClock.uptimeMillis()
                    try {
                        do {
                            val event = awaitPointerEvent(PointerEventPass.Initial)
                        } while (event.changes.any { it.pressed })
                    } finally {
                        pointerDown = false
                        lastPageTouch = SystemClock.uptimeMillis()
                    }
                }
            },
    ) {
        HorizontalPager(
            state = pagerState,
            key = { pages.getOrNull(it)?.name ?: it },
            userScrollEnabled = pages.size > 1 && !customizing && !holding && !pageLocksSwipe,
            modifier = Modifier.fillMaxSize(),
        ) { pageIndex ->
            when (DeskPages.at(pages, pageIndex)) {
                DeskPage.Clock -> BoxWithConstraints(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(style.brush(MaterialTheme.colorScheme.primary))
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            onClickLabel = stringResource(if (awake) R.string.desk_hide_controls else R.string.desk_show_controls),
                        ) {
                            touch()
                            awake = !awake
                        },
                ) {
                    val landscape = maxWidth > maxHeight
                    val small = (if (landscape) maxHeight else maxWidth) < 400.dp
                    val insets = rememberDeskInsets()
                    val density = LocalDensity.current
                    val face = style.face(look.graphite)
                    val stacked = !landscape && style.layout == DeskStyle.Layout.Stacked
                    val h12 = !DateFormat.is24HourFormat(context)
                    val seconds = style.seconds && !night
                    val clockDp = DeskClockSize.dp(
                        widthDp = maxWidth.value,
                        heightDp = maxHeight.value,
                        insetX = (insets.left + insets.right).value,
                        insetY = (insets.top + insets.bottom).value,
                        face = face,
                        h12 = h12,
                        seconds = seconds,
                        landscape = landscape,
                        media = hasMedia,
                        stacked = stacked,
                    ).dp

                    // With the tray up, the time, date and status lift and shrink to sit above it.
                    var trayHeight by remember { mutableFloatStateOf(0f) }
                    var topBlock by remember { mutableStateOf(IntSize.Zero) }
                    var topY by remember { mutableFloatStateOf(0f) }
                    val (fitScale, fitLift) = with(density) {
                        if (!awake || trayHeight <= 0f || topBlock.height <= 0) {
                            1f to 0f
                        } else {
                            val room = maxHeight.toPx() - trayHeight - 10.dp.toPx() - insets.top.toPx() - 14.dp.toPx()
                            val k = (room / topBlock.height).coerceIn(0.3f, 1f)
                            k to minOf(0f, (room - topBlock.height * k) / 2f - topY)
                        }
                    }
                    val fitSpec = if (reduced) tween<Float>(120) else spring(dampingRatio = 0.77f, stiffness = 380f)
                    val scale by animateFloatAsState(fitScale, fitSpec, label = "faceScale")
                    val lift by animateFloatAsState(fitLift, fitSpec, label = "faceLift")
                    // In landscape, the time has the left 58% beside the song; with the tray up it centers.
                    val topFraction by animateFloatAsState(
                        if (landscape && hasMedia && !awake) 0.58f else 1f,
                        if (reduced) tween(120) else spring(dampingRatio = 0.77f, stiffness = 380f),
                        label = "topFraction",
                    )
                    val stripAlpha by animateFloatAsState(
                        when {
                            awake -> 0f
                            night -> 0.4f
                            else -> 1f
                        },
                        tween(if (awake) 250 else 1_400),
                        label = "stripAlpha",
                    )

                    // Room above the time in portrait, from the screen's width as in the design.
                    val topGap = when {
                        stacked -> maxWidth * 0.04f
                        small -> maxWidth * 0.12f
                        else -> maxWidth * 0.15f
                    }

                    // The stage: everything lit at rest, drifting together.
                    Box(
                        Modifier
                            .fillMaxSize()
                            .absolutePadding(insets.left, insets.top, insets.right, insets.bottom)
                            .graphicsLayer {
                                translationX = dx.dp.toPx()
                                translationY = dy.dp.toPx()
                            },
                    ) {
                        val top: @Composable (Modifier) -> Unit = { m ->
                            Column(
                                horizontalAlignment = Alignment.CenterHorizontally,
                                verticalArrangement = Arrangement.spacedBy(if (landscape) 12.dp else 14.dp),
                                modifier = m
                                    .onPlaced { topY = it.positionInParent().y }
                                    .onSizeChanged { topBlock = it }
                                    .graphicsLayer {
                                        transformOrigin = TransformOrigin(0.5f, 0f)
                                        scaleX = scale
                                        scaleY = scale
                                        translationY = lift
                                    },
                            ) {
                                DeskTime(
                                    minute = minute,
                                    size = clockDp,
                                    face = face,
                                    h12 = h12,
                                    seconds = seconds,
                                    stacked = stacked,
                                    night = night,
                                )
                                if (style.date) DeskDate(minute, night, Modifier.padding(top = 6.dp))
                                DeskStatus(
                                    device = device,
                                    battery = battery?.takeIf { style.battery },
                                    limits = limits,
                                    reached = reached,
                                    night = night,
                                )
                                if (reached != null && reached != dismissedAlert) {
                                    LimitPill(
                                        reached = reached,
                                        level = battery?.level?.toInt() ?: 0,
                                        night = night,
                                        onDismiss = { dismissedAlert = reached },
                                    )
                                }
                                notice?.let { text ->
                                    DeskNoticePill(text = text, night = night, onDismiss = { notice = null })
                                }
                            }
                        }
                        if (landscape) {
                            Row(Modifier.fillMaxSize(), verticalAlignment = Alignment.CenterVertically) {
                                top(Modifier.fillMaxWidth(topFraction))
                                if (hasMedia && summary != null) {
                                    NowPlayingStrip(
                                        title = summary.title,
                                        subtitle = summary.subtitle,
                                        artwork = summary.artwork,
                                        playing = summary.playing,
                                        landscape = true,
                                        night = night,
                                        onClick = {
                                            touch()
                                            awake = true
                                        },
                                        modifier = Modifier
                                            .weight(1f)
                                            .padding(start = 8.dp)
                                            .alpha(stripAlpha),
                                        enabled = !awake,
                                    )
                                }
                            }
                        } else {
                            top(Modifier.fillMaxWidth().padding(top = topGap))
                            if (hasMedia && summary != null) {
                                NowPlayingStrip(
                                    title = summary.title,
                                    subtitle = summary.subtitle,
                                    artwork = summary.artwork,
                                    playing = summary.playing,
                                    landscape = false,
                                    night = night,
                                    onClick = {
                                        touch()
                                        awake = true
                                    },
                                    modifier = Modifier
                                        .align(Alignment.BottomCenter)
                                        .fillMaxWidth()
                                        .padding(start = 8.dp, end = 8.dp, bottom = 10.dp)
                                        .alpha(stripAlpha),
                                    enabled = !awake,
                                )
                            }
                        }
                    }

                    DeskTrayHost(
                        visible = awake && !customizing,
                        device = device,
                        core = core,
                        summary = summary,
                        deckState = deckState,
                        showPlayer = style.media,
                        night = night,
                        landscape = landscape,
                        small = small,
                        insets = insets,
                        onTouch = touch,
                        onHolding = { holding = it },
                        onHeight = { trayHeight = it.toFloat() },
                        onNight = {
                            session.nightByHand = !night
                            touch()
                        },
                        onCustomize = {
                            customizing = true
                            awake = false
                        },
                        onExit = onBack,
                        onRemote = { goToPage(DeskPage.Remote) },
                        onDeck = { goToPage(DeskPage.Deck) },
                        lockAction = lockAction,
                        onUnlock = {
                            core.unlockPc(device.id) { reason -> notice = reason }
                        },
                        onLocked = { awake = false },
                        modifier = Modifier.align(Alignment.BottomCenter),
                    )

                    DeskCustomize(
                        visible = customizing,
                        style = style,
                        onStyle = { next ->
                            style = next
                            next.save(context)
                        },
                        limits = limits,
                        onLimits = { BatteryLimits.save(context, it) },
                        landscape = landscape,
                        onDismiss = { customizing = false },
                    )
                }

                DeskPage.Deck -> Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(MaterialTheme.colorScheme.background)
                        .absolutePadding(
                            left = cutoutLeft,
                            top = pageTopClearance,
                            right = cutoutRight,
                            bottom = cutoutBottom,
                        ),
                ) {
                    DeckScreen(
                        device = device,
                        core = core,
                        onBack = { goToPage(DeskPage.Clock) },
                        embeddedInDesk = true,
                        onBusyChange = { deckBusy = it },
                        onSwipeLockChange = { deckSwipeLock = it },
                        modifier = Modifier.fillMaxSize(),
                    )
                }

                DeskPage.Remote -> Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(MaterialTheme.colorScheme.background)
                        .absolutePadding(
                            left = cutoutLeft,
                            top = pageTopClearance,
                            right = cutoutRight,
                            bottom = cutoutBottom,
                        ),
                ) {
                    RemoteScreen(
                        device = device,
                        core = core,
                        sensitivity = touchpadSensitivity,
                        onBack = { goToPage(DeskPage.Clock) },
                        initialMode = RemoteMode.Touchpad,
                        defaultResolution = defaultScreenResolution,
                        defaultFrameRate = defaultScreenFrameRate,
                        embeddedInDesk = true,
                        pageActive = settled && currentPage == DeskPage.Remote,
                        onOpenScreenOverlay = { onOpenRemote(RemoteMode.Screen) },
                        onOpenGamepadOverlay = onOpenGamepad,
                        onBusyChange = { remoteBusy = it },
                        onSwipeLockChange = { remoteSwipeLock = it },
                        modifier = Modifier.fillMaxSize(),
                    )
                }
            }
        }

        if (pages.size > 1) {
            val drifting = currentPage == DeskPage.Clock && !pagerState.isScrollInProgress
            val indicatorAlpha by animateFloatAsState(
                targetValue = when {
                    customizing -> 0f
                    currentPage != DeskPage.Clock -> if (night) 0.65f else 0.85f
                    awake || pagerState.isScrollInProgress -> 0.85f
                    night -> 0.14f
                    else -> 0.28f
                },
                animationSpec = tween(if (reduced) 0 else 280),
                label = "indicatorAlpha",
            )
            AnimatedVisibility(
                visible = !customizing,
                enter = fadeIn(tween(if (reduced) 0 else 200)),
                exit = fadeOut(tween(if (reduced) 0 else 150)),
                modifier = Modifier
                    .align(Alignment.TopCenter)
                    .padding(top = indicatorTop)
                    .graphicsLayer {
                        if (drifting) {
                            translationX = dx.dp.toPx()
                            translationY = dy.dp.toPx()
                        }
                    }
                    .alpha(indicatorAlpha),
            ) {
                DeskPageIndicator(
                    pages = pages,
                    currentPage = currentPage,
                    night = night,
                    onSelect = ::goToPage,
                )
            }
        }
    }
}

/** Calm page dots along the top edge: small, understated, tappable, and TalkBack-friendly (#1356). */
@Composable
private fun DeskPageIndicator(
    pages: List<DeskPage>,
    currentPage: DeskPage,
    night: Boolean,
    onSelect: (DeskPage) -> Unit,
) {
    val look = LocalDeskLook.current
    val reduced = LocalReducedMotion.current
    val colors = MaterialTheme.colorScheme
    val shape = if (look.graphite) RoundedCornerShape(1.dp) else CircleShape
    val height = if (look.graphite) 2.dp else 4.dp
    Row(
        horizontalArrangement = Arrangement.spacedBy(2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        pages.forEach { page ->
            val active = page == currentPage
            val width by animateDpAsState(
                targetValue = when {
                    !active -> 5.dp
                    look.graphite -> 16.dp
                    else -> 18.dp
                },
                animationSpec = tween(if (reduced) 0 else 220, easing = FastOutSlowInEasing),
                label = "pageDotWidth",
            )
            val label = stringResource(
                when (page) {
                    DeskPage.Clock -> R.string.action_desk_pc
                    DeskPage.Deck -> R.string.action_deck_pc
                    DeskPage.Remote -> R.string.desk_remote
                },
            )
            val color = when {
                active && (look.graphite || night) -> colors.onSurface
                active -> colors.primary
                else -> colors.onSurfaceVariant.copy(alpha = 0.45f)
            }
            Box(
                contentAlignment = Alignment.Center,
                modifier = Modifier
                    .clickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        role = Role.Tab,
                        onClickLabel = label,
                        onClick = { onSelect(page) },
                    )
                    .semantics {
                        contentDescription = label
                        selected = active
                    }
                    .padding(horizontal = 5.dp, vertical = 6.dp),
            ) {
                Box(
                    Modifier
                        .width(width)
                        .height(height)
                        .clip(shape)
                        .background(color),
                )
            }
        }
    }
}

/** A calm temporary message on the clock page (for example, why the PC refused to unlock). */
@Composable
private fun DeskNoticePill(text: String, night: Boolean, onDismiss: () -> Unit) {
    val look = LocalDeskLook.current
    val colors = MaterialTheme.colorScheme
    val shape = if (look.graphite) RoundedCornerShape(3.dp) else RoundedCornerShape(20.dp)
    val dismiss = stringResource(R.string.action_dismiss)
    val alpha by animateFloatAsState(if (night) 0.55f else 0.95f, tween(400), label = "noticeAlpha")
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        modifier = Modifier
            .alpha(alpha)
            .padding(horizontal = 16.dp)
            .heightIn(min = 44.dp)
            .clip(shape)
            .background(if (look.graphite) Color.Transparent else colors.surfaceContainerHigh)
            .then(if (look.graphite) Modifier.border(1.dp, colors.outlineVariant, shape) else Modifier)
            .clickable(onClickLabel = dismiss, role = Role.Button, onClick = onDismiss)
            .padding(horizontal = 14.dp, vertical = 8.dp),
    ) {
        Text(
            text = text,
            style = TextStyle(fontFamily = look.fonts.sans, fontSize = 13.5.sp, fontWeight = FontWeight.Medium),
            color = colors.onSurface,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** The safe insets, with room for the drift: clear of the camera hole and the rounded corners at full drift. */
@Composable
private fun rememberDeskInsets(): DeskInsets {
    val cutout = WindowInsets.displayCutout.asPaddingValues()
    val direction = LocalLayoutDirection.current
    fun edge(cutoutSide: Dp): Dp = max(EDGE, if (cutoutSide > 0.dp) cutoutSide + DeskDrift.X_DP.dp + 4.dp else 0.dp)
    return DeskInsets(
        left = edge(cutout.calculateLeftPadding(direction)),
        top = edge(cutout.calculateTopPadding()),
        right = edge(cutout.calculateRightPadding(direction)),
        bottom = edge(cutout.calculateBottomPadding()),
    )
}

private val EDGE = 24.dp

@Immutable
internal data class DeskInsets(val left: Dp, val top: Dp, val right: Dp, val bottom: Dp)

/** The phone's own battery, kept up to date while Desk clock is shown (also with NectarLink's service off). */
@Composable
private fun rememberPhoneBattery(): Battery? {
    val context = LocalContext.current
    var battery by remember { mutableStateOf<Battery?>(null) }
    DisposableEffect(context) {
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                battery = batteryFrom(context, intent)
            }
        }
        // Sticky: registering also delivers the current state.
        val current = ContextCompat.registerReceiver(
            context,
            receiver,
            IntentFilter(Intent.ACTION_BATTERY_CHANGED),
            ContextCompat.RECEIVER_NOT_EXPORTED,
        )
        if (current != null) battery = batteryFrom(context, current)
        onDispose { runCatching { context.unregisterReceiver(receiver) } }
    }
    return battery
}

/**
 * Whether the room is dark, from the light sensor, while [enabled] and the screen is started; false without a sensor.
 * It starts from [lastDark], what it said before the clock was left for a moment.
 */
@Composable
private fun rememberDarkRoom(enabled: Boolean, lastDark: Boolean): Boolean {
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var reading by remember { mutableStateOf(lastDark) }
    var dark by remember { mutableStateOf(lastDark) }
    LaunchedEffect(enabled, lifecycle) {
        val manager = context.getSystemService(SensorManager::class.java)
        val sensor = manager?.getDefaultSensor(Sensor.TYPE_LIGHT)
        if (!enabled || manager == null || sensor == null) {
            reading = false
            return@LaunchedEffect
        }
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            val listener = object : SensorEventListener {
                override fun onSensorChanged(event: SensorEvent) {
                    event.values.firstOrNull()?.let { reading = DeskNight.dark(reading, it) }
                }

                override fun onAccuracyChanged(sensor: Sensor, accuracy: Int) = Unit
            }
            manager.registerListener(listener, sensor, SensorManager.SENSOR_DELAY_NORMAL)
            try {
                awaitCancellation()
            } finally {
                manager.unregisterListener(listener)
            }
        }
    }
    // A change has to hold a moment, so a passing hand doesn't flip it.
    LaunchedEffect(reading) {
        if (reading != dark) {
            delay(DeskNight.SETTLE_MS)
            dark = reading
        }
    }
    return dark
}

/** Sets the window's brightness while shown: [value] from 0 to 1, or null for the system's own. */
@Composable
private fun WindowBrightness(value: Float?) {
    val window = LocalActivity.current?.window
    DisposableEffect(window, value) {
        if (window == null) return@DisposableEffect onDispose {}
        val before = window.attributes.screenBrightness
        window.attributes = window.attributes.apply {
            screenBrightness = value ?: WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE
        }
        onDispose {
            window.attributes = window.attributes.apply { screenBrightness = before }
        }
    }
}

/** The time, as wide as the screen allows: tabular digits, a soft colon, a quiet AM/PM. Changed digits ease in. */
@Composable
private fun DeskTime(
    minute: Long,
    size: Dp,
    face: DeskStyle.Face,
    h12: Boolean,
    seconds: Boolean,
    stacked: Boolean,
    night: Boolean,
) {
    val look = LocalDeskLook.current
    val reduced = LocalReducedMotion.current
    val locale = LocalLocale.current.platformLocale
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var second by remember { mutableLongStateOf(System.currentTimeMillis() / 1_000L) }
    if (seconds) {
        LaunchedEffect(lifecycle) {
            lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
                while (true) {
                    val now = System.currentTimeMillis()
                    second = now / 1_000L
                    delay((1_000L - now % 1_000L).coerceIn(100L, 1_000L))
                }
            }
        }
    }
    val formats = remember(locale, h12) { TimeFormats(locale, h12) }
    val at = Date(minute * 60_000L)
    val ink by animateFloatAsState(if (night) 0.42f else 1f, tween(1_400), label = "clockInk")
    val color = MaterialTheme.colorScheme.onSurface.copy(alpha = ink).compositeOver(Color.Black)
    val fontSize = with(LocalDensity.current) { size.toSp() }
    val digits = TextStyle(
        fontFamily = look.fonts.of(face),
        fontWeight = if (face == DeskStyle.Face.Sans) FontWeight.Light else FontWeight.Normal,
        fontSize = fontSize,
        lineHeight = fontSize * if (face == DeskStyle.Face.Serif) 0.86f else 0.92f,
        letterSpacing = when (face) {
            DeskStyle.Face.Sans -> (-0.035).em
            DeskStyle.Face.Mono -> (-0.06).em
            DeskStyle.Face.Serif -> (-0.02).em
        },
        fontFeatureSettings = "tnum",
        color = color,
        platformStyle = PlatformTextStyle(includeFontPadding = false),
        lineHeightStyle = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.Both),
    )
    val small = TextStyle(
        fontFamily = look.fonts.sans,
        fontWeight = FontWeight.Medium,
        fontSize = fontSize * 0.22f,
        color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = if (night) 0.35f else 0.7f),
        letterSpacing = 0.02.em,
    )
    val amPm = if (h12) formats.amPm.format(at) else ""
    val spoken = formats.spoken.format(at)
    Box(Modifier.clearAndSetSemantics { contentDescription = spoken }) {
        if (stacked) {
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Digits(formats.hours.format(at), digits, reduced)
                Digits(formats.minutes.format(at), digits, reduced)
                if (amPm.isNotEmpty()) Text(amPm, style = small, modifier = Modifier.padding(top = 6.dp))
            }
        } else {
            Row(verticalAlignment = Alignment.Bottom) {
                if (amPm.isNotEmpty() && formats.amPmFirst) {
                    Text(amPm, style = small, modifier = Modifier.padding(end = 8.dp, bottom = size * 0.12f))
                }
                Digits(formats.time.format(at), digits, reduced)
                if (amPm.isNotEmpty() && !formats.amPmFirst) {
                    Text(amPm, style = small, modifier = Modifier.padding(start = 8.dp, bottom = size * 0.12f))
                }
                if (seconds) {
                    Text(
                        formats.seconds.format(Date(second * 1_000L)),
                        style = small.copy(fontFeatureSettings = "tnum"),
                        modifier = Modifier.padding(start = 8.dp, bottom = size * 0.12f),
                    )
                }
            }
        }
    }
}

/** Each character on its own, so only a digit that changes eases in. */
@Composable
private fun Digits(text: String, style: TextStyle, reduced: Boolean) {
    Row {
        text.forEachIndexed { index, char ->
            key(index) {
                AnimatedContent(
                    targetState = char,
                    transitionSpec = {
                        if (reduced) {
                            fadeIn(tween(120)) togetherWith fadeOut(tween(120))
                        } else {
                            (fadeIn(tween(500)) + slideInVertically(tween(500)) { it / 16 }) togetherWith fadeOut(tween(200))
                        }
                    },
                    label = "digit",
                ) { c ->
                    val colon = !c.isLetterOrDigit()
                    Text(
                        c.toString(),
                        style = style,
                        modifier = if (colon) Modifier.alpha(0.62f) else Modifier,
                    )
                }
            }
        }
    }
}

/** The patterns for the time in [locale]: the system's 12 or 24 hours, AM/PM apart so it can be small. */
private class TimeFormats(locale: Locale, h12: Boolean) {
    private val best = DateFormat.getBestDateTimePattern(locale, if (h12) "hmm" else "Hmm")
    val amPmFirst = h12 && best.trimStart().startsWith("a")
    val time = SimpleDateFormat(best.replace(Regex("\\s*a\\s*"), " ").trim(), locale)
    val hours = SimpleDateFormat(if (h12) "h" else "HH", locale)
    val minutes = SimpleDateFormat("mm", locale)
    val seconds = SimpleDateFormat("ss", locale)
    val amPm = SimpleDateFormat("a", locale)
    val spoken = SimpleDateFormat(best, locale)
}

@Composable
private fun DeskDate(minute: Long, night: Boolean, modifier: Modifier = Modifier) {
    val look = LocalDeskLook.current
    val locale = LocalLocale.current.platformLocale
    val format = remember(locale) { SimpleDateFormat(DateFormat.getBestDateTimePattern(locale, "EEEMMMd"), locale) }
    val text = remember(minute, format) { format.format(Date(minute * 60_000L)) }
    val alpha by animateFloatAsState(if (night) 0.45f else 0.8f, tween(1_400), label = "dateAlpha")
    Text(
        look.caps(text, locale),
        style = if (look.graphite) {
            TextStyle(fontFamily = look.fonts.mono, fontSize = 12.sp, letterSpacing = 0.14.em)
        } else {
            TextStyle(fontFamily = look.fonts.sans, fontSize = 17.sp, fontWeight = FontWeight.Medium)
        },
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        maxLines = 1,
        modifier = modifier.alpha(alpha),
    )
}

/** One quiet line: the phone's battery (to its limit, or Android's time to full) and the PC. Never a ping time. */
@Composable
private fun DeskStatus(
    device: Device,
    battery: Battery?,
    limits: BatteryLimits,
    reached: BatteryLimits.Reached?,
    night: Boolean,
) {
    val look = LocalDeskLook.current
    val locale = LocalLocale.current.platformLocale
    val colors = MaterialTheme.colorScheme
    val alpha by animateFloatAsState(if (night) 0.45f else 1f, tween(1_400), label = "statusAlpha")
    val text = look.label(15.sp, FontWeight.Medium).copy(fontFeatureSettings = "tnum")
    val strong = text.copy(fontWeight = if (look.graphite) FontWeight.Bold else FontWeight.SemiBold, color = colors.onSurface)
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        modifier = Modifier.alpha(alpha),
    ) {
        if (battery != null) {
            val level = battery.level.toInt()
            val charging = battery.charging || battery.plugged != null
            val tone = when (reached) {
                BatteryLimits.Reached.Unplug -> colors.primary
                BatteryLimits.Reached.PlugIn -> look.warning
                BatteryLimits.Reached.Critical -> colors.error
                null -> null
            }
            val soft = when {
                !battery.charging || reached != null -> null
                else -> limits.unplugAt?.let { stringResource(R.string.desk_to_limit, it) }
                    ?: battery.fullIn?.toInt()?.let { fullIn(it) }
            }
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Icon(
                    painterResource(if (charging) NectarIcons.Bolt else NectarIcons.BatteryFull),
                    contentDescription = null,
                    tint = tone ?: if (charging) colors.primary else colors.onSurfaceVariant,
                    modifier = Modifier.size(18.dp),
                )
                Text(stringResource(R.string.desk_level, level), style = strong.copy(color = tone ?: colors.onSurface))
                if (soft != null) {
                    Text(look.caps(soft, locale), style = text, color = colors.onSurfaceVariant.copy(alpha = 0.75f), maxLines = 1)
                }
            }
            Box(Modifier.size(3.dp).clip(CircleShape).background(colors.onSurfaceVariant.copy(alpha = 0.5f)))
        }
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            modifier = Modifier.weight(1f, fill = false),
        ) {
            Box(
                Modifier
                    .size(7.dp)
                    .clip(CircleShape)
                    .background(if (device.online) colors.primary else colors.outline.copy(alpha = 0.55f)),
            )
            Text(
                look.caps(device.name, locale),
                style = text,
                color = colors.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
            val after = if (device.online) {
                device.battery?.let { stringResource(R.string.desk_level, it.level.toInt()) }
            } else {
                stringResource(R.string.home_device_status_offline)
            }
            if (after != null) {
                Text(look.caps(after, locale), style = text, color = colors.onSurfaceVariant.copy(alpha = 0.75f), maxLines = 1)
            }
        }
    }
}

@Composable
private fun fullIn(minutes: Int): String = when {
    minutes < 60 -> stringResource(R.string.desk_full_in_minutes, minutes)
    minutes % 60 == 0 -> stringResource(R.string.desk_full_in_hours, minutes / 60)
    else -> stringResource(R.string.desk_full_in_hours_minutes, minutes / 60, minutes % 60)
}

/**
 * The limit alert: one calm pill, never a dialog, toned by meaning. At the upper limit
 * it's done (the theme's own container color); the lower limit is a warning, and 10%
 * and under an error. Never green. A tap puts it away until the battery moves on.
 */
@Composable
private fun LimitPill(reached: BatteryLimits.Reached, level: Int, night: Boolean, onDismiss: () -> Unit) {
    val look = LocalDeskLook.current
    val locale = LocalLocale.current.platformLocale
    val colors = MaterialTheme.colorScheme
    val (ink, fill) = when (reached) {
        BatteryLimits.Reached.Unplug ->
            if (look.graphite) colors.onSurface to Color.Transparent else colors.onPrimaryContainer to colors.primaryContainer
        BatteryLimits.Reached.PlugIn -> look.warning to look.warning.copy(alpha = 0.18f).compositeOver(Color.Black)
        BatteryLimits.Reached.Critical -> colors.error to colors.error.copy(alpha = 0.16f).compositeOver(Color.Black)
    }
    val label = stringResource(if (reached == BatteryLimits.Reached.Unplug) R.string.desk_alert_unplug else R.string.desk_alert_plug_in)
    val dismiss = stringResource(R.string.action_dismiss)
    val described = stringResource(R.string.desk_alert_description, label, level)
    val shape = if (look.graphite) RoundedCornerShape(3.dp) else RoundedCornerShape(24.dp)
    val alpha by animateFloatAsState(if (night) 0.5f else 1f, tween(1_400), label = "pillAlpha")
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        modifier = Modifier
            .alpha(alpha)
            .heightIn(min = 48.dp)
            .clip(shape)
            .background(if (look.graphite) Color.Transparent else fill)
            .then(if (look.graphite) Modifier.border(1.dp, ink, shape) else Modifier)
            .clickable(onClickLabel = dismiss, role = Role.Button, onClick = onDismiss)
            .clearAndSetSemantics {
                contentDescription = described
                role = Role.Button
                onClick(label = dismiss) {
                    onDismiss()
                    true
                }
            }
            .padding(horizontal = 14.dp),
    ) {
        Icon(
            painterResource(if (reached == BatteryLimits.Reached.Unplug) NectarIcons.Power else NectarIcons.Bolt),
            contentDescription = null,
            tint = ink,
            modifier = Modifier.size(20.dp),
        )
        val style = look.label(15.sp).copy(color = ink)
        Text(look.caps(label, locale), style = style, maxLines = 1)
        Box(Modifier.size(3.dp).clip(CircleShape).background(ink.copy(alpha = 0.5f)))
        Text(
            stringResource(R.string.desk_level, level),
            style = style.copy(fontWeight = FontWeight.Bold, fontFeatureSettings = "tnum"),
            maxLines = 1,
        )
        Icon(
            painterResource(NectarIcons.Close),
            contentDescription = null,
            tint = ink.copy(alpha = 0.65f),
            modifier = Modifier.padding(start = 4.dp).size(16.dp),
        )
    }
}

/** What the PC plays, at rest: art, title, artist. No buttons; a tap brings up the tray. */
@Composable
private fun NowPlayingStrip(
    title: String,
    subtitle: String,
    artwork: android.graphics.Bitmap?,
    playing: Boolean,
    landscape: Boolean,
    night: Boolean,
    onClick: () -> Unit,
    enabled: Boolean,
    modifier: Modifier = Modifier,
) {
    val look = LocalDeskLook.current
    val colors = MaterialTheme.colorScheme
    val artSize = if (landscape) 96.dp else 44.dp
    val content: @Composable RowScope.() -> Unit = {
        if (!night) DeskArt(artwork, artSize)
        Column(Modifier.weight(1f, fill = false)) {
            Text(
                title,
                style = if (look.graphite) {
                    TextStyle(fontFamily = look.fonts.serif, fontSize = if (landscape) 21.sp else 18.sp)
                } else {
                    TextStyle(fontFamily = look.fonts.sans, fontWeight = FontWeight.SemiBold, fontSize = if (landscape) 18.sp else 15.sp)
                },
                color = colors.onSurface,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (subtitle.isNotBlank()) {
                Text(
                    subtitle,
                    style = TextStyle(fontFamily = look.fonts.sans, fontSize = 13.5.sp),
                    color = colors.onSurfaceVariant.copy(alpha = 0.8f),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        if (!playing) {
            Icon(
                painterResource(NectarIcons.Pause),
                contentDescription = null,
                tint = colors.onSurfaceVariant.copy(alpha = 0.7f),
                modifier = Modifier.size(18.dp),
            )
        }
    }
    val tap = Modifier.clickable(
        enabled = enabled,
        interactionSource = remember { MutableInteractionSource() },
        indication = null,
        onClickLabel = stringResource(R.string.desk_show_controls),
        onClick = onClick,
    )
    if (landscape) {
        Column(verticalArrangement = Arrangement.spacedBy(14.dp), modifier = modifier.then(tap)) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                content = content,
            )
        }
    } else {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            modifier = modifier.heightIn(min = 48.dp).then(tap),
            content = content,
        )
    }
}

/** The song's art, or a soft tile with a note when there's none. */
@Composable
internal fun DeskArt(artwork: android.graphics.Bitmap?, size: Dp) {
    val look = LocalDeskLook.current
    val colors = MaterialTheme.colorScheme
    val shape = if (look.graphite) RoundedCornerShape(3.dp) else RoundedCornerShape(size * 0.22f)
    val bitmap = remember(artwork) { artwork?.asImageBitmap() }
    if (bitmap != null) {
        Image(
            bitmap = bitmap,
            contentDescription = null,
            contentScale = ContentScale.Crop,
            modifier = Modifier.size(size).clip(shape),
        )
    } else {
        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier
                .size(size)
                .clip(shape)
                .background(
                    if (look.graphite) {
                        Brush.verticalGradient(listOf(colors.surfaceContainerHighest, colors.surfaceContainerHighest))
                    } else {
                        Brush.radialGradient(
                            listOf(
                                colors.primary.copy(alpha = 0.55f).compositeOver(Color(0xFF2A2A2A)),
                                colors.primary.copy(alpha = 0.10f).compositeOver(Color(0xFF0B0B0B)),
                            ),
                        )
                    },
                ),
        ) {
            Icon(
                painterResource(NectarIcons.Music),
                contentDescription = null,
                tint = if (look.graphite) colors.onSurfaceVariant else colors.onPrimaryContainer.copy(alpha = 0.8f),
                modifier = Modifier.size(if (size > 60.dp) 32.dp else 22.dp),
            )
        }
    }
}
