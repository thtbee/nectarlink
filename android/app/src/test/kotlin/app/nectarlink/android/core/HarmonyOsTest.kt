// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.android.core.HarmonyOs.Detected
import app.nectarlink.android.core.HarmonyOs.Kind
import app.nectarlink.android.core.HarmonyOs.Signals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** HarmonyOS detection and what it changes (#541), from made-up system reports. */
class HarmonyOsTest {
    @Test
    fun plainAndroidIsNotHarmony() {
        assertEquals(Detected(Kind.NONE), HarmonyOs.detect(Signals()))
        // EMUI: a Huawei phone whose BuildEx says something else.
        assertEquals(Detected(Kind.NONE), HarmonyOs.detect(Signals(osBrand = "emui")))
        assertEquals(Detected(Kind.NONE), HarmonyOs.detect(Signals(platformVersion = "   ")))
    }

    @Test
    fun harmonyOs4AndOlderIsAndroidBased() {
        assertEquals(
            Detected(Kind.ANDROID_BASED, "4.2.0"),
            HarmonyOs.detect(Signals(platformVersion = " 4.2.0 ", osBrand = "harmony")),
        )
        // BuildEx alone, without a version.
        assertEquals(Detected(Kind.ANDROID_BASED), HarmonyOs.detect(Signals(osBrand = "Harmony")))
    }

    @Test
    fun harmonyOs5AndLaterIsTheContainer() {
        assertEquals(Detected(Kind.NEXT, "26"), HarmonyOs.detect(Signals(ohosApiVersion = "26")))
        assertEquals(
            Detected(Kind.NEXT),
            HarmonyOs.detect(Signals(ohosFullName = "OpenHarmony-5.0.0.71")),
        )
        // A version from the Android-based system wins: nothing is taken away there.
        assertEquals(
            Detected(Kind.ANDROID_BASED, "4.0.0"),
            HarmonyOs.detect(Signals(platformVersion = "4.0.0", ohosApiVersion = "12")),
        )
    }

    @Test
    fun assistIsNeverBlockedOffHarmonyOs() {
        assertFalse(HarmonyOs.assistBlocked(Kind.NONE, serviceListed = false, serviceOn = false, failedVisits = 9))
        assertFalse(HarmonyOs.assistBlocked(Kind.NONE, serviceListed = true, serviceOn = false, failedVisits = 2))
    }

    @Test
    fun assistIsBlockedWhenTheSystemDoesNotListTheService() {
        assertTrue(HarmonyOs.assistBlocked(Kind.NEXT, serviceListed = false, serviceOn = false, failedVisits = 0))
        assertTrue(HarmonyOs.assistBlocked(Kind.ANDROID_BASED, serviceListed = false, serviceOn = false, failedVisits = 0))
        // Running anyway wins.
        assertFalse(HarmonyOs.assistBlocked(Kind.NEXT, serviceListed = false, serviceOn = true, failedVisits = 0))
    }

    @Test
    fun twoVisitsThatLeaveItOffBlockItOnTheContainerOnly() {
        assertFalse(HarmonyOs.assistBlocked(Kind.NEXT, serviceListed = true, serviceOn = false, failedVisits = 1))
        assertTrue(HarmonyOs.assistBlocked(Kind.NEXT, serviceListed = true, serviceOn = false, failedVisits = 2))
        assertFalse(HarmonyOs.assistBlocked(Kind.NEXT, serviceListed = true, serviceOn = true, failedVisits = 5))
        // On HarmonyOS 4 a listed service works: leaving it off is the user's choice.
        assertFalse(HarmonyOs.assistBlocked(Kind.ANDROID_BASED, serviceListed = true, serviceOn = false, failedVisits = 5))
    }

    @Test
    fun visitsCountOnlyWhenTheyLeaveAssistOff() {
        assertEquals(1, HarmonyOs.visitsAfterResume(0, visitPending = true, serviceOn = false))
        assertEquals(2, HarmonyOs.visitsAfterResume(1, visitPending = true, serviceOn = false))
        assertEquals(1, HarmonyOs.visitsAfterResume(1, visitPending = false, serviceOn = false))
        assertEquals(0, HarmonyOs.visitsAfterResume(3, visitPending = true, serviceOn = true))
        assertEquals(0, HarmonyOs.visitsAfterResume(3, visitPending = false, serviceOn = true))
    }

    @Test
    fun capabilitiesOnlyWhenDetected() {
        assertEquals(emptyList<String>(), HarmonyOs.capabilities(Kind.NONE, assistBlocked = false))
        assertEquals(emptyList<String>(), HarmonyOs.capabilities(Kind.NONE, assistBlocked = true))
        assertEquals(listOf("os.harmony"), HarmonyOs.capabilities(Kind.ANDROID_BASED, assistBlocked = false))
        assertEquals(listOf("os.harmony"), HarmonyOs.capabilities(Kind.NEXT, assistBlocked = false))
        assertEquals(
            listOf("os.harmony", "input.assist_blocked"),
            HarmonyOs.capabilities(Kind.NEXT, assistBlocked = true),
        )
    }

    @Test
    fun problemReportSaysWhatTheCheckRead() {
        assertEquals("4.2.0", HarmonyOs.reportValue(Detected(Kind.ANDROID_BASED, "4.2.0"), "HUAWEI"))
        assertEquals("yes", HarmonyOs.reportValue(Detected(Kind.ANDROID_BASED), "HUAWEI"))
        assertEquals("next container (api 26)", HarmonyOs.reportValue(Detected(Kind.NEXT, "26"), "HUAWEI"))
        assertEquals("next container", HarmonyOs.reportValue(Detected(Kind.NEXT), "HUAWEI"))
        assertEquals("not detected", HarmonyOs.reportValue(Detected(Kind.NONE), "Huawei"))
        assertNull(HarmonyOs.reportValue(Detected(Kind.NONE), "Google"))
    }
}
