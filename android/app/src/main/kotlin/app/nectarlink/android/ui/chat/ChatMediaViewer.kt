// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.chat

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.graphics.Matrix
import android.media.ExifInterface
import android.net.Uri
import android.os.Build
import android.widget.MediaController
import android.widget.VideoView
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import app.nectarlink.android.R
import app.nectarlink.android.ui.home.openTimelineFile
import app.nectarlink.android.ui.home.shareTimelineFile
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** The longest side a picture is decoded at for the viewer, in pixels. */
private const val VIEWER_PX = 2560

/** How far a picture zooms in. */
private const val MAX_ZOOM = 5f

/** Where a double tap zooms to. */
private const val DOUBLE_TAP_ZOOM = 2.5f

/**
 * The chat's pictures over the whole screen (#766), starting at [startIndex]:
 * pinch or double tap to zoom, swipe to the next or previous one, and Share
 * or Open with at the top. Back closes it.
 */
@Composable
internal fun ChatPictureViewer(
    pictures: List<ChatAttachment>,
    startIndex: Int,
    deviceName: String,
    onDismiss: () -> Unit,
) {
    if (pictures.isEmpty()) return
    val pager = rememberPagerState(initialPage = startIndex.coerceIn(0, pictures.lastIndex)) { pictures.size }
    var zoomed by remember { mutableStateOf(false) }
    var barsShown by remember { mutableStateOf(true) }
    MediaDialog(onDismiss = onDismiss) {
        HorizontalPager(
            state = pager,
            key = { pictures[it].entryId },
            // A zoomed picture moves under the finger instead.
            userScrollEnabled = !zoomed,
            modifier = Modifier.fillMaxSize(),
        ) { page ->
            ZoomablePicture(
                picture = pictures[page],
                current = page == pager.currentPage,
                onZoomed = { if (page == pager.currentPage) zoomed = it },
                onTap = { barsShown = !barsShown },
            )
        }
        val shown = pictures[pager.currentPage.coerceIn(0, pictures.lastIndex)]
        if (barsShown) {
            MediaBar(
                attachment = shown,
                caption = viewerCaption(pager.currentPage, pictures.size, shown, deviceName),
                onBack = onDismiss,
            )
        }
    }
}

/** "2 of 5", and who sent it, under the picture's name. */
@Composable
private fun viewerCaption(index: Int, count: Int, attachment: ChatAttachment, deviceName: String): String {
    val parts = mutableListOf<String>()
    if (count > 1) parts += stringResource(R.string.chat_viewer_position, index + 1, count)
    if (attachment.incoming) parts += stringResource(R.string.chat_viewer_from, deviceName)
    return parts.joinToString(" · ")
}

/** One picture, fitted, that zooms with two fingers or a double tap and moves while zoomed. */
@Composable
private fun ZoomablePicture(
    picture: ChatAttachment,
    current: Boolean,
    onZoomed: (Boolean) -> Unit,
    onTap: () -> Unit,
) {
    val context = LocalContext.current
    val target = picture.singleTarget
    val bitmap by produceState<PictureLoad>(PictureLoad.Loading, target) {
        value = target?.let { loadPicture(context, it) }?.let { PictureLoad.Ready(it) } ?: PictureLoad.Failed
    }
    var scale by remember { mutableFloatStateOf(1f) }
    var offset by remember { mutableStateOf(Offset.Zero) }
    var box by remember { mutableStateOf(IntSize.Zero) }
    fun clamp(next: Offset, at: Float): Offset {
        val maxX = box.width * (at - 1f) / 2f
        val maxY = box.height * (at - 1f) / 2f
        return Offset(next.x.coerceIn(-maxX, maxX), next.y.coerceIn(-maxY, maxY))
    }
    // Swiped away: it's fitted again when it comes back.
    LaunchedEffect(current) {
        if (!current) {
            scale = 1f
            offset = Offset.Zero
        }
    }
    LaunchedEffect(scale, current) { if (current) onZoomed(scale > 1f) }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .onSizeChanged { box = it }
            .pointerInput(Unit) {
                detectTapGestures(
                    onTap = { onTap() },
                    onDoubleTap = { at ->
                        if (scale > 1f) {
                            scale = 1f
                            offset = Offset.Zero
                        } else {
                            // The tapped point stays under the finger.
                            val center = Offset(size.width / 2f, size.height / 2f)
                            scale = DOUBLE_TAP_ZOOM
                            offset = clamp((center - at) * (DOUBLE_TAP_ZOOM - 1f), DOUBLE_TAP_ZOOM)
                        }
                    },
                )
            }
            .pointerInput(Unit) {
                // Two fingers zoom; one finger moves a zoomed picture. A fitted
                // picture leaves one finger to the pager, for swiping.
                awaitEachGesture {
                    awaitFirstDown(requireUnconsumed = false)
                    do {
                        val event = awaitPointerEvent()
                        if (event.changes.any { it.isConsumed }) break
                        val fingers = event.changes.count { it.pressed }
                        if (fingers > 1 || scale > 1f) {
                            val next = (scale * event.calculateZoom()).coerceIn(1f, MAX_ZOOM)
                            offset = if (next <= 1f) Offset.Zero else clamp(offset + event.calculatePan(), next)
                            scale = next
                            event.changes.forEach { if (it.positionChanged()) it.consume() }
                        }
                    } while (event.changes.any { it.pressed })
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        when (val load = bitmap) {
            PictureLoad.Loading -> CircularProgressIndicator(color = Color.White)
            PictureLoad.Failed -> Text(
                stringResource(R.string.chat_viewer_cant_show),
                color = Color.White,
                textAlign = TextAlign.Center,
                style = MaterialTheme.typography.bodyMedium,
                modifier = Modifier.padding(32.dp),
            )
            is PictureLoad.Ready -> Image(
                bitmap = load.image,
                contentDescription = picture.name,
                contentScale = ContentScale.Fit,
                modifier = Modifier
                    .fillMaxSize()
                    .graphicsLayer {
                        scaleX = scale
                        scaleY = scale
                        translationX = offset.x
                        translationY = offset.y
                    },
            )
        }
    }
}

private sealed interface PictureLoad {
    data object Loading : PictureLoad
    data object Failed : PictureLoad
    data class Ready(val image: ImageBitmap) : PictureLoad
}

/**
 * A video from the chat, played here with Android's own player and its
 * controls (#766). Share and Open with sit at the top; Back closes it.
 */
@Composable
internal fun ChatVideoPlayer(video: ChatAttachment, deviceName: String, onDismiss: () -> Unit) {
    val target = video.singleTarget ?: return
    val uri = remember(target) {
        if (target.startsWith("content://")) Uri.parse(target) else Uri.fromFile(File(target))
    }
    var failed by remember { mutableStateOf(false) }
    var player by remember { mutableStateOf<VideoView?>(null) }
    // In the background: it waits where it was.
    val lifecycleOwner = LocalLifecycleOwner.current
    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_PAUSE) player?.pause()
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }
    MediaDialog(onDismiss = onDismiss) {
        if (failed) {
            Text(
                stringResource(R.string.chat_video_cant_play),
                color = Color.White,
                textAlign = TextAlign.Center,
                style = MaterialTheme.typography.bodyMedium,
                modifier = Modifier.align(Alignment.Center).padding(32.dp),
            )
        } else {
            val description = video.name
            AndroidView(
                factory = { context ->
                    VideoView(context).apply {
                        val controls = MediaController(context)
                        controls.setAnchorView(this)
                        setMediaController(controls)
                        setOnPreparedListener {
                            start()
                            controls.show()
                        }
                        setOnErrorListener { _, _, _ ->
                            failed = true
                            true
                        }
                        setVideoURI(uri)
                        contentDescription = description
                        player = this
                    }
                },
                onRelease = {
                    it.stopPlayback()
                    player = null
                },
                modifier = Modifier.align(Alignment.Center).fillMaxWidth().systemBarsPadding(),
            )
        }
        MediaBar(
            attachment = video,
            caption = if (video.incoming) stringResource(R.string.chat_viewer_from, deviceName) else "",
            onBack = onDismiss,
        )
    }
}

/** A full-screen dark dialog for a picture or a video. */
@Composable
private fun MediaDialog(onDismiss: () -> Unit, content: @Composable androidx.compose.foundation.layout.BoxScope.() -> Unit) {
    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
    ) {
        Box(Modifier.fillMaxSize().background(Color.Black), content = content)
    }
}

/** The top bar: Back, the file's name, and Share and Open with. */
@Composable
private fun MediaBar(attachment: ChatAttachment, caption: String, onBack: () -> Unit) {
    val context = LocalContext.current
    val target = attachment.singleTarget
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .background(Color.Black.copy(alpha = 0.55f))
            .systemBarsPadding()
            .padding(horizontal = 4.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconButton(onClick = onBack) {
            Icon(
                painter = painterResource(R.drawable.ic_back),
                contentDescription = stringResource(R.string.action_back),
                tint = Color.White,
            )
        }
        Spacer(Modifier.width(4.dp))
        Column(Modifier.weight(1f)) {
            Text(
                attachment.name,
                color = Color.White,
                style = MaterialTheme.typography.titleMedium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (caption.isNotEmpty()) {
                Text(
                    caption,
                    color = Color.White.copy(alpha = 0.75f),
                    style = MaterialTheme.typography.labelMedium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        if (target != null) {
            IconButton(onClick = { shareTimelineFile(context, attachment.kind, target) }) {
                Icon(
                    imageVector = ShareIcon,
                    contentDescription = stringResource(R.string.chat_action_share),
                    tint = Color.White,
                )
            }
            IconButton(onClick = { openTimelineFile(context, attachment.kind, target) }) {
                Icon(
                    painter = painterResource(R.drawable.ic_open_external),
                    contentDescription = stringResource(R.string.chat_action_open_with),
                    tint = Color.White,
                )
            }
        }
    }
}

private val ShareIcon by lazy {
    strokeIcon(
        "ChatShare",
        "M18,8A3,3 0 1,0 18,2A3,3 0 1,0 18,8Z M6,15A3,3 0 1,0 6,9A3,3 0 1,0 6,15Z " +
            "M18,22A3,3 0 1,0 18,16A3,3 0 1,0 18,22Z M8.6,13.5L15.4,17.5 M15.4,6.5L8.6,10.5",
    )
}

/** The picture at [target] (a path or a `content://` URI), upright and at most [VIEWER_PX] on its longest side. */
private suspend fun loadPicture(context: android.content.Context, target: String): ImageBitmap? =
    withContext(Dispatchers.IO) {
        runCatching {
            val uri = if (target.startsWith("content://")) Uri.parse(target) else null
            val bitmap = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                val source = if (uri != null) {
                    ImageDecoder.createSource(context.contentResolver, uri)
                } else {
                    ImageDecoder.createSource(File(target))
                }
                // ImageDecoder turns it the way its camera meant.
                ImageDecoder.decodeBitmap(source) { decoder, info, _ ->
                    val longest = maxOf(info.size.width, info.size.height)
                    if (longest > VIEWER_PX) {
                        val s = VIEWER_PX.toFloat() / longest
                        decoder.setTargetSize(
                            (info.size.width * s).toInt().coerceAtLeast(1),
                            (info.size.height * s).toInt().coerceAtLeast(1),
                        )
                    }
                }
            } else {
                val open = { if (uri != null) context.contentResolver.openInputStream(uri) else File(target).inputStream() }
                decodeUpright(open)
            }
            bitmap?.asImageBitmap()
        }.getOrNull()
    }

/** Before Android 9: decodes at about [VIEWER_PX] and turns it as its EXIF says. */
private fun decodeUpright(open: () -> java.io.InputStream?): Bitmap? {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    // A bounds-only pass returns no bitmap by design: the sizes are in [bounds].
    open()?.use { BitmapFactory.decodeStream(it, null, bounds) }
    if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
    var sample = 1
    while (maxOf(bounds.outWidth, bounds.outHeight) / (sample * 2) >= VIEWER_PX) sample *= 2
    val decoded = open()?.use {
        BitmapFactory.decodeStream(it, null, BitmapFactory.Options().apply { inSampleSize = sample })
    } ?: return null
    val degrees = open()?.use {
        when (ExifInterface(it).getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL)) {
            ExifInterface.ORIENTATION_ROTATE_90 -> 90f
            ExifInterface.ORIENTATION_ROTATE_180 -> 180f
            ExifInterface.ORIENTATION_ROTATE_270 -> 270f
            else -> 0f
        }
    } ?: 0f
    if (degrees == 0f) return decoded
    val turn = Matrix().apply { postRotate(degrees) }
    return Bitmap.createBitmap(decoded, 0, 0, decoded.width, decoded.height, turn, true)
}
