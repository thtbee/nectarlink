// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.widget

import android.app.Application
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.Text
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertHeightIsEqualTo
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.dp
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.NectarlinkTheme
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** Sideways a phone is lower than a widget's power menu: its last entry is whole and can be reached. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w800dp-h360dp-land-mdpi")
@ConscryptMode(ConscryptMode.Mode.OFF)
class MenuCardTest {
    @get:Rule val compose = createComposeRule()

    @Test
    fun theLastEntryCanBeReached() {
        compose.setContent {
            NectarlinkTheme(Appearance(dynamicColor = false)) {
                MenuCard(onDismiss = {}) {
                    for (entry in 1..8) Text("Entry $entry", Modifier.fillMaxWidth().height(58.dp))
                }
            }
        }
        compose.onNodeWithText("Entry 8").performScrollTo().assertIsDisplayed().assertHeightIsEqualTo(58.dp)
    }
}
