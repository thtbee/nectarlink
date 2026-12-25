// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.app.Application
import android.os.Looper
import android.provider.Settings
import java.util.concurrent.TimeUnit
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class PhoneRotationTest {
    private val app = RuntimeEnvironment.getApplication()
    private val gone: (String, Int) -> Boolean = { _, _ -> false }

    private fun set(auto: Int, rotation: Int) {
        Settings.System.putInt(app.contentResolver, Settings.System.ACCELEROMETER_ROTATION, auto)
        Settings.System.putInt(app.contentResolver, Settings.System.USER_ROTATION, rotation)
    }

    private val works: (String, Int) -> Boolean = { name, value ->
        Settings.System.putInt(app.contentResolver, name, value)
    }

    private fun now() = Settings.System.getInt(app.contentResolver, Settings.System.ACCELEROMETER_ROTATION) to
        Settings.System.getInt(app.contentResolver, Settings.System.USER_ROTATION)

    private fun settle() = shadowOf(Looper.getMainLooper()).idleFor(5, TimeUnit.SECONDS)

    @After
    fun forget() {
        PhoneRotation.release(app, gone)
        app.getSharedPreferences("phone_rotation", 0).edit().clear().commit()
    }

    @Test
    fun `the pc's turn goes back when the mirror ends`() {
        set(auto = 1, rotation = 0)
        PhoneRotation.hold(app, landscape = true, write = works)
        assertEquals(0 to 1, now())
        PhoneRotation.hold(app, landscape = false, write = works)
        PhoneRotation.giveBack(app, works)
        assertEquals("not while a PC holds it", 0 to 0, now())
        PhoneRotation.release(app, works)
        assertEquals(1, now().first)
    }

    @Test
    fun `with elevated gone it goes back once something can write it`() {
        set(auto = 0, rotation = 2)
        PhoneRotation.hold(app, landscape = true, write = works)
        assertEquals(0 to 1, now())
        // Elevated stopped first, then the mirror ended.
        PhoneRotation.release(app, gone)
        settle()
        assertEquals(0 to 1, now())
        PhoneRotation.giveBack(app, works)
        assertEquals(0 to 2, now())
        // Done: a later turn by the user isn't undone.
        set(auto = 0, rotation = 3)
        PhoneRotation.giveBack(app, works)
        assertEquals(0 to 3, now())
    }

    @Test
    fun `auto-rotate the user turned on again stays`() {
        set(auto = 0, rotation = 0)
        PhoneRotation.hold(app, landscape = true, write = works)
        PhoneRotation.release(app, gone)
        set(auto = 1, rotation = 1)
        PhoneRotation.giveBack(app, works)
        assertEquals(1 to 1, now())
    }
}
