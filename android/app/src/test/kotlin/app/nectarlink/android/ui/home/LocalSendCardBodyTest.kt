// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import android.app.Application
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.test.core.app.ApplicationProvider
import app.nectarlink.android.R
import app.nectarlink.core.LocalSendPeer
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/**
 * Home's LocalSend card. A paired device that also answers LocalSend isn't listed (it sends
 * through NectarLink), so the card says why with one line, and only while one is near.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class LocalSendCardBodyTest {
    @get:Rule val compose = createComposeRule()

    private val note: String
        get() = ApplicationProvider.getApplicationContext<Application>()
            .getString(R.string.localsend_card_paired_note)

    private val laptop = LocalSendPeer(
        id = "laptop",
        alias = "Laptop",
        deviceModel = null,
        deviceType = "desktop",
        fingerprint = "fp",
        ip = "192.168.1.2",
        port = 53317u,
        protocol = "https",
    )

    @Test
    fun aPairedDeviceAnsweringLocalSendShowsWhyItIsntListed() {
        compose.setContent { LocalSendCardBody(peers = emptyList(), pairedHidden = 1, onSendFiles = { _, _ -> }) }
        compose.onNodeWithText(note).assertIsDisplayed()
    }

    @Test
    fun theNoteShowsAlongsideListedDevices() {
        compose.setContent { LocalSendCardBody(peers = listOf(laptop), pairedHidden = 2, onSendFiles = { _, _ -> }) }
        compose.onNodeWithText("Laptop").assertIsDisplayed()
        compose.onNodeWithText(note).assertIsDisplayed()
    }

    @Test
    fun noPairedDeviceNearShowsNoNote() {
        compose.setContent { LocalSendCardBody(peers = listOf(laptop), pairedHidden = 0, onSendFiles = { _, _ -> }) }
        compose.onNodeWithText(note).assertDoesNotExist()
    }
}
