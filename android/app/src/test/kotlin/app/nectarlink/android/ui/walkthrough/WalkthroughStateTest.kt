// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.walkthrough

import androidx.compose.ui.unit.dp
import app.nectarlink.android.core.CoreState
import app.nectarlink.android.ui.guide.FeatureArea
import app.nectarlink.android.ui.guide.FeatureLiveBadge
import app.nectarlink.android.ui.guide.FeaturesGuideCatalog
import app.nectarlink.android.ui.guide.GuideFixAction
import app.nectarlink.services.client.NectarlinkServiceContract
import java.io.File
import javax.xml.parsers.DocumentBuilderFactory
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class WalkthroughStateTest {
    @Test
    fun walkthroughStepsFollowExpectedOrderAndStorageKeys() {
        val steps = WalkthroughStep.entries
        assertEquals(5, steps.size)
        assertEquals(WalkthroughStep.Welcome, steps.first())
        assertEquals(WalkthroughStep.Done, steps.last())

        assertNull(WalkthroughStep.Welcome.previous)
        assertEquals(WalkthroughStep.Permissions, WalkthroughStep.Welcome.next)
        assertEquals(WalkthroughStep.Pair, WalkthroughStep.Permissions.next)
        assertEquals(WalkthroughStep.PowerLevel, WalkthroughStep.Pair.next)
        assertEquals(WalkthroughStep.Done, WalkthroughStep.PowerLevel.next)
        assertNull(WalkthroughStep.Done.next)

        for (step in steps) {
            assertEquals(step, WalkthroughStep.fromIndex(step.index))
        }
        assertEquals(WalkthroughStep.Welcome, WalkthroughStep.fromIndex(-1))
        assertEquals(WalkthroughStep.Done, WalkthroughStep.fromIndex(99))
    }

    @Test
    fun thePictureLeavesRoomForTheStep() {
        assertEquals(StagePlace.TOP, stagePlace(411.dp, 891.dp, 1f))
        assertEquals(StagePlace.BESIDE, stagePlace(891.dp, 411.dp, 1f))
        // Split screen, or text twice as large: the step gets it all.
        assertEquals(StagePlace.NONE, stagePlace(411.dp, 430.dp, 1f))
        assertEquals(StagePlace.NONE, stagePlace(411.dp, 891.dp, 2f))
        assertEquals(StagePlace.TOP, stagePlace(1280.dp, 800.dp, 1f))
    }

    @Test
    fun nothingFadesAtTheTop() {
        assertEquals(0f, fadeHeight(0f, 60f))
        assertEquals(12f, fadeHeight(12f, 60f))
        assertEquals(60f, fadeHeight(500f, 60f))
    }

    @Test
    fun resolveStartupWalkthroughHandlesFreshInstallResumeAndExistingUsers() {
        // 1. Fresh install with no paired devices starts at Welcome.
        val fresh = resolveStartupWalkthrough(
            persistence = WalkthroughPersistence(
                completed = false,
                currentStepIndex = WalkthroughStep.Welcome.index,
                whatsNewGuideDismissed = false,
            ),
            hasPairedDevices = false,
        )
        assertTrue(fresh.showWalkthrough)
        assertEquals(WalkthroughStep.Welcome, fresh.initialStep)
        assertFalse(fresh.markCompletedAutomatically)
        assertFalse(fresh.showWhatsNewGuideBanner)

        // 2. Resuming an interrupted walkthrough restores the saved step.
        val resumed = resolveStartupWalkthrough(
            persistence = WalkthroughPersistence(
                completed = false,
                currentStepIndex = WalkthroughStep.Pair.index,
                whatsNewGuideDismissed = false,
            ),
            hasPairedDevices = false,
        )
        assertTrue(resumed.showWalkthrough)
        assertEquals(WalkthroughStep.Pair, resumed.initialStep)
        assertFalse(resumed.markCompletedAutomatically)

        // 3. Existing user upgrading with paired devices silently completes and shows What's New banner.
        val upgradeWithDevices = resolveStartupWalkthrough(
            persistence = WalkthroughPersistence(
                completed = false,
                currentStepIndex = WalkthroughStep.Welcome.index,
                whatsNewGuideDismissed = false,
            ),
            hasPairedDevices = true,
        )
        assertFalse(upgradeWithDevices.showWalkthrough)
        assertTrue(upgradeWithDevices.markCompletedAutomatically)
        assertTrue(upgradeWithDevices.showWhatsNewGuideBanner)

        // 3b. Active first-run walkthrough stays open at Welcome even if a PC pairs via deep link.
        val pairedDuringActiveWelcome = resolveStartupWalkthrough(
            persistence = WalkthroughPersistence(
                completed = false,
                currentStepIndex = WalkthroughStep.Welcome.index,
                whatsNewGuideDismissed = false,
            ),
            hasPairedDevices = true,
            walkthroughAlreadyActive = true,
        )
        assertTrue(pairedDuringActiveWelcome.showWalkthrough)
        assertEquals(WalkthroughStep.Welcome, pairedDuringActiveWelcome.initialStep)
        assertFalse(pairedDuringActiveWelcome.markCompletedAutomatically)

        // 4. Completed walkthrough shows What's New banner until dismissed.
        val completed = resolveStartupWalkthrough(
            persistence = WalkthroughPersistence(
                completed = true,
                currentStepIndex = WalkthroughStep.Done.index,
                whatsNewGuideDismissed = false,
            ),
            hasPairedDevices = true,
        )
        assertFalse(completed.showWalkthrough)
        assertFalse(completed.markCompletedAutomatically)
        assertTrue(completed.showWhatsNewGuideBanner)

        val dismissed = resolveStartupWalkthrough(
            persistence = WalkthroughPersistence(
                completed = true,
                currentStepIndex = WalkthroughStep.Done.index,
                whatsNewGuideDismissed = true,
            ),
            hasPairedDevices = true,
        )
        assertFalse(dismissed.showWalkthrough)
        assertFalse(dismissed.showWhatsNewGuideBanner)
    }

    @Test
    fun featuresGuideCatalogCoversAllAreasAndRespectsWritingRules() {
        val entries = FeaturesGuideCatalog.entries
        assertTrue(entries.size >= 22)

        val coveredAreas = entries.map { it.area }.toSet()
        for (area in FeatureArea.entries.filter { it != FeatureArea.All }) {
            assertTrue("Missing guide entries for area ${area.id}", area in coveredAreas)
        }

        val bannedWords = listOf(
            "seamless",
            "seamlessly",
            "effortless",
            "effortlessly",
            "magic",
            "magical",
            "unleash",
            "supercharge",
            "elevate",
            "game-changer",
            "revolutionary",
            "next-level",
            "delve",
            "robust",
            "cutting-edge",
            "in today's world",
            "whether you're",
        )

        fun assertCleanCopy(context: String, text: String) {
            assertFalse("$context contains em dash: $text", text.contains('\u2014'))
            assertFalse("$context contains en dash: $text", text.contains('\u2013'))
            assertFalse("$context contains exclamation mark: $text", text.contains('!'))
            assertFalse("$context contains ASCII arrow: $text", text.contains("->"))
            // What Windows calls its setting.
            val ours = text.replace("Wake on Magic Packet", "")
            for (word in bannedWords) {
                val pattern = Regex("\\b${Regex.escape(word)}\\b", RegexOption.IGNORE_CASE)
                assertFalse("$context contains banned word '$word': $text", pattern.containsMatchIn(ours))
            }
        }

        for (step in WalkthroughStep.entries) {
            assertNotEquals(0, step.titleRes)
        }
        for (area in FeatureArea.entries) {
            assertNotEquals(0, area.labelRes)
        }
        for (fix in GuideFixAction.entries) {
            assertNotEquals(0, fix.buttonLabelRes)
        }

        val emptyState = CoreState()
        for (entry in entries) {
            assertTrue(entry.id.isNotBlank())
            assertNotEquals(0, entry.titleRes)
            assertNotEquals(0, entry.summaryRes)
            assertNotEquals(0, entry.whereTextRes)
            assertTrue(entry.stepByStepPhoneResIds.isNotEmpty())
            // The rest only where there's something to say, and then a real text.
            val sometimes = entry.accessNameResIds + entry.whatYouNeedResIds + entry.stepByStepPcResIds +
                listOfNotNull(entry.dataAndPrivacyRes, entry.limitsRes)
            assertFalse(entry.id, 0 in sometimes)
            assertTrue(entry.keywords.isNotEmpty())

            val badge = entry.evaluateBadge(emptyState)
            assertNotEquals(0, badge.labelRes)
        }

        // LocalSend does not require a paired PC, so its badge is Available on default state.
        val localSendEntry = entries.first { it.id == "localsend_lan" }
        assertEquals(FeatureLiveBadge.Available, localSendEntry.evaluateBadge(emptyState))

        // Verify walkthrough and guide string resources in strings.xml obey all writing rules
        val stringsXmlCandidates = listOf(
            File("src/main/res/values/strings.xml"),
            File("app/src/main/res/values/strings.xml"),
            File("android/app/src/main/res/values/strings.xml"),
        )
        val stringsXml = checkNotNull(stringsXmlCandidates.firstOrNull { it.exists() }) { "no strings.xml to check" }
        val doc = DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(stringsXml)
        val nodeList = doc.getElementsByTagName("string")
        val stringMap = mutableMapOf<String, String>()
        for (i in 0 until nodeList.length) {
            val node = nodeList.item(i)
            val name = node.attributes?.getNamedItem("name")?.nodeValue ?: continue
            val value = node.textContent ?: ""
            stringMap[name] = value
            if (name.startsWith("walkthrough_") || name.startsWith("guide_")) {
                assertCleanCopy("strings.xml[$name]", value)
            }
        }

        val expectedTitles = listOf(
            "Notifications",
            "Clipboard",
            "Send files",
            "Waiting to send",
            "Now playing",
            "Messages",
            "Calls",
            "Photos",
            "Screen mirroring",
            "Apps",
            "Phone as webcam",
            "Take photo and Scan document",
            "Voice recorder",
            "Control PC",
            "Deck",
            "Desk clock",
            "Quick actions",
            "PC files",
            "Wake PC",
            "Elevated",
            "Assist",
            "Connection Doctor",
        )
        val actualGuideTitles = stringMap
            .filterKeys { it.startsWith("guide_") && it.endsWith("_title") }
            .values
            .toSet()
        for (expected in expectedTitles) {
            assertTrue(
                "Missing exact in-app feature title '$expected' in guide_*_title strings",
                expected in actualGuideTitles,
            )
        }
    }

    @Test
    fun elevatedGuideIsHiddenOnlyAfterHandshakeAndPerCapability() {
        val appWindows = FeaturesGuideCatalog.entries.first { it.id == "phone_app_windows" }
        val quickToggles = FeaturesGuideCatalog.entries.first { it.id == "phone_quick_toggles" }
        val fullCaps = NectarlinkServiceContract.requiredElevatedCapabilities(35)

        // Stock / unverified / refused service never hides Elevated.
        val refusedState = CoreState(
            elevated = false,
            romServiceAvailable = false,
            romServiceCapabilities = fullCaps,
        )
        assertFalse(refusedState.hideElevated)
        assertFalse(refusedState.hasElevatedCapability(NectarlinkServiceContract.CAP_APP_VIRTUAL_DISPLAY))
        assertEquals(GuideFixAction.ENABLE_ELEVATED, appWindows.evaluateFixAction(refusedState))
        assertTrue(appWindows.evaluateBadge(refusedState) is FeatureLiveBadge.NeedsPowerLevel)

        // Connected service missing CAP_APP_VIRTUAL_DISPLAY keeps Elevated visible and app windows fixable.
        val missingVirtualDisplay = CoreState(
            elevated = false,
            romServiceAvailable = true,
            romServiceCapabilities = fullCaps and NectarlinkServiceContract.CAP_APP_VIRTUAL_DISPLAY.inv(),
            dndAccess = true,
        )
        assertFalse(missingVirtualDisplay.hideElevated)
        assertTrue(missingVirtualDisplay.hasElevatedCapability(NectarlinkServiceContract.CAP_CLIPBOARD_SYNC))
        assertTrue(missingVirtualDisplay.hasElevatedCapability(NectarlinkServiceContract.CAP_SYSTEM_TOGGLES))
        assertFalse(missingVirtualDisplay.hasElevatedCapability(NectarlinkServiceContract.CAP_APP_VIRTUAL_DISPLAY))
        assertEquals(GuideFixAction.ENABLE_ELEVATED, appWindows.evaluateFixAction(missingVirtualDisplay))
        assertNull(quickToggles.evaluateFixAction(missingVirtualDisplay))

        // Connected service missing CAP_SYSTEM_TOGGLES keeps quick toggles asking for Write Settings.
        val missingSystemToggles = CoreState(
            elevated = false,
            romServiceAvailable = true,
            romServiceCapabilities = fullCaps and NectarlinkServiceContract.CAP_SYSTEM_TOGGLES.inv(),
            dndAccess = true,
        )
        assertFalse(missingSystemToggles.hideElevated)
        assertEquals(GuideFixAction.ENABLE_WRITE_SETTINGS, quickToggles.evaluateFixAction(missingSystemToggles))
        assertNull(appWindows.evaluateFixAction(missingSystemToggles))

        // Connected service with all required capabilities hides Elevated setup.
        val fullRomState = CoreState(
            elevated = false,
            romServiceAvailable = true,
            romServiceCapabilities = fullCaps,
            dndAccess = true,
        )
        assertTrue(fullRomState.hideElevated)
        assertNull(appWindows.evaluateFixAction(fullRomState))
        assertNull(quickToggles.evaluateFixAction(fullRomState))
        assertEquals(FeatureLiveBadge.ConnectPcToCheck, appWindows.evaluateBadge(fullRomState))

        val withElevated = FeaturesGuideCatalog.offered(includeElevated = !fullRomState.hideElevated)
        assertFalse(withElevated.any { it.id == "elevated_mode" })

        val withoutFullCaps = FeaturesGuideCatalog.offered(includeElevated = !missingVirtualDisplay.hideElevated)
        assertTrue(withoutFullCaps.any { it.id == "elevated_mode" })
    }

    @Test
    fun setupsLastPageNamesHowElevatedWasStarted() {
        assertEquals(ElevatedStart.WIRELESS, ElevatedStart.of(root = false, shizuku = false, cable = false))
        assertEquals(ElevatedStart.USB, ElevatedStart.of(root = false, shizuku = false, cable = true))
        assertEquals(ElevatedStart.ROOT, ElevatedStart.of(root = true, shizuku = false, cable = false))
        assertEquals(ElevatedStart.SHIZUKU, ElevatedStart.of(root = false, shizuku = true, cable = false))
    }
}
