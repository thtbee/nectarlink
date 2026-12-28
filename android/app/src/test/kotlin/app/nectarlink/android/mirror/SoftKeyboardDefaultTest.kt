// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.app.Application
import app.nectarlink.android.core.BackgroundAccess
import app.nectarlink.android.core.OemBrand
import app.nectarlink.android.settings.CopiedSettings
import app.nectarlink.android.settings.ThisPhone
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** Hiding the phone's keyboard is off by default where it holds back what a PC types (#1813). */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class SoftKeyboardDefaultTest {

    @Test
    fun onlyVivoAndIqooPhonesStartWithTheKeyboardLeftAlone() {
        for ((maker, brand) in listOf("vivo" to "vivo", "vivo" to "iQOO")) {
            assertFalse(brand, SoftKeyboardState.onByDefault(BackgroundAccess.detectOem(maker, brand)))
        }
        for (brand in OemBrand.entries - OemBrand.VIVO) assertTrue(brand.name, SoftKeyboardState.onByDefault(brand))
    }

    @Test
    fun aSettingsFileFromAnotherPhoneDoesntTurnItOnThere() {
        val setting = checkNotNull(CopiedSettings.byKey("screen.hideKeyboard"))
        val other = ThisPhone(
            ownLanguage = true, wallpaperColors = true, fastestScreen = 120, stylus = false, updatesItself = true,
        )
        val vivo = other.copy(typesWithKeyboardHidden = false)
        assertEquals(listOf(true, true), listOf(setting.works(other, true), setting.works(other, false)))
        assertEquals(listOf(false, true), listOf(setting.works(vivo, true), setting.works(vivo, false)))
    }
}
