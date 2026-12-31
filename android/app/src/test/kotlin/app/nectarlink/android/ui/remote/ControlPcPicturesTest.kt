// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Application
import android.graphics.Bitmap
import android.graphics.Canvas
import android.view.View
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import app.nectarlink.android.R
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.NectarlinkTheme
import app.nectarlink.core.DeviceKind
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode
import java.io.File

/**
 * Every mode of Control PC as it comes, in every look and size. With NECTARLINK_PICTURES set to a folder
 * it saves each as a picture, to hold two versions against each other.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w393dp-h873dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class ControlPcPicturesTest {
    @get:Rule val compose = createComposeRule()

    private val app = RuntimeEnvironment.getApplication()
    private val scene = ControlPcScene(app)
    private val folder = System.getenv("NECTARLINK_PICTURES")?.let(::File)
    private lateinit var view: View

    private data class Shot(val mode: RemoteMode, val device: Device, val desk: Boolean = false, val n: Int = 0)

    private var shot by mutableStateOf(Shot(RemoteMode.Touchpad, ControlPcScene.pc()))
    private var look by mutableStateOf(Appearance(theme = "bloom", mode = "light", dynamicColor = false))

    private val looks = listOf(
        "bloom-light" to Appearance(theme = "bloom", mode = "light", dynamicColor = false),
        "bloom-dark" to Appearance(theme = "bloom", mode = "dark", dynamicColor = false),
        "graphite-light" to Appearance(theme = "graphite", mode = "light", dynamicColor = false),
        "graphite-dark" to Appearance(theme = "graphite", mode = "dark", dynamicColor = false),
    )

    private fun start() {
        scene.paired(shot.device)
        compose.setContent {
            view = LocalView.current
            NectarlinkTheme(look) {
                CompositionLocalProvider(LocalReducedMotion provides true, LocalContentColor provides MaterialTheme.colorScheme.onSurface) {
                    Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
                        key(shot) {
                            RemoteScreen(
                                device = shot.device,
                                core = scene.core,
                                sensitivity = 1f,
                                onBack = {},
                                initialMode = shot.mode,
                                defaultResolution = 720,
                                defaultFrameRate = 30,
                                embeddedInDesk = shot.desk,
                            )
                        }
                    }
                }
            }
        }
    }

    private fun show(next: Shot) {
        scene.paired(next.device)
        compose.runOnUiThread { shot = next.copy(n = shot.n + 1) }
        compose.waitForIdle()
    }

    /** Saves the screen in every look. */
    private fun take(name: String) {
        for ((lookName, appearance) in looks) {
            compose.runOnUiThread { look = appearance }
            compose.waitForIdle()
            val picture = compose.runOnUiThread {
                Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888).also { view.draw(Canvas(it)) }
            }
            // Something is drawn: not one colour.
            assertTrue(name, (0 until picture.height step 7).map { picture.getPixel(picture.width / 3, it) }.toSet().size > 1)
            if (folder != null) {
                folder.mkdirs()
                val metrics = app.resources.displayMetrics
                val size = "${(metrics.widthPixels / metrics.density).toInt()}x${(metrics.heightPixels / metrics.density).toInt()}-${app.resources.configuration.locales[0].language}"
                File(folder, "$size-$name-$lookName.png").outputStream().use { picture.compress(Bitmap.CompressFormat.PNG, 100, it) }
            }
        }
    }

    private fun tap(text: Int) = compose.onNode(hasText(app.getString(text)) and hasClickAction()).performClick().also { compose.waitForIdle() }

    private fun everyMode() {
        val pc = ControlPcScene.pc()
        start()
        take("touchpad")
        tap(R.string.remote_keyboard)
        take("touchpad-keyboard")
        for (mode in listOf(RemoteMode.AirMouse, RemoteMode.Presentation, RemoteMode.Screen)) {
            show(Shot(mode, pc))
            take(mode.name.lowercase())
        }
        compose.onNodeWithContentDescription(app.getString(R.string.pc_mirror_fullscreen)).performClick()
        compose.waitForIdle()
        take("screen-full")
    }

    @Test
    fun `a phone`() = everyMode()

    @Test
    @Config(qualifiers = "w360dp-h640dp-xhdpi")
    fun `a small phone`() = everyMode()

    @Test
    @Config(qualifiers = "w1280dp-h800dp-land-mdpi")
    fun `a tablet`() {
        start()
        take("touchpad-only")
        tap(R.string.remote_more_controls)
        take("touchpad")
        for (mode in listOf(RemoteMode.AirMouse, RemoteMode.Presentation, RemoteMode.Screen)) {
            show(Shot(mode, ControlPcScene.pc()))
            take(mode.name.lowercase())
        }
    }

    @Test
    @Config(qualifiers = "w800dp-h360dp-land-xhdpi")
    fun `a phone on its side`() {
        start()
        take("touchpad-only")
        tap(R.string.remote_more_controls)
        take("touchpad")
        show(Shot(RemoteMode.Touchpad, ControlPcScene.pc(), desk = true))
        take("touchpad-desk")
        show(Shot(RemoteMode.AirMouse, ControlPcScene.pc(), desk = true))
        take("airmouse-desk")
        show(Shot(RemoteMode.Screen, ControlPcScene.pc()))
        take("screen")
    }

    @Test
    @Config(qualifiers = "ar-ldrtl-w360dp-h800dp-xhdpi")
    fun `in Arabic`() = everyMode()

    @Test
    @Config(qualifiers = "de-w360dp-h800dp-xhdpi", fontScale = 1.5f)
    fun `in German with large text`() = everyMode()

    @Test
    fun `other devices and states`() {
        start()
        show(Shot(RemoteMode.Touchpad, ControlPcScene.pc(features = listOf("input.remote"), os = "macos")))
        take("mac")
        show(Shot(RemoteMode.Touchpad, ControlPcScene.pc(features = listOf("pair.control"), kind = DeviceKind.PHONE, os = "android")))
        take("another-phone")
    }
}
