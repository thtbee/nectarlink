// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Application
import android.graphics.Bitmap
import android.graphics.Canvas
import android.view.View
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.WindowInfo
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.Device
import app.nectarlink.android.core.MonitorSize
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.NectarlinkTheme
import app.nectarlink.core.Link
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode

/** This phone as one more monitor of a PC (#1908). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w393dp-h873dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class PcMonitorTest {
    @get:Rule val compose = createComposeRule()

    private val app = RuntimeEnvironment.getApplication()
    private val scene = ControlPcScene(app)
    private val offers = listOf("input.remote", "mirror.displays", PcMonitor.CAPABILITY)
    private var size by mutableStateOf(UPRIGHT)
    private val window = object : WindowInfo {
        override val isWindowFocused = true
        override val containerSize: IntSize get() = size
    }
    private var source by mutableIntStateOf(1)
    private var fullScreen by mutableStateOf(false)

    private fun be(pc: Device) {
        scene.running()
        scene.paired(pc)
        compose.setContent {
            NectarlinkTheme(Appearance(dynamicColor = false)) {
                CompositionLocalProvider(LocalReducedMotion provides true, LocalWindowInfo provides window) {
                    PcMirrorView(
                        pcId = pc.id,
                        pcName = pc.name,
                        core = scene.core,
                        asMonitor = true,
                        sourceSelectionTick = source,
                        isFullScreen = fullScreen,
                        onFullScreenChange = { fullScreen = it },
                    )
                }
            }
        }
        compose.waitForIdle()
    }

    private fun turn(to: IntSize) {
        compose.runOnIdle { size = to }
        compose.waitForIdle()
    }

    private fun text(id: Int) = compose.onNodeWithText(app.getString(id, "Studio PC"))

    @Test
    fun `it has the screen's shape, and as many lines as the quality`() {
        fun of(width: Int, height: Int, resolution: Int) = PcMonitor.of(IntSize(width, height), resolution)
        assertEquals(MonitorSize(720, 1600), of(1080, 2400, 720))
        assertEquals(MonitorSize(1600, 720), of(2400, 1080, 720))
        assertEquals("no more than there are", MonitorSize(1080, 2400), of(1080, 2400, 1440))
        assertEquals("a tablet", MonitorSize(1728, 1080), of(2560, 1600, 1080))
        assertEquals("no longer than a picture may be", MonitorSize(2560, 1152), of(3200, 1440, 1440))
        assertEquals("beside another app, as small as a PC takes", MonitorSize(320, 720), of(200, 720, 720))
        assertEquals("video has even sides", MonitorSize(480, 1038), of(1081, 2341, 480))
        assertNull(of(0, 0, 720))
    }

    @Test
    fun `it takes the whole screen, and the PC hears when it turns`() {
        be(ControlPcScene.pc(offers))
        assertTrue("all of this screen is the monitor", fullScreen)
        assertEquals("720x1600", scene.monitors.last())
        turn(SIDEWAYS)
        assertEquals("1600x720", scene.monitors.last())
        val asked = scene.monitors.size
        compose.waitForIdle()
        assertEquals("once for each turn", asked, scene.monitors.size)
        assertEquals("never for a screen the PC has", 0, scene.screenAsks)
        // Left by hand, it stays left.
        compose.runOnIdle { fullScreen = false }
        turn(UPRIGHT)
        assertEquals(false, fullScreen)
        assertEquals("720x1600", scene.monitors.last())
    }

    @Test
    fun `a PC without one says what it needs, and is asked again only by hand`() {
        val pc = ControlPcScene.pc(offers)
        be(pc)
        scene.core.pcHasNoMonitor(pc.id)
        compose.waitForIdle()
        text(R.string.pc_monitor_driver).assertExists()
        text(R.string.pc_monitor_driver_open).assertExists()
        val asked = scene.monitors.size
        turn(SIDEWAYS)
        scene.paired(pc.copy(link = Link.Offline(lastSeen = null)))
        compose.waitForIdle()
        scene.paired(pc)
        compose.waitForIdle()
        assertEquals("by itself", asked, scene.monitors.size)
        text(R.string.action_try_again).performClick()
        compose.waitForIdle()
        assertEquals("Try again", asked + 1, scene.monitors.size)
    }

    @Test
    fun `on Linux it says which screen to choose there, and there's no driver to get`() {
        val pc = ControlPcScene.pc(offers, os = "linux")
        be(pc)
        text(R.string.pc_monitor_wait).assertExists()
        scene.core.pcHasNoMonitor(pc.id)
        compose.waitForIdle()
        text(R.string.pc_monitor_none).assertExists()
        text(R.string.pc_monitor_driver_open).assertDoesNotExist()
    }

    private fun openPicker(pc: Device) {
        scene.running()
        scene.paired(pc)
        compose.setContent {
            NectarlinkTheme(Appearance(dynamicColor = false)) {
                CompositionLocalProvider(LocalReducedMotion provides true, LocalWindowInfo provides window) {
                    RemoteScreen(
                        device = pc,
                        core = scene.core,
                        sensitivity = 1f,
                        onBack = {},
                        initialMode = RemoteMode.Screen,
                        defaultResolution = 720,
                        defaultFrameRate = 30,
                    )
                }
            }
        }
        compose.waitForIdle()
        text(R.string.pc_mirror_choose_source).performClick()
        compose.waitForIdle()
    }

    @Test
    fun `it's a choice among what the PC shares`() {
        openPicker(ControlPcScene.pc(offers))
        assertTrue(scene.monitors.isEmpty())
        text(R.string.pc_monitor_use).performClick()
        compose.waitForIdle()
        assertEquals(listOf("720x1600"), scene.monitors.distinct())
    }

    @Test
    fun `an older PC, or one that makes none, has no such choice`() {
        openPicker(ControlPcScene.pc(offers - PcMonitor.CAPABILITY))
        text(R.string.pc_monitor_use).assertDoesNotExist()
    }

    /** The choice and what the picture's place says; saved with NECTARLINK_PICTURES set to a folder. */
    private fun pictures() {
        lateinit var view: View
        var look by mutableStateOf(Appearance(theme = "bloom", mode = "light", dynamicColor = false))
        compose.setContent {
            view = LocalView.current
            NectarlinkTheme(look) {
                CompositionLocalProvider(LocalReducedMotion provides true, LocalContentColor provides MaterialTheme.colorScheme.onSurface) {
                    Column(
                        Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).padding(16.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        PcMonitorCard("Studio PC", compact = false) {}
                        PcMonitorCard("Studio PC", compact = true) {}
                        Status(noMonitor = null, failed = false)
                        Status(NoMonitor(onOpenDriver = {}, onChoose = {}), failed = true)
                    }
                }
            }
        }
        val folder = System.getenv("NECTARLINK_PICTURES")?.let(::File)
        for (theme in listOf("bloom", "graphite")) for (mode in listOf("light", "dark")) {
            compose.runOnUiThread { look = Appearance(theme = theme, mode = mode, dynamicColor = false) }
            compose.waitForIdle()
            val picture = compose.runOnUiThread {
                Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888).also { view.draw(Canvas(it)) }
            }
            assertTrue((0 until picture.height step 7).map { picture.getPixel(picture.width / 3, it) }.toSet().size > 1)
            if (folder != null) {
                folder.mkdirs()
                val wide = app.resources.configuration.screenWidthDp
                File(folder, "new-monitor-$wide-$theme-$mode.png").outputStream().use { picture.compress(Bitmap.CompressFormat.PNG, 100, it) }
            }
        }
    }

    @Composable
    private fun Status(noMonitor: NoMonitor?, failed: Boolean) {
        Box(Modifier.fillMaxWidth().height(if (failed) 320.dp else 180.dp).background(Color.Black)) {
            PcMirrorStatusCard(
                pcName = "Studio PC",
                captureFailed = failed,
                held = null,
                pcOnline = true,
                onWake = null,
                secureScreen = null,
                mayAnswerPrompts = false,
                chooseAfterFailure = null,
                isFullScreen = true,
                onExitFullScreen = {},
                onTryAgain = {},
                whileConnecting = app.getString(R.string.pc_monitor_wait, "Studio PC"),
                noMonitor = noMonitor,
            )
        }
    }

    @Test
    fun `pictures on a phone`() = pictures()

    @Test
    @Config(qualifiers = "w320dp-h873dp-xhdpi")
    fun `pictures on a narrow phone`() = pictures()

    private companion object {
        val UPRIGHT = IntSize(1080, 2400)
        val SIDEWAYS = IntSize(2400, 1080)
    }
}
