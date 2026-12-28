// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.desk

import android.os.SystemClock
import android.text.format.DateFormat
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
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
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.absolutePadding
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.layout.positionInParent
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.max
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.Device
import app.nectarlink.android.notifications.BatteryLimits
import app.nectarlink.android.notifications.PhoneBatteryAlerts
import app.nectarlink.android.tasks.DeskTaskStore
import app.nectarlink.android.tasks.TaskReminderRules
import app.nectarlink.android.tasks.TaskReminders
import app.nectarlink.android.ui.deck.DeckScreen
import app.nectarlink.android.ui.rememberControlsTimeout
import app.nectarlink.android.ui.remote.RemoteMode
import app.nectarlink.android.ui.remote.RemoteScreen
import app.nectarlink.android.ui.remote.pages.VolumeButtons
import app.nectarlink.android.ui.theme.LocalReducedMotion
import java.time.ZoneId
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun DeskContent(
    device: Device,
    core: Core,
    session: DeskSession,
    settled: Boolean,
    touchpadSensitivity: Float,
    defaultScreenResolution: Int,
    defaultScreenFrameRate: Int,
    volumeKeyTick: Int,
    onOpenRemote: (RemoteMode) -> Unit,
    onOpenGamepad: () -> Unit,
    onVolumeButtons: (VolumeButtons?) -> Unit,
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
    // The to-do list (#1470): its sheet, and the task to open in it.
    val taskStore = remember(context) { DeskTaskStore.get(context) }
    val tasks by taskStore.tasks.collectAsStateWithLifecycle()
    var tasksOpen by remember { mutableStateOf(false) }
    var taskToEdit by remember { mutableStateOf<String?>(null) }
    val sheetOpen = customizing || tasksOpen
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

    fun openTasks(edit: String? = null) {
        taskToEdit = edit
        tasksOpen = true
        customizing = false
        awake = false
    }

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
        tasksOpen = false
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
            tasksOpen = false
        }
    }
    LaunchedEffect(settled) {
        if (settled) lastPageTouch = SystemClock.uptimeMillis()
    }
    LaunchedEffect(volumeKeyTick) {
        if (volumeKeyTick > 0) lastPageTouch = SystemClock.uptimeMillis()
    }
    LaunchedEffect(notice) {
        if (notice != null) {
            delay(4_000L)
            notice = null
        }
    }

    // The tray slips away 6 s after the last touch, never while the volume or Lock PC is held.
    val hideAfter = rememberControlsTimeout(DeskTray.HIDE_AFTER_MS)
    LaunchedEffect(awake, lastTouch, holding, sheetOpen, pointerDown, hideAfter) {
        if (!awake || sheetOpen || pointerDown) return@LaunchedEffect
        val wait = DeskTray.remaining(System.currentTimeMillis(), lastTouch, holding, hideAfter)
            ?: return@LaunchedEffect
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
            currentPage != DeskPage.Clock || awake || sheetOpen -> DeskNight.BRIGHTNESS_AWAKE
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
    LaunchedEffect(minute, style.clearTasksDaily) {
        if (style.clearTasksDaily) taskStore.clearDaily()
    }
    // On the clock a reminder comes with its minute, also where Android holds back the alarm.
    LaunchedEffect(minute) {
        val next = TaskReminderRules.next(taskStore.tasks.value, ZoneId.systemDefault())
        if (next != null && next <= System.currentTimeMillis()) TaskReminders.check(context, TaskReminderRules.Trigger.Check)
    }
    val reminder = tasks.firstOrNull { it.alerting }
    val (driftX, driftY) = DeskDrift.offset(minute)
    val driftSpec = tween<Float>(if (reduced) 0 else 1_600, easing = FastOutSlowInEasing)
    val dx by animateFloatAsState(driftX.toFloat(), driftSpec, label = "driftX")
    val dy by animateFloatAsState(driftY.toFloat(), driftSpec, label = "driftY")

    // The to-do list, once there's something on it. It keeps its place until it has faded for the night.
    val tasksWanted = style.tasks && !(night && style.tasksAtNight == DeskStyle.TasksAtNight.Hide)
    val tasksAlpha = animateFloatAsState(
        when {
            tasks.isEmpty() || !tasksWanted || awake -> 0f
            night -> 0.4f
            else -> 1f
        },
        tween(if (reduced) 120 else if (awake) 200 else 1_400),
        label = "tasksAlpha",
    )
    val tasksFading by remember { derivedStateOf { tasksAlpha.value > 0.01f } }
    val showTasks = tasks.isNotEmpty() && (tasksWanted || tasksFading)

    // What the PC plays.
    val summaries by core.pcMedia.summaries.collectAsStateWithLifecycle()
    val summary = summaries[device.id]?.takeIf { device.online && style.media }
    val deckState = device.deckState?.takeIf { device.online && style.media }
    val hasMedia = summary != null && summary.title.isNotBlank()
    val lockAction = DeskLock.action(device)

    val backAction = DeskPages.backAction(currentPage, customizing, awake, tasksOpen)
    BackHandler(enabled = backAction != DeskPages.BackAction.ExitDesk) {
        when (backAction) {
            DeskPages.BackAction.ReturnToClock -> goToPage(DeskPage.Clock)
            DeskPages.BackAction.CloseTasks -> tasksOpen = false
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
            userScrollEnabled = pages.size > 1 && !sheetOpen && !holding && !pageLocksSwipe,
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
                            enabled = !sheetOpen,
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
                        tasks = showTasks,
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
                    // In landscape, the time has the left 58% beside the song, a bit less beside the tasks; with the tray up it centers.
                    val topFraction by animateFloatAsState(
                        when {
                            !landscape || awake -> 1f
                            showTasks -> DeskTaskLayout.CLOCK_FRACTION
                            hasMedia -> 0.58f
                            else -> 1f
                        },
                        if (reduced) tween(120) else spring(dampingRatio = 0.77f, stiffness = 380f),
                        label = "topFraction",
                    )
                    val stripAlpha = animateFloatAsState(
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
                            }
                            // Behind a sheet, TalkBack finds only the sheet.
                            .then(if (sheetOpen) Modifier.clearAndSetSemantics {} else Modifier),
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
                                // Sideways with large text there's no height for the date and a reminder's buttons.
                                val roomForDate = reminder == null || !landscape || density.fontScale <= LARGE_TEXT
                                if (style.date && roomForDate) DeskDate(minute, night, Modifier.padding(top = 6.dp))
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
                                reminder?.let { task ->
                                    ReminderPill(
                                        task = task,
                                        minute = minute,
                                        night = night,
                                        onStop = { taskStore.answer(task.id) },
                                        onSnooze = { taskStore.snooze(task.id) },
                                        onDone = { taskStore.finish(task.id) },
                                    )
                                }
                                notice?.let { text ->
                                    DeskNoticePill(text = text, night = night, onDismiss = { notice = null })
                                }
                            }
                        }
                        val strip: @Composable (Boolean, Modifier) -> Unit = { wide, m ->
                            if (hasMedia && summary != null) {
                                NowPlayingStrip(
                                    title = summary.title,
                                    subtitle = summary.subtitle,
                                    artwork = summary.artwork,
                                    playing = summary.playing,
                                    landscape = wide,
                                    night = night,
                                    onClick = {
                                        touch()
                                        awake = true
                                    },
                                    modifier = m.fades(stripAlpha),
                                    enabled = !awake,
                                )
                            }
                        }
                        val list: @Composable (Modifier) -> Unit = { m ->
                            DeskTaskLines(
                                tasks = tasks,
                                minute = minute,
                                night = night,
                                media = hasMedia,
                                landscape = landscape,
                                enabled = !awake && tasksWanted,
                                onToggle = taskStore::toggle,
                                onOpen = { openTasks(it) },
                                modifier = m,
                            )
                        }
                        if (landscape) {
                            Row(Modifier.fillMaxSize(), verticalAlignment = Alignment.CenterVertically) {
                                top(Modifier.fillMaxWidth(topFraction))
                                if (showTasks) {
                                    // The tasks, clear of the page dots, over what plays.
                                    Column(Modifier.weight(1f).fillMaxHeight().padding(start = 16.dp, top = 16.dp)) {
                                        list(Modifier.weight(1f).fillMaxWidth().fades(tasksAlpha))
                                        if (hasMedia) {
                                            DeskRule(Modifier.fades(tasksAlpha))
                                            strip(false, Modifier.fillMaxWidth().padding(top = 12.dp))
                                        }
                                    }
                                } else {
                                    strip(true, Modifier.weight(1f).padding(start = 8.dp))
                                }
                            }
                        } else if (showTasks) {
                            Column(Modifier.fillMaxSize()) {
                                top(Modifier.fillMaxWidth().padding(top = topGap))
                                DeskRule(Modifier.padding(top = 20.dp, bottom = 8.dp).fades(tasksAlpha))
                                list(Modifier.weight(1f).fillMaxWidth().fades(tasksAlpha))
                                strip(false, Modifier.fillMaxWidth().padding(start = 8.dp, end = 8.dp, bottom = 10.dp))
                            }
                        } else {
                            top(Modifier.fillMaxWidth().padding(top = topGap))
                            strip(
                                false,
                                Modifier
                                    .align(Alignment.BottomCenter)
                                    .fillMaxWidth()
                                    .padding(start = 8.dp, end = 8.dp, bottom = 10.dp),
                            )
                        }
                    }

                    DeskTrayHost(
                        visible = awake && !sheetOpen,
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
                        onTasks = { openTasks() },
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
                        tasks = tasks,
                        onTasks = { openTasks() },
                        landscape = landscape,
                        onDismiss = { customizing = false },
                    )

                    DeskTasksSheet(
                        visible = tasksOpen,
                        store = taskStore,
                        minute = minute,
                        edit = taskToEdit,
                        landscape = landscape,
                        // Adding the first task is what turns the list on.
                        onFirst = {
                            if (!style.tasks) {
                                style = style.copy(tasks = true)
                                style.save(context)
                            }
                        },
                        onDismiss = { tasksOpen = false },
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
                        touchpadSensitivity = touchpadSensitivity,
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
                        onVolumeButtons = onVolumeButtons,
                        modifier = Modifier.fillMaxSize(),
                    )
                }
            }
        }

        if (pages.size > 1) {
            val drifting = currentPage == DeskPage.Clock && !pagerState.isScrollInProgress
            val indicatorAlpha = animateFloatAsState(
                targetValue = when {
                    sheetOpen -> 0f
                    currentPage != DeskPage.Clock -> if (night) 0.65f else 0.85f
                    awake || pagerState.isScrollInProgress -> 0.85f
                    night -> 0.14f
                    else -> 0.28f
                },
                animationSpec = tween(if (reduced) 0 else 280),
                label = "indicatorAlpha",
            )
            AnimatedVisibility(
                visible = !sheetOpen,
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
                    .fades(indicatorAlpha),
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

/** One faint line between the time and the tasks, or the tasks and what plays. */
@Composable
private fun DeskRule(modifier: Modifier) {
    Box(modifier.fillMaxWidth().height(1.dp).background(MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.5f)))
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
                contentAlignment = Alignment.TopCenter,
                modifier = Modifier
                    // Small dots, but room for a finger under them.
                    .sizeIn(minWidth = 40.dp, minHeight = 48.dp)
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
    val alpha = animateFloatAsState(if (night) 0.55f else 0.95f, tween(400), label = "noticeAlpha")
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        modifier = Modifier
            .fades(alpha)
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
            style = look.words.copy(fontFamily = look.fonts.sans, fontSize = 13.5.sp, fontWeight = FontWeight.Medium),
            color = colors.onSurface,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
