// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.unlock

import android.app.Application
import android.content.pm.PackageManager
import android.hardware.biometrics.BiometricManager
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.shadow.api.Shadow
import org.robolectric.shadows.ShadowBiometricManager
import org.robolectric.shadows.ShadowFingerprintManager

/** A Yes to an administrator prompt takes a finger. A phone that has only a face can't give one. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@ConscryptMode(ConscryptMode.Mode.OFF)
class FingerCheckTest {
    private val app = RuntimeEnvironment.getApplication()

    private fun strong(on: Boolean) =
        Shadow.extract<ShadowBiometricManager>(app.getSystemService(BiometricManager::class.java)).run {
            setCanAuthenticate(on)
            setAuthenticatorType(if (on) BiometricManager.Authenticators.BIOMETRIC_STRONG else 0)
        }

    private fun feature(name: String) = shadowOf(app.packageManager).setSystemFeature(name, true)

    private fun finger(there: Boolean) {
        feature(PackageManager.FEATURE_FINGERPRINT)
        // Neither its class nor its name is in the SDK this is built with, only on the phone.
        Shadow.extract<ShadowFingerprintManager>(app.getSystemService("fingerprint")).run {
            setIsHardwareDetected(true)
            setDefaultFingerprints(if (there) 1 else 0)
        }
    }

    @Test
    fun aPhoneThatTakesOnlyFingersUsesAndroidsOwnQuestion() {
        strong(true)
        assertTrue(FingerCheck.supported(app))
        assertFalse(FingerCheck.sensorOnly(app))
        strong(false)
        assertFalse(FingerCheck.supported(app))
    }

    @Test
    fun aFaceOrIrisAloneIsNotEnough() {
        for (other in listOf(PackageManager.FEATURE_FACE, PackageManager.FEATURE_IRIS)) {
            strong(true)
            feature(other)
            finger(false)
            assertEquals(other, false, FingerCheck.supported(app))
            finger(true)
            assertEquals(other, true, FingerCheck.supported(app))
            assertTrue("never Android's question, which would take $other", FingerCheck.sensorOnly(app))
        }
    }
}
