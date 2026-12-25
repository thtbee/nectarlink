// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.webcam

import android.Manifest
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ScaffoldDefaults
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.kit.Button
import app.nectarlink.android.ui.kit.FilledTonalButton
import app.nectarlink.android.ui.kit.segmentShape
import app.nectarlink.android.ui.rememberPermissionRequest
import app.nectarlink.android.ui.detached
import app.nectarlink.android.ui.icons.NectarIconSize
import app.nectarlink.android.ui.icons.NectarIcons
import app.nectarlink.android.ui.kit.ToolTitle
import app.nectarlink.android.ui.remote.PcMirrorView
import app.nectarlink.android.ui.remote.VIDEO_BACKDROP
import app.nectarlink.android.ui.theme.CoversBackdrop
import app.nectarlink.android.webcam.WebcamService

@Composable
fun WebcamScreen(
    device: Device,
    core: Core,
    autoStart: Boolean = false,
    initialHeight: Int? = null,
    initialCamera: String? = null,
    onAutoStartConsumed: () -> Unit = {},
    onAccessChanged: () -> Unit = {},
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val session by WebcamService.session.collectAsStateWithLifecycle()

    // Keep the phone's screen on while it streams to this PC.
    app.nectarlink.android.ui.KeepScreenOn(session.active && session.pcId == device.id)

    var hasCameraPermission by remember { mutableStateOf(WebcamService.hasPermission(context)) }
    var startAfterGrant by remember { mutableStateOf(false) }
    val askCamera = rememberPermissionRequest { grants ->
        val granted = grants[Manifest.permission.CAMERA] == true
        hasCameraPermission = WebcamService.hasPermission(context)
        WebcamService.refreshCapabilities(context)
        onAccessChanged()
        if (granted && startAfterGrant) {
            startAfterGrant = false
            WebcamService.start(
                context = context,
                pcId = device.id,
                height = initialHeight ?: session.height,
                camera = initialCamera ?: session.camera,
            )
        } else {
            // No: a PC that asked stops waiting.
            if (!granted && startAfterGrant) core.webcamNotStarted(device.id)
            startAfterGrant = false
        }
    }

    LaunchedEffect(initialHeight, initialCamera) {
        if (initialCamera != null) {
            WebcamService.setCamera(initialCamera, context)
        } else {
            WebcamService.refreshCapabilities(context)
        }
        if (initialHeight != null) WebcamService.setResolutionHeight(initialHeight)
    }

    LaunchedEffect(autoStart, hasCameraPermission, device.online) {
        if (autoStart) {
            onAutoStartConsumed()
            if (hasCameraPermission && device.online) {
                WebcamService.start(
                    context = context,
                    pcId = device.id,
                    height = initialHeight ?: session.height,
                    camera = initialCamera ?: session.camera,
                )
            } else if (!hasCameraPermission) {
                startAfterGrant = true
                askCamera.askQuietly(Manifest.permission.CAMERA)
            }
        }
    }

    val previewView = remember { WebcamPreviewView(context, WebcamService::attachUiPreview) }
    val previewShape = MaterialTheme.shapes.extraLarge
    val previewDensity = LocalDensity.current
    val previewDirection = LocalLayoutDirection.current
    LifecycleStartEffect(previewView) {
        previewView.setPreviewVisible(true)
        onStopOrDispose { previewView.setPreviewVisible(false) }
    }

    val isStreamingHere = session.active && session.pcId == device.id

    // Which way the video goes: this phone's camera to the PC (as its webcam),
    // or the PC's webcam to this phone (`mirror.camera`), when the PC has one.
    val canViewPcCamera = !device.isAndroid && device.has("mirror.camera")
    var pcToPhone by rememberSaveable(device.id) { mutableStateOf(false) }
    val showPcCamera = canViewPcCamera && pcToPhone
    var viewingPcCamera by rememberSaveable(device.id) { mutableStateOf(false) }
    var pcCameraFullScreen by rememberSaveable(device.id) { mutableStateOf(false) }
    LaunchedEffect(showPcCamera, device.online) {
        if (!showPcCamera || !device.online) {
            viewingPcCamera = false
            pcCameraFullScreen = false
        }
    }
    val pcCameraOn = showPcCamera && viewingPcCamera
    // The screen keeps clear of the system bars; the PC's webcam in full screen goes under them.
    val barsClear = modifier.windowInsetsPadding(ScaffoldDefaults.contentWindowInsets)

    // PC -> phone: one pane whose viewer stays in place in and out of full screen, so
    // resizing the picture never stops the stream (which would end a one-time allow).
    if (showPcCamera) {
        CoversBackdrop(pcCameraOn && pcCameraFullScreen)
        BackHandler(enabled = pcCameraOn && pcCameraFullScreen) { pcCameraFullScreen = false }
        PcCameraPane(
            device = device,
            core = core,
            viewing = viewingPcCamera,
            fullScreen = pcCameraOn && pcCameraFullScreen,
            onViewingChange = { viewingPcCamera = it },
            onFullScreenChange = { pcCameraFullScreen = it },
            onBack = onBack,
            onPhoneToPc = { pcToPhone = false },
            modifier = if (pcCameraOn && pcCameraFullScreen) modifier else barsClear,
        )
        return
    }

    LazyColumn(
        modifier = barsClear.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        item { WebcamHeader(device, onBack) }

        if (canViewPcCamera) {
            item {
                DirectionSelector(pcToPhone = false, onChange = { toPhone ->
                    // One direction at a time: this phone's camera stops going to the PC.
                    if (toPhone && isStreamingHere) WebcamService.stop(context)
                    pcToPhone = toPhone
                })
            }
        }

        // Camera permission prompt card when CAMERA permission is not granted yet
        if (!hasCameraPermission) {
            item {
                Surface(
                    shape = MaterialTheme.shapes.extraLarge,
                    color = MaterialTheme.colorScheme.secondaryContainer,
                ) {
                    Column(Modifier.fillMaxWidth().padding(20.dp)) {
                        Text(
                            stringResource(R.string.webcam_permission_title),
                            style = MaterialTheme.typography.titleMedium,
                            color = MaterialTheme.colorScheme.onSecondaryContainer,
                        )
                        Spacer(Modifier.height(4.dp))
                        Text(
                            stringResource(R.string.webcam_permission_text, device.name),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSecondaryContainer,
                        )
                        Spacer(Modifier.height(12.dp))
                        Button(
                            onClick = {
                                startAfterGrant = device.online
                                askCamera.ask(Manifest.permission.CAMERA)
                            },
                        ) {
                            Text(stringResource(R.string.webcam_allow_camera))
                        }
                    }
                }
            }
        }

        // Offline notice
        if (!device.online) {
            item {
                Surface(
                    shape = MaterialTheme.shapes.large,
                    color = MaterialTheme.colorScheme.surfaceContainerHigh,
                ) {
                    Column(Modifier.fillMaxWidth().padding(16.dp)) {
                        Text(
                            stringResource(R.string.not_connected),
                            style = MaterialTheme.typography.titleSmall,
                        )
                        Spacer(Modifier.height(2.dp))
                        Text(
                            stringResource(R.string.webcam_offline_hint, device.name),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
        }

        // Live 16:9 camera preview box
        item {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .aspectRatio(16f / 9f)
                    .clip(MaterialTheme.shapes.extraLarge)
                    .background(VIDEO_BACKDROP),
                contentAlignment = Alignment.Center,
            ) {
                if (isStreamingHere && hasCameraPermission) {
                    AndroidView(
                        factory = { previewView.detached() },
                        update = { it.setPreviewShape(previewShape, previewDensity, previewDirection) },
                        modifier = Modifier.fillMaxSize(),
                    )
                } else {
                    Column(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        modifier = Modifier.padding(24.dp),
                    ) {
                        Text(
                            text = if (isStreamingHere && session.connecting) {
                                stringResource(R.string.webcam_status_connecting, device.name)
                            } else {
                                stringResource(R.string.webcam_status_ready, device.name)
                            },
                            style = MaterialTheme.typography.titleMedium,
                            color = Color.White,
                        )
                        Spacer(Modifier.height(6.dp))
                        Text(
                            text = stringResource(R.string.webcam_stream_spec, session.width, session.height, session.fps),
                            style = MaterialTheme.typography.bodySmall,
                            color = Color.White.copy(alpha = 0.72f),
                        )
                    }
                }

                // Overlay badge in top-left corner, once there's a picture: before that, large
                // text would run the two into each other.
                if (isStreamingHere && hasCameraPermission) Surface(
                    shape = MaterialTheme.shapes.medium,
                    color = Color.Black.copy(alpha = 0.58f),
                    contentColor = Color.White,
                    modifier = Modifier
                        .align(Alignment.TopStart)
                        .padding(12.dp),
                ) {
                    val camLabel = stringResource(
                        if (session.camera == "front") R.string.webcam_camera_front else R.string.webcam_camera_back,
                    )
                    Text(
                        text = if (isStreamingHere && !session.connecting) {
                            stringResource(
                                R.string.webcam_status_streaming_camera,
                                session.width,
                                session.height,
                                device.name,
                                camLabel,
                            )
                        } else {
                            stringResource(R.string.webcam_stream_camera_spec, session.width, session.height, camLabel)
                        },
                        style = MaterialTheme.typography.labelMedium,
                        modifier = Modifier.padding(horizontal = 10.dp, vertical = 6.dp),
                    )
                }
            }
        }

        // Controls Card: Start/Stop, Front/Back switch, Torch (when camera has flash), Resolution, Zoom
        item {
            Surface(
                shape = MaterialTheme.shapes.extraLarge,
                color = MaterialTheme.colorScheme.surfaceContainer,
                contentColor = MaterialTheme.colorScheme.onSurface,
            ) {
                Column(
                    modifier = Modifier.fillMaxWidth().padding(20.dp),
                    verticalArrangement = Arrangement.spacedBy(16.dp),
                ) {
                    // Start/Stop across the card, then the camera and torch side by side
                    // at the same height (the camera alone when there's no flash).
                    if (isStreamingHere) {
                        Button(
                            onClick = { WebcamService.stop(context) },
                            colors = ButtonDefaults.buttonColors(
                                containerColor = MaterialTheme.colorScheme.error,
                                contentColor = MaterialTheme.colorScheme.onError,
                            ),
                            modifier = Modifier.fillMaxWidth().heightIn(min = ControlHeight),
                        ) {
                            Text(stringResource(R.string.webcam_stop))
                        }
                    } else {
                        Button(
                            enabled = device.online,
                            onClick = {
                                if (!hasCameraPermission) {
                                    startAfterGrant = true
                                    askCamera.ask(Manifest.permission.CAMERA)
                                } else {
                                    WebcamService.start(
                                        context = context,
                                        pcId = device.id,
                                        height = session.height,
                                        camera = session.camera,
                                    )
                                }
                            },
                            modifier = Modifier.fillMaxWidth().heightIn(min = ControlHeight),
                        ) {
                            Text(stringResource(R.string.webcam_start))
                        }
                    }

                    Row(
                        modifier = Modifier.fillMaxWidth().height(IntrinsicSize.Min),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        CameraSwitch(
                            icon = NectarIcons.CameraSwitch,
                            label = stringResource(R.string.webcam_front_camera),
                            on = session.camera == "front",
                            onChange = { front -> WebcamService.setCamera(if (front) "front" else "back", context) },
                        )
                        if (session.hasFlash) {
                            CameraSwitch(
                                icon = NectarIcons.forTorch(session.torchOn),
                                label = stringResource(R.string.webcam_torch),
                                on = session.torchOn,
                                enabled = isStreamingHere,
                                onChange = { WebcamService.setTorch(it) },
                            )
                        }
                    }

                    HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)

                    // Resolution picker: 720p, 1080p, and 4K (when supported)
                    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Text(
                            stringResource(R.string.webcam_resolution_label),
                            style = MaterialTheme.typography.labelLarge,
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            val res720p = stringResource(R.string.webcam_res_720p)
                            val res1080p = stringResource(R.string.webcam_res_1080p)
                            val res4k = stringResource(R.string.webcam_res_4k)
                            val resolutions = buildList {
                                add(720 to res720p)
                                add(1080 to res1080p)
                                if (session.supports4k) add(2160 to res4k)
                            }
                            for ((h, label) in resolutions) {
                                FilterChip(
                                    selected = session.resolution == h,
                                    onClick = { WebcamService.setResolutionHeight(h) },
                                    label = { Text(label) },
                                )
                            }
                        }
                    }

                    // Zoom controls: presets + smooth high-contrast slider, for a camera that zooms
                    if (session.maxZoomRatio > session.minZoomRatio) Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        val zoomLabel = stringResource(
                            R.string.webcam_zoom_label,
                            session.zoomRatio,
                        )
                        Text(
                            zoomLabel,
                            style = MaterialTheme.typography.labelLarge,
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            FilterChip(
                                selected = kotlin.math.abs(session.zoomRatio - 1f) < 0.08f,
                                onClick = { WebcamService.setZoomRatio(1f) },
                                label = { Text(stringResource(R.string.webcam_zoom_preset, 1)) },
                            )
                            if (session.maxZoomRatio >= 2f) {
                                FilterChip(
                                    selected = kotlin.math.abs(session.zoomRatio - 2f) < 0.08f,
                                    onClick = { WebcamService.setZoomRatio(2f) },
                                    label = { Text(stringResource(R.string.webcam_zoom_preset, 2)) },
                                )
                            }
                            if (session.maxZoomRatio >= 4f) {
                                FilterChip(
                                    selected = kotlin.math.abs(session.zoomRatio - 4f) < 0.08f,
                                    onClick = { WebcamService.setZoomRatio(4f.coerceAtMost(session.maxZoomRatio)) },
                                    label = { Text(stringResource(R.string.webcam_zoom_preset, 4)) },
                                )
                            }
                        }
                        val minZ = session.minZoomRatio
                        val maxZ = session.maxZoomRatio.coerceAtLeast(minZ + 0.1f)
                        Slider(
                            value = session.zoomRatio.coerceIn(minZ, maxZ),
                            onValueChange = { WebcamService.setZoomRatio(it) },
                            valueRange = minZ..maxZ,
                            colors = SliderDefaults.colors(
                                thumbColor = MaterialTheme.colorScheme.primary,
                                activeTrackColor = MaterialTheme.colorScheme.primary,
                                inactiveTrackColor = MaterialTheme.colorScheme.secondaryContainer,
                                disabledThumbColor = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.6f),
                                disabledActiveTrackColor = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.45f),
                                disabledInactiveTrackColor = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.7f),
                            ),
                            modifier = Modifier.semantics { contentDescription = zoomLabel },
                        )
                    }
                }
            }
        }
    }
}

/** One of the camera's switches: short enough for one line in large text, and on or off at a glance. */
@Composable
private fun RowScope.CameraSwitch(
    icon: Int,
    label: String,
    on: Boolean,
    onChange: (Boolean) -> Unit,
    enabled: Boolean = true,
) {
    val colors = MaterialTheme.colorScheme
    Surface(
        checked = on,
        onCheckedChange = onChange,
        enabled = enabled,
        shape = MaterialTheme.shapes.large,
        color = if (on) colors.secondaryContainer else colors.surfaceContainerHighest,
        contentColor = (if (on) colors.onSecondaryContainer else colors.onSurface).copy(alpha = if (enabled) 1f else 0.5f),
        modifier = Modifier
            .weight(1f)
            .fillMaxHeight()
            .heightIn(min = ControlHeight)
            .semantics { role = Role.Switch },
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(painterResource(icon), contentDescription = null, modifier = Modifier.size(NectarIconSize.Md))
            Text(label, style = MaterialTheme.typography.labelLarge, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** Back, the PC's name and whether it's online. */
@Composable
private fun WebcamHeader(device: Device, onBack: () -> Unit) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconButton(onClick = onBack) {
            Icon(
                painter = painterResource(NectarIcons.Back),
                contentDescription = stringResource(R.string.action_back),
            )
        }
        Spacer(Modifier.width(4.dp))
        ToolTitle(
            tool = stringResource(R.string.action_webcam_pc),
            deviceName = device.name,
            online = device.online,
            modifier = Modifier.weight(1f),
        )
    }
}

/** Which way the video goes: this phone's camera to the PC, or the PC's webcam to this phone. */
@Composable
private fun DirectionSelector(pcToPhone: Boolean, onChange: (Boolean) -> Unit) {
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
        listOf(
            R.string.webcam_direction_phone_to_pc,
            R.string.webcam_direction_pc_to_phone,
        ).forEachIndexed { i, label ->
            SegmentedButton(
                selected = pcToPhone == (i == 1),
                onClick = { onChange(i == 1) },
                shape = segmentShape(i, 2),
                icon = {},
                modifier = Modifier.weight(1f),
            ) {
                Text(stringResource(label), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

/**
 * The PC's webcam on this phone: its video, then Start or Stop. In full screen only the video
 * shows, from the same viewer, so going in or out of full screen keeps the stream.
 */
@Composable
private fun PcCameraPane(
    device: Device,
    core: Core,
    viewing: Boolean,
    fullScreen: Boolean,
    onViewingChange: (Boolean) -> Unit,
    onFullScreenChange: (Boolean) -> Unit,
    onBack: () -> Unit,
    onPhoneToPc: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(
        modifier = modifier
            .fillMaxSize()
            .then(
                if (fullScreen) {
                    Modifier
                } else {
                    Modifier
                        .verticalScroll(rememberScrollState())
                        .padding(horizontal = 16.dp, vertical = 12.dp)
                },
            ),
        verticalArrangement = Arrangement.spacedBy(if (fullScreen) 0.dp else 16.dp),
    ) {
        if (!fullScreen) {
            WebcamHeader(device, onBack)
            DirectionSelector(pcToPhone = true, onChange = { if (!it) onPhoneToPc() })
            if (!device.online) {
                Surface(
                    shape = MaterialTheme.shapes.large,
                    color = MaterialTheme.colorScheme.surfaceContainerHigh,
                ) {
                    Text(
                        stringResource(R.string.not_connected),
                        style = MaterialTheme.typography.titleSmall,
                        modifier = Modifier.fillMaxWidth().padding(16.dp),
                    )
                }
            }
        }
        Box(
            modifier = if (fullScreen) {
                Modifier.fillMaxSize()
            } else {
                Modifier
                    .fillMaxWidth()
                    .aspectRatio(16f / 9f)
                    .clip(MaterialTheme.shapes.extraLarge)
                    .background(VIDEO_BACKDROP)
            },
            contentAlignment = Alignment.Center,
        ) {
            if (viewing) {
                PcMirrorView(
                    pcId = device.id,
                    pcName = device.name,
                    core = core,
                    camera = true,
                    isFullScreen = fullScreen,
                    onFullScreenChange = onFullScreenChange,
                    modifier = Modifier.fillMaxSize(),
                )
            } else {
                Column(
                    horizontalAlignment = Alignment.CenterHorizontally,
                    modifier = Modifier.padding(24.dp),
                ) {
                    Text(
                        stringResource(R.string.webcam_pc_camera_ready, device.name),
                        style = MaterialTheme.typography.titleMedium,
                        color = Color.White,
                        textAlign = TextAlign.Center,
                    )
                    Spacer(Modifier.height(6.dp))
                    Text(
                        stringResource(R.string.webcam_pc_camera_hint, device.name),
                        style = MaterialTheme.typography.bodySmall,
                        color = Color.White.copy(alpha = 0.72f),
                        textAlign = TextAlign.Center,
                    )
                }
            }
            if (!fullScreen) {
                Surface(
                    shape = MaterialTheme.shapes.medium,
                    color = Color.Black.copy(alpha = 0.58f),
                    contentColor = Color.White,
                    modifier = Modifier.align(Alignment.TopStart).padding(12.dp),
                ) {
                    Text(
                        stringResource(R.string.pc_mirror_camera),
                        style = MaterialTheme.typography.labelMedium,
                        modifier = Modifier.padding(horizontal = 10.dp, vertical = 6.dp),
                    )
                }
            }
        }
        if (!fullScreen) {
            Surface(
                shape = MaterialTheme.shapes.extraLarge,
                color = MaterialTheme.colorScheme.surfaceContainer,
                contentColor = MaterialTheme.colorScheme.onSurface,
            ) {
                Column(
                    modifier = Modifier.fillMaxWidth().padding(20.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    if (viewing) {
                        Button(
                            onClick = { onViewingChange(false) },
                            colors = ButtonDefaults.buttonColors(
                                containerColor = MaterialTheme.colorScheme.error,
                                contentColor = MaterialTheme.colorScheme.onError,
                            ),
                            modifier = Modifier.fillMaxWidth().heightIn(min = ControlHeight),
                        ) {
                            Text(stringResource(R.string.webcam_pc_camera_stop))
                        }
                        FilledTonalButton(
                            onClick = { onFullScreenChange(true) },
                            modifier = Modifier.fillMaxWidth().heightIn(min = ControlHeight),
                        ) {
                            Text(stringResource(R.string.pc_mirror_fullscreen))
                        }
                    } else {
                        Button(
                            enabled = device.online,
                            onClick = { onViewingChange(true) },
                            modifier = Modifier.fillMaxWidth().heightIn(min = ControlHeight),
                        ) {
                            Text(stringResource(R.string.webcam_pc_camera_start))
                        }
                    }
                }
            }
        }
    }
}

/** One height for the webcam's buttons, so they line up. */
private val ControlHeight = 52.dp
