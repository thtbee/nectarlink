// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.desk

import android.app.Activity
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.em
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import app.nectarlink.android.core.Core
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.remote.RemoteMode
import app.nectarlink.android.ui.remote.pages.VolumeButtons
import app.nectarlink.android.ui.theme.AppFonts
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.LocalAppFonts
import app.nectarlink.android.ui.theme.LocalTextReading
import app.nectarlink.android.ui.theme.NectarlinkTheme
import app.nectarlink.android.ui.theme.Tokens
import java.util.Locale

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
    volumeKeyTick: Int,
    onOpenRemote: (RemoteMode) -> Unit,
    onOpenGamepad: () -> Unit,
    onVolumeButtons: (VolumeButtons?) -> Unit,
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
            warning = if (appearance.theme == "graphite") Tokens.graphiteSlateWarning else Tokens.warningDark,
            words = LocalTextReading.current,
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
                volumeKeyTick = volumeKeyTick,
                onOpenRemote = onOpenRemote,
                onOpenGamepad = onOpenGamepad,
                onVolumeButtons = onVolumeButtons,
                onBack = onBack,
                modifier = modifier,
            )
        }
    }
}

/**
 * What the Desk clock's pieces share of the theme: Graphite draws labels in Space Mono capitals.
 * Every text's style starts from [words], which has the way it reads ([LocalTextReading]).
 */
@Immutable
internal class DeskLook(
    val graphite: Boolean,
    val fonts: AppFonts,
    val warning: Color,
    val words: TextStyle = TextStyle.Default,
) {
    /** A label in the theme's voice: [size] in Figtree, or a smaller spaced mono in Graphite. */
    fun label(size: TextUnit, weight: FontWeight = FontWeight.SemiBold): TextStyle =
        if (graphite) {
            words.copy(fontFamily = fonts.mono, fontSize = size * 0.8f, letterSpacing = 0.1.em)
        } else {
            words.copy(fontFamily = fonts.sans, fontSize = size, fontWeight = weight)
        }

    fun caps(text: String, locale: Locale): String = if (graphite) text.uppercase(locale) else text
}

internal val LocalDeskLook = staticCompositionLocalOf<DeskLook> { error("DeskScreen provides the look") }

