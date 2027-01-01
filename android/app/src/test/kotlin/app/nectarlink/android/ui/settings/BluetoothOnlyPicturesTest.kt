// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import android.app.Application
import android.graphics.Bitmap
import android.graphics.Canvas
import android.view.View
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.bluetooth.BluetoothLinkStatus
import app.nectarlink.android.core.Device
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.NectarlinkTheme
import app.nectarlink.core.DeviceKind
import app.nectarlink.core.Link
import org.junit.Assert.assertEquals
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
 * "Bluetooth only" on a PC's page (#1905): when it can be switched, and the way to Connection.
 * With NECTARLINK_PICTURES set to a folder it saves how each state looks.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w393dp-h400dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class BluetoothOnlyPicturesTest {
    @get:Rule val compose = createComposeRule()

    private val app = RuntimeEnvironment.getApplication()
    private val folder = System.getenv("NECTARLINK_PICTURES")?.let(::File)
    private val pc = Device(
        id = "pc", name = "Studio PC", kind = DeviceKind.DESKTOP, os = "windows", model = null, pairedAt = 1,
        link = Link.Offline(null), bluetoothOnlyPossible = true,
    )
    private lateinit var view: View
    private var look by mutableStateOf(Appearance(theme = "bloom", mode = "light", dynamicColor = false))
    private var device by mutableStateOf(pc)
    private var link by mutableStateOf(BluetoothLinkStatus.READY)
    private val asked = mutableListOf<Boolean>()
    private var connection = 0

    private fun show() = compose.setContent {
        view = LocalView.current
        NectarlinkTheme(look) {
            Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).padding(16.dp)) {
                SettingsGroup(app.getString(R.string.settings_section_connection)) {
                    BluetoothOnlyRow(device, usbOnly = false, link = link, onChange = { asked += it }, onConnection = { connection++ })
                }
            }
        }
    }

    private fun state(next: Device, status: BluetoothLinkStatus) {
        compose.runOnUiThread {
            device = next
            link = status
        }
        compose.waitForIdle()
    }

    private fun switch() = compose.onNode(SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Switch))

    private fun take(name: String) {
        for (lookName in listOf("bloom-light", "bloom-dark", "graphite-light", "graphite-dark")) {
            val (theme, mode) = lookName.split('-')
            compose.runOnUiThread { look = Appearance(theme = theme, mode = mode, dynamicColor = false) }
            compose.waitForIdle()
            val picture = compose.runOnUiThread {
                Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888).also { view.draw(Canvas(it)) }
            }
            val seen = (0 until picture.height step 7).flatMap { y -> (0 until picture.width step 11).map { picture.getPixel(it, y) } }
            assertTrue(name, seen.toSet().size > 2)
            folder?.mkdirs()
            folder?.let { to ->
                File(to, "bluetooth-only-$name-$lookName.png").outputStream().use { picture.compress(Bitmap.CompressFormat.PNG, 100, it) }
            }
        }
    }

    @Test
    fun itSwitchesWhereItCanAndCanAlwaysBeTurnedOff() {
        show()
        switch().assertIsEnabled().performClick()
        assertEquals(listOf(true), asked)
        take("off")

        state(pc.copy(bluetoothOnly = true, bluetoothOnlyPossible = false), BluetoothLinkStatus.BLUETOOTH_OFF)
        compose.onNode(hasText(app.getString(R.string.bt_link_status_bluetooth_off))).assertIsDisplayed()
        switch().assertIsEnabled().performClick()
        assertEquals(listOf(true, false), asked)
        take("on-bluetooth-off")

        state(pc.copy(bluetoothOnly = true), BluetoothLinkStatus.CONNECTED)
        take("on")
    }

    @Test
    fun itSaysWhatsMissingAndLeadsToConnection() {
        show()
        state(pc.copy(bluetoothOnlyPossible = false), BluetoothLinkStatus.OFF)
        switch().assertIsNotEnabled()
        compose.onNode(hasText(app.getString(R.string.bt_only_link_off))).assertIsDisplayed()
        compose.onNode(hasText(app.getString(R.string.settings_section_connection)) and hasClickAction()).performClick()
        assertEquals(1, connection)
        take("link-off")

        state(pc.copy(bluetoothOnlyPossible = false), BluetoothLinkStatus.READY)
        switch().assertIsNotEnabled()
        compose.onNode(hasText(app.getString(R.string.bt_only_pc_needs, pc.name))).assertIsDisplayed()
        take("pc-needs")

        state(pc.copy(bluetoothOnlyThere = true), BluetoothLinkStatus.WAITING)
        compose.onNode(hasText(app.getString(R.string.bt_only_on_there, pc.name))).assertIsDisplayed()
        take("on-there")
    }
}
