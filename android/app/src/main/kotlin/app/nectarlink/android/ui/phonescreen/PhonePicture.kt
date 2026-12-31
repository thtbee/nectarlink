// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.phonescreen

import android.os.SystemClock
import android.util.Log
import android.view.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.nectarlink.android.core.Core
import app.nectarlink.android.ui.remote.DecoderSession
import app.nectarlink.android.ui.remote.DecoderTarget
import app.nectarlink.android.ui.remote.DecoderTexture
import app.nectarlink.android.ui.remote.PcDecoderFeed
import app.nectarlink.android.ui.remote.PcMirrorStreamParams
import app.nectarlink.android.ui.remote.TextureRef
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

private const val TAG = "PhoneScreen"
private const val RETRY_MS = 800L

/**
 * The picture of phone [id], decoded onto one surface as the PC viewer does it ([DecoderSession]).
 * [onAspect] hears its shape (width / height) as it turns; [onShows] its first frame.
 */
@Composable
internal fun PhonePicture(core: Core, id: String, onShows: () -> Unit, onAspect: (Float) -> Unit, modifier: Modifier) {
    val config by core.pcMirrorConfig.collectAsStateWithLifecycle()
    val active = config?.takeIf { it.pcId == id && it.width > 0 && it.height > 0 }
    val surface: MutableState<DecoderTarget<Surface>?> = remember { mutableStateOf(null) }
    val texture = remember { TextureRef() }
    val decoding = remember { Mutex() }
    var software by remember(id, active?.codec) { mutableStateOf(false) }
    var again by remember(id) { mutableIntStateOf(0) }
    val shows by rememberUpdatedState(onShows)
    val aspect by rememberUpdatedState(onAspect)

    LaunchedEffect(active?.width, active?.height) {
        if (active != null) aspect(active.width.toFloat() / active.height)
    }

    LaunchedEffect(surface.value, active?.codec, software, again) {
        val format = active ?: return@LaunchedEffect
        val target = surface.value ?: return@LaunchedEffect
        val output = target.output.takeIf { it.isValid } ?: return@LaunchedEffect
        val width = format.width.coerceAtLeast(PcDecoderFeed.MIN_SIDE)
        val height = format.height.coerceAtLeast(PcDecoderFeed.MIN_SIDE)
        fun outgrown(): Boolean {
            val now = core.pcMirrorConfig.value?.takeIf { it.pcId == id } ?: return false
            return PcDecoderFeed.outgrew(width, height, now.width, now.height)
        }
        withContext(Dispatchers.Default) {
            decoding.withLock {
                ensureActive()
                if (!target.begin()) return@withLock
                var session: DecoderSession? = null
                try {
                    val codec = DecoderSession.openCodec(PcMirrorStreamParams.decoderMime(format.codec), width, height, output, software)
                    val opened = DecoderSession(
                        codec = codec,
                        pcId = id,
                        h264 = format.codec == "h264",
                        since = -1L,
                        wantedDisplay = null,
                        surfaceValid = { output.isValid },
                        outgrown = ::outgrown,
                        requestKeyframe = { core.requestPcMirrorKeyframe(id) },
                        clock = { SystemClock.uptimeMillis() },
                    )
                    session = opened
                    opened.run(core.pcMirrorPackets, { core.latestPcMirrorKeyframe(id) }) {
                        withContext(Dispatchers.Main) { shows() }
                    }
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Throwable) {
                    ensureActive()
                    if (!output.isValid) return@withLock
                    val grew = outgrown()
                    Log.w(TAG, if (grew) "the picture grew; setting the decoder up again" else "the decoder failed (software=$software)", e)
                    if (!grew && software) delay(RETRY_MS)
                    withContext(Dispatchers.Main) { if (!grew && !software) software = true else again++ }
                    core.requestPcMirrorKeyframe(id)
                } finally {
                    session?.close()
                    target.end()
                }
            }
        }
    }

    DecoderTexture(surface, texture, modifier)
}
