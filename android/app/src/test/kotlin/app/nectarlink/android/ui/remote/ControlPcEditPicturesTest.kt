// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import android.app.Application
import android.graphics.Bitmap
import android.graphics.Canvas
import android.provider.Settings
import android.view.View
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher.Companion.expectValue
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.dp
import app.nectarlink.android.R
import app.nectarlink.android.core.Core
import app.nectarlink.android.ui.remote.pages.Act
import app.nectarlink.android.ui.remote.pages.Board
import app.nectarlink.android.ui.remote.pages.EditSheet
import app.nectarlink.android.ui.remote.pages.EditSheetContent
import app.nectarlink.android.ui.remote.pages.PageKind
import app.nectarlink.android.ui.remote.pages.PageListEdits
import app.nectarlink.android.ui.remote.pages.PageKinds
import app.nectarlink.android.ui.remote.pages.PageStage
import app.nectarlink.android.ui.remote.pages.PagesState
import app.nectarlink.android.ui.remote.pages.PagesStore
import app.nectarlink.android.ui.remote.pages.PickInto
import app.nectarlink.android.ui.theme.Appearance
import app.nectarlink.android.ui.theme.LocalReducedMotion
import app.nectarlink.android.ui.theme.NectarlinkTheme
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

/** Editing Control PC's pages, the ready pages and the sheets. With NECTARLINK_PICTURES set to a folder it saves how they look. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w393dp-h873dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@ConscryptMode(ConscryptMode.Mode.OFF)
class ControlPcEditPicturesTest {
    @get:Rule val compose = createComposeRule()

    private val app = RuntimeEnvironment.getApplication()
    private val scene = ControlPcScene(app)
    private val folder = System.getenv("NECTARLINK_PICTURES")?.let(::File)
    private val pc = ControlPcScene.pc()
    private lateinit var view: View
    private var round by mutableStateOf(0)
    private var content by mutableStateOf<@Composable () -> Unit>({})
    private var look by mutableStateOf(Appearance(theme = "bloom", mode = "light", dynamicColor = false))

    private fun start() {
        scene.paired(pc)
        compose.setContent {
            view = LocalView.current
            NectarlinkTheme(look) {
                CompositionLocalProvider(LocalReducedMotion provides true, LocalContentColor provides MaterialTheme.colorScheme.onSurface) {
                    Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) { key(round) { content() } }
                }
            }
        }
    }

    private fun show(next: @Composable () -> Unit) {
        compose.runOnUiThread {
            content = next
            round++
        }
        compose.waitForIdle()
    }

    private fun control(mode: RemoteMode = RemoteMode.Touchpad) = show {
        RemoteScreen(
            device = pc, core = scene.core, sensitivity = 1f, onBack = {}, initialMode = mode, defaultResolution = 720, defaultFrameRate = 30,
        )
    }

    private fun take(name: String, looks: List<String> = listOf("bloom-light", "graphite-dark")) {
        for (lookName in looks) {
            val (theme, mode) = lookName.split('-')
            compose.runOnUiThread { look = Appearance(theme = theme, mode = mode, dynamicColor = false) }
            compose.waitForIdle()
            val picture = compose.runOnUiThread {
                Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888).also { view.draw(Canvas(it)) }
            }
            val seen = (0 until picture.height step 7).flatMap { y -> (0 until picture.width step 11).map { picture.getPixel(it, y) } }
            assertTrue(name, seen.toSet().size > 2)
            if (folder != null) {
                folder.mkdirs()
                val metrics = app.resources.displayMetrics
                val size = "${(metrics.widthPixels / metrics.density).toInt()}x${(metrics.heightPixels / metrics.density).toInt()}-${app.resources.configuration.locales[0].language}"
                File(folder, "edit-$size-$name-$lookName.png").outputStream().use { picture.compress(Bitmap.CompressFormat.PNG, 100, it) }
            }
        }
    }

    private fun button(id: Int) = compose.onNode((hasText(app.getString(id)) or hasContentDescription(app.getString(id))) and hasClickAction())

    private fun tap(id: Int) {
        button(id).performClick()
        compose.waitForIdle()
    }

    private fun editing() {
        start()
        control()
        // On its side the Touchpad has the screen to itself until More.
        if (compose.onAllNodes(hasText(app.getString(R.string.remote_more_controls)) and hasClickAction()).fetchSemanticsNodes().isNotEmpty()) {
            tap(R.string.remote_more_controls)
        }
        tap(R.string.pages_edit)
        take("touchpad")
        button(R.string.remote_key_tab).performScrollTo()
        tap(R.string.remote_key_tab)
        take("touchpad-chosen")
        // The bar under the thumb is always there and big enough.
        compose.onNode(hasText(app.getString(R.string.pages_change)) and hasClickAction()).assertHeightIsAtLeast(48.dp)
        compose.onNode(hasText(app.getString(R.string.timeline_action_remove)) and hasClickAction()).assertHeightIsAtLeast(48.dp)
        control(RemoteMode.Presentation)
        tap(R.string.pages_edit)
        take("slides")
        control(RemoteMode.AirMouse)
        tap(R.string.pages_edit)
        take("air")
        control(RemoteMode.Screen)
        tap(R.string.pages_edit)
        take("screen")
    }

    /** Each ready page, as somebody uses it. */
    private fun readyPages() {
        val store = PagesStore(app)
        for (kind in PageKind.entries.filter { !it.standard }) {
            val (pages, id) = checkNotNull(PageListEdits.add(PageKinds.standard(), kind, app::getString))
            store.save(pages)
            store.setLastPage(pc.id, id)
            control()
            // More pages than fit scroll: the one in use is in sight.
            compose.onNode(isSelected() and expectValue(SemanticsProperties.Role, Role.Tab)).assertIsDisplayed()
            take(kind.saved)
        }
    }

    @Test
    fun `editing on a phone`() = editing()

    @Test
    @Config(qualifiers = "w360dp-h640dp-xhdpi")
    fun `editing on a small phone`() = editing()

    @Test
    @Config(qualifiers = "w1280dp-h800dp-land-mdpi")
    fun `editing on a tablet`() = editing()

    @Test
    @Config(qualifiers = "w800dp-h360dp-land-xhdpi")
    fun `editing on its side`() = editing()

    @Test
    @Config(qualifiers = "ar-ldrtl-w360dp-h800dp-xhdpi")
    fun `editing in Arabic`() = editing()

    @Test
    @Config(qualifiers = "de-w360dp-h800dp-xhdpi", fontScale = 1.5f)
    fun `editing in German with large text`() = editing()

    @Test
    fun `the ready pages on a phone`() {
        start()
        readyPages()
    }

    @Test
    @Config(qualifiers = "w360dp-h640dp-xhdpi")
    fun `the ready pages on a small phone`() {
        start()
        readyPages()
    }

    @Test
    @Config(qualifiers = "w1280dp-h800dp-land-mdpi")
    fun `the ready pages on a tablet`() {
        start()
        readyPages()
    }

    @Test
    @Config(qualifiers = "w800dp-h360dp-land-xhdpi")
    fun `the ready pages on its side`() {
        start()
        readyPages()
    }

    @Test
    @Config(qualifiers = "w873dp-h393dp-land-xhdpi")
    fun `full screen and its sides`() {
        // A phone that turns by itself opens it in full screen on its side.
        Settings.System.putInt(app.contentResolver, Settings.System.ACCELEROMETER_ROTATION, 1)
        start()
        control(RemoteMode.Screen)
        take("sides")
        tap(R.string.pages_edit)
        take("sides-editing")
    }

    @Test
    fun `the sheets`() {
        start()
        sheets()
    }

    /** The page, editing it and its sheets on a narrow phone, to see that every text fits. */
    private fun texts() {
        start()
        control()
        take("texts-touchpad")
        tap(R.string.pages_edit)
        button(R.string.remote_key_tab).performScrollTo()
        tap(R.string.remote_key_tab)
        take("texts-editing")
        sheets()
        readyPages()
    }

    @Test
    @Config(qualifiers = "de-w360dp-h800dp-xhdpi")
    fun `the texts in German`() = texts()

    @Test
    @Config(qualifiers = "ar-ldrtl-w360dp-h800dp-xhdpi")
    fun `the texts in Arabic`() = texts()

    @Test
    @Config(qualifiers = "ru-w360dp-h800dp-xhdpi")
    fun `the texts in Russian`() = texts()

    @Test
    @Config(qualifiers = "ja-w360dp-h800dp-xhdpi")
    fun `the texts in Japanese`() = texts()

    private fun sheets() {
        val state = PagesState(PagesStore(app), pc.id, setOf(pc.id))
        state.edit()
        state.selected = "tab"
        val into = PickInto.NewButton
        val sheets = listOf(
            "pick" to EditSheet.Pick(into),
            "combination" to EditSheet.Combination(into),
            "text" to EditSheet.Text(into),
            "steps" to EditSheet.Steps(into, listOf(Act.Named("copy"), Act.Named("paste"))),
            "change" to EditSheet.Change,
            "name" to EditSheet.Name,
            "more" to EditSheet.More,
            "pages" to EditSheet.Pages,
            "add-page" to EditSheet.AddPage,
            "pad" to EditSheet.Pad,
        )
        for ((name, sheet) in sheets) {
            show {
                val stage = PageStage(
                    device = pc, core = scene.core, pages = state.pages, sensitivity = 1f, utteranceJoiner = UtteranceJoiner(), active = false,
                    access = Core.RemoteAccess.Allowed, onStatus = {}, onGoTo = {}, onBusyChange = {}, onSwipeLockChange = {}, onVolumeButtons = {},
                )
                Column { EditSheetContent(sheet, state, state.pages.page("touchpad")!!, Board.ROWS, stage, onPage = {}) }
            }
            take("sheet-$name")
        }
    }
}
