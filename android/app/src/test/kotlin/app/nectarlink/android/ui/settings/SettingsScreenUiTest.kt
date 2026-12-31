// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.settings

import android.app.Application
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.unit.dp
import app.nectarlink.android.core.StartEmptyKind
import app.nectarlink.android.settings.CopiedSetting
import app.nectarlink.android.settings.CopiedSettings
import app.nectarlink.android.settings.SettingsFound
import app.nectarlink.android.ui.Preferences
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode
import org.robolectric.annotation.GraphicsMode

/**
 * Settings on screen (Robolectric): the card for what needs you, the home list with
 * nothing paired, search landing on a row and lighting it, each build finding only its
 * rows, and a switch row as one control with its "Needs Elevated" reason beside it.
 * The plain Application: the app's own starts the Rust core, which isn't here.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
// Compose draws through real android.graphics (its path code is native). The app's
// Conscrypt is Android's build, with no library for the JVM, and nothing here needs TLS.
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class SettingsScreenUiTest {

    @get:Rule
    val compose = createComposeRule()

    private fun model(
        needs: List<NeedsYou> = emptyList(),
        devices: List<SettingsDevice> = BOTH,
        everythingAllowed: Boolean = true,
    ) = SettingsHomeModel(
        devices = devices,
        ownName = "Galaxy A35",
        needs = needs,
        level = PowerLevel.ASSIST,
        summaries = SettingsSection.entries.associateWith { listOf(SummaryPart.Text("summary of ${it.key}")) },
        everythingAllowed = everythingAllowed,
    )

    @Composable
    private fun Home(
        model: SettingsHomeModel,
        onOpen: (SettingsPage) -> Unit = {},
        onPair: () -> Unit = {},
        onFix: (NeedsYou) -> Unit = {},
    ) {
        MaterialTheme {
            SettingsHome(
                model = model,
                heroHeight = 52.dp,
                bottomPadding = 24.dp,
                highlight = null,
                onHighlightShown = {},
                onOpen = onOpen,
                onSearch = {},
                onPair = onPair,
                onRename = {},
                onFix = onFix,
            )
        }
    }

    @Test
    fun startingEmptyAsksOnceAndThenTakesEachKind() {
        val context = RuntimeEnvironment.getApplication()
        val all = StartEmptyKind.entries.toSet()
        assertEquals(emptySet<StartEmptyKind>(), Preferences.startEmpty(context))
        compose.setContent { MaterialTheme { SettingsCardColumn { StartEmptyRows(context) } } }
        compose.onNodeWithText("Chats").assertDoesNotExist()

        compose.onNodeWithText("Start empty").performClick()
        compose.onNodeWithText("Start empty each time?").assertExists()
        compose.onNodeWithText("Cancel").performClick()
        assertEquals("nothing is chosen without a yes", emptySet<StartEmptyKind>(), Preferences.startEmpty(context))

        compose.onNodeWithText("Start empty").performClick()
        compose.onNodeWithText("Turn on").performClick()
        assertEquals(all, Preferences.startEmpty(context))

        compose.onNodeWithText("Timeline").performClick()
        compose.onNodeWithText("Start empty each time?").assertDoesNotExist()
        assertEquals(all - StartEmptyKind.TIMELINE, Preferences.startEmpty(context))

        for (kind in listOf("Clipboard history", "Transfer history", "Chats")) compose.onNodeWithText(kind).performClick()
        assertEquals("with nothing to clear it's off", emptySet<StartEmptyKind>(), Preferences.startEmpty(context))
        compose.onNodeWithText("Chats").assertDoesNotExist()
    }

    @Test
    fun importingSaysWhatChangesAndWhatItLeavesOutAndAsksFirst() {
        fun setting(key: String) = checkNotNull(CopiedSettings.byKey(key))
        val changes = mapOf(setting("look.mode") to "dark", setting("privacy.timelineDays") to 30)
        val imported = mutableListOf<Map<CopiedSetting, Any>>()
        compose.setContent {
            MaterialTheme {
                ImportDialog(
                    found = SettingsFound.Settings(
                        changes,
                        byHand = listOf(setting("clipboard.passwords")),
                        notHere = listOf(setting("look.language")),
                        unknown = 2,
                    ),
                    timelineDays = 90,
                    onImport = { imported += it },
                    onDismiss = {},
                )
            }
        }
        compose.onNodeWithTag("import-changes").assertTextContains("Settings it changes: 2. The rest stay as they are.")
        compose.onNodeWithText("How long the Timeline is kept then: 30 days. Older entries are deleted.").assertExists()
        compose.onNodeWithText("Left out, turn on yourself if you want: " + English.label(SettingRow.CLIP_PASSWORDS.title)).assertExists()
        compose.onNodeWithText("Not available on this phone: " + English.label(SettingRow.LANGUAGE.title)).assertExists()
        compose.onNodeWithText("Not known to this version: 2").assertExists()
        assertEquals(0, imported.size)
        compose.onNodeWithText("Import").performClick()
        assertEquals(listOf<Map<CopiedSetting, Any>>(changes), imported)
    }

    @Test
    fun aFileThatIsntSettingsHasNothingToImport() {
        compose.setContent { MaterialTheme { ImportDialog(SettingsFound.Problem.FROM_PC, 90, onImport = {}, onDismiss = {}) } }
        compose.onNodeWithText("These are a PC's settings. Export a file from a phone instead.").assertExists()
        compose.onNodeWithText("Import").assertDoesNotExist()
        compose.onNodeWithText("Close").assertExists()
    }

    @Test
    fun theCardShowsThreeThingsThenAndOneMoreWhichOpensPower() {
        val opened = mutableListOf<SettingsPage>()
        compose.setContent {
            Home(model(listOf(NeedsYou.NOTIFICATIONS, NeedsYou.BACKGROUND, NeedsYou.SMS, NeedsYou.PHOTOS)), onOpen = { opened += it })
        }
        compose.onNodeWithTag("settings-needs-you").assertExists()
        compose.onNodeWithText("4 things need you").assertExists()
        compose.onNodeWithTag("needs:NOTIFICATIONS").assertExists()
        compose.onNodeWithTag("needs:BACKGROUND").assertExists()
        compose.onNodeWithTag("needs:SMS").assertExists()
        compose.onNodeWithTag("needs:PHOTOS").assertDoesNotExist()
        compose.onNodeWithTag("settings-needs-more").assertTextContains("And 1 more").performScrollTo().performClick()
        assertEquals(listOf<SettingsPage>(SettingsPage.Section(SettingsSection.POWER)), opened)
    }

    @Test
    fun oneThingNeededListsItsRowEvenAfterItsButtonIsTapped() {
        // The S26 report: "1 thing needs you" with no row under it, after Allow was tapped
        // and Android didn't say yes. The row stays until Android does.
        val fixed = mutableListOf<NeedsYou>()
        compose.setContent { Home(model(listOf(NeedsYou.CALLS)), onFix = { fixed += it }) }
        compose.onNodeWithText("1 thing needs you").assertExists()
        compose.onNodeWithTag("needs:CALLS").assertExists()
        compose.onNodeWithText("Allow").performClick()
        compose.waitForIdle()
        assertEquals(listOf(NeedsYou.CALLS), fixed)
        compose.onNodeWithText("1 thing needs you").assertExists()
        compose.onNodeWithTag("needs:CALLS").assertIsDisplayed()
    }

    @Test
    fun aRowFoldsAwayOnceAndroidSaysYes() {
        var needs by mutableStateOf(listOf(NeedsYou.NOTIFICATIONS, NeedsYou.CALLS))
        compose.setContent { Home(model(needs)) }
        compose.onNodeWithText("2 things need you").assertExists()
        needs = listOf(NeedsYou.NOTIFICATIONS)
        compose.waitForIdle()
        compose.onNodeWithText("1 thing needs you").assertExists()
        compose.onNodeWithTag("needs:NOTIFICATIONS").assertExists()
        compose.onNodeWithTag("needs:CALLS").assertDoesNotExist()
        // A new need folds in under the one already there.
        needs = listOf(NeedsYou.NOTIFICATIONS, NeedsYou.SMS)
        compose.waitForIdle()
        compose.onNodeWithText("2 things need you").assertExists()
        compose.onNodeWithTag("needs:SMS").assertIsDisplayed()
    }

    @Test
    fun withSomethingOffThatNothingWantsTheLineDoesntSayEverythingsAllowed() {
        compose.setContent { Home(model(everythingAllowed = false)) }
        compose.onNodeWithTag("settings-needs-you").assertDoesNotExist()
        compose.onNodeWithTag("settings-needs-none").assertTextContains("Assist on this phone. Nothing needs you.")
    }

    @Test
    fun showingSettingsReadsAccessAgainEachTime() {
        var refreshes = 0
        var shown by mutableStateOf(true)
        var unrelated by mutableIntStateOf(0)
        compose.setContent {
            if (shown) {
                RefreshAccessOnShow { refreshes++ }
                Text("changes $unrelated")
            }
        }
        compose.waitForIdle()
        assertEquals(1, refreshes)
        // Recomposing doesn't read it again; only showing it does.
        unrelated++
        compose.waitForIdle()
        assertEquals(1, refreshes)
        shown = false
        compose.waitForIdle()
        shown = true
        compose.waitForIdle()
        assertEquals(2, refreshes)
    }

    @Test
    fun withNothingNeededItsOneQuietLine() {
        compose.setContent { Home(model()) }
        compose.onNodeWithTag("settings-needs-you").assertDoesNotExist()
        compose.onNodeWithTag("settings-needs-none").assertTextContains("Assist on this phone. Everything's allowed.")
    }

    @Test
    fun theHomeListOpensSectionsAndDevices() {
        val opened = mutableListOf<SettingsPage>()
        compose.setContent { Home(model(), onOpen = { opened += it }) }
        compose.onNodeWithText("Studio PC").performScrollTo().performClick()
        compose.onNodeWithText("Help and about").performScrollTo().performClick()
        assertEquals(listOf(SettingsPage.Device("studio"), SettingsPage.Section(SettingsSection.HELP)), opened)
    }

    @Test
    fun withNothingPairedItOffersToPairADevice() {
        var paired = 0
        compose.setContent { Home(model(devices = emptyList()), onPair = { paired++ }) }
        compose.onNodeWithText("No devices paired yet").assertExists()
        compose.onNodeWithText("Pair a device").performScrollTo().performClick()
        assertEquals(1, paired)
    }

    /** Home, search, and a long Connection page, with Settings' own back stack. */
    @Composable
    private fun Navigation(nav: SettingsNav, context: RowContext) {
        MaterialTheme {
            when (val top = nav.top) {
                SettingsPage.Home -> SettingsHome(
                    model = model(),
                    heroHeight = 52.dp,
                    bottomPadding = 24.dp,
                    highlight = nav.highlight,
                    onHighlightShown = nav::highlightShown,
                    onOpen = nav::push,
                    onSearch = { nav.push(SettingsPage.Search) },
                    onPair = {},
                    onRename = {},
                    onFix = {},
                )
                SettingsPage.Search -> SettingsSearchPage(
                    context = context,
                    devices = BOTH,
                    bottomPadding = 24.dp,
                    onBack = { nav.pop() },
                    onOpen = nav::open,
                    onOpenGuide = {},
                )
                else -> SettingsPageFrame(
                    page = top,
                    title = "Connection",
                    onBack = { nav.pop() },
                    highlight = nav.highlight,
                    onHighlightShown = nav::highlightShown,
                    bottomPadding = 24.dp,
                ) {
                    SettingsGroup(null) {
                        repeat(24) { InfoRow("filler.$it", "Filler $it") }
                        SwitchRow(key = "conn.usb", title = "USB only", hint = null, checked = false, onCheckedChange = {})
                    }
                }
            }
        }
    }

    @Test
    fun searchLandsOnTheRowItselfAndLightsIt() {
        val nav = SettingsNav(listOf(SettingsPage.Home))
        compose.setContent { Navigation(nav, GITHUB) }
        compose.onNodeWithTag("settings-search-field").performClick()
        compose.waitForIdle()
        assertEquals(SettingsPage.Search, nav.top)
        compose.onNodeWithTag("settings-search-input").performTextInput("usb only")
        compose.onNodeWithTag("search-hit:conn.usb").performClick()
        assertEquals(SettingsPage.Section(SettingsSection.CONNECTION), nav.top)
        assertEquals("conn.usb", nav.highlight?.row)
        // The page settles, scrolls the row into view, and lights it.
        compose.mainClock.advanceTimeBy(2_000)
        compose.waitForIdle()
        compose.onNodeWithTag(rowTag("conn.usb")).assertIsDisplayed()
        assertNull(nav.highlight)
        // Back goes to where the row's page opens from: the home list.
        assertEquals(listOf(SettingsPage.Home, SettingsPage.Section(SettingsSection.CONNECTION)), nav.stack.toList())
    }

    @Test
    fun thePlayBuildDoesntFindWhatItDoesntHave() {
        val nav = SettingsNav(listOf(SettingsPage.Home, SettingsPage.Search))
        compose.setContent { Navigation(nav, PLAY) }
        compose.onNodeWithTag("settings-search-input").performTextInput("github")
        compose.onNodeWithTag("settings-search-none").assertExists()
    }

    @Test
    fun aSwitchRowIsOneControlAndItsReasonIsAnother() {
        var setUp = 0
        var passwords = false
        compose.setContent {
            MaterialTheme {
                Column {
                    SettingsCardColumn {
                        SwitchRow(
                            key = "dev.manage",
                            title = "Manage apps from this PC",
                            hint = "Lets this PC clear an app's storage.",
                            checked = false,
                            onCheckedChange = {},
                            needs = Needs.ELEVATED,
                            needsMet = false,
                            onSetUp = { setUp++ },
                        )
                        SwitchRow(
                            key = "clip.pw",
                            title = "Sync copied passwords",
                            hint = null,
                            checked = false,
                            onCheckedChange = { passwords = it },
                        )
                    }
                }
            }
        }
        val isSwitch = SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Switch)
        // Off and needing Elevated: it can't be turned on, and says why with its own button.
        compose.onNodeWithText("Manage apps from this PC").assert(isSwitch).assertIsNotEnabled()
        compose.onNodeWithText("Needs Elevated").assertExists()
        compose.onNodeWithText("Set up").performClick()
        assertEquals(1, setUp)
        // The whole row is the switch: a tap on its title turns it on.
        compose.onNodeWithText("Sync copied passwords").assert(isSwitch).assertIsEnabled().performClick()
        assertEquals(true, passwords)
    }

    @Test
    fun aSwitchLeftOnCanStillBeTurnedOffWithoutElevated() {
        var on = true
        compose.setContent {
            MaterialTheme {
                SettingsCardColumn {
                    SwitchRow(
                        key = "dev.auto",
                        title = "Start the camera and microphone without asking",
                        hint = null,
                        checked = on,
                        onCheckedChange = { on = it },
                        needs = Needs.ELEVATED,
                        needsMet = false,
                        onSetUp = {},
                    )
                }
            }
        }
        compose.onNodeWithText("Start the camera and microphone without asking").assertIsEnabled().performClick()
        assertEquals(false, on)
    }
}
