// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The pages come back from storage as they went in, and nothing damaged gets through. */
class PagesJsonTest {
    private val everything = ControlPages(
        pages = PageKinds.standard().pages + PageKinds.fresh(PageKind.TV, "own_1").copy(
            name = "Sofa",
            hidden = true,
            buzz = Buzz.STRONG,
            pad = PadOptions(Moves.PAGE, 1.1f, Strip.LEFT, stripFlipped = true, zoomButtons = false, below = true),
            volume = VolumeActs(up = Act.Typed("hello"), down = null),
            rows = listOf(
                ButtonRow(
                    listOf(
                        PageButton("b1", Act.Combo(Chord.of("ctrl+shift+=")), width = 2, press = Press.STAYS, name = "Bigger"),
                        PageButton("b2", Act.Steps(listOf(Act.Named("copy"), Act.Typed("x\n\"y\"")), off = true)),
                        PageButton("b3", Act.GoTo("slides")),
                        PageButton("b4", Act.Deck(pc = "pc-1", tile = "8f1c")),
                    ),
                    size = RowSize.TALL,
                    withKeyboard = true,
                ),
            ),
        ),
        first = OpensFirst.Page("slides"),
        screens = mapOf("pc-1" to PageKinds.screen().copy(inMenu = listOf("undo"), touchpad = false)),
    )

    @Test
    fun `what's written is read back the same`() {
        assertEquals(everything, PagesJson.read(PagesJson.write(everything)))
        assertEquals(PageKinds.standard(), PagesJson.read(PagesJson.write(PageKinds.standard())))
    }

    @Test
    fun `every kind of page is kept`() {
        for (kind in PageKind.entries.filter { !it.standard }) {
            val pages = PageKinds.standard().let { it.copy(pages = it.pages + PageKinds.fresh(kind, "own_1") { "a name" }) }
            assertEquals(kind.saved, pages, PagesJson.read(PagesJson.write(pages)))
        }
    }

    @Test
    fun `damaged or newer pages aren't read`() {
        val good = PagesJson.write(everything)
        assertNull(PagesJson.read(""))
        assertNull(PagesJson.read("[]"))
        assertNull(PagesJson.read(good.dropLast(20)))
        assertNull(PagesJson.read(JSONObject(good).put("format", PagesJson.FORMAT + 1).toString()))
        assertNull(PagesJson.read(good.replace("\"tv\"", "\"from the future\"")))
        assertNull(PagesJson.read(good.replace("ctrl+shift+=", "ctrl+hyper+=")))
        assertNull(PagesJson.read("{\"a\":".repeat(300_000)))
        for (field in listOf("pages", "format", "first")) assertNull(field, PagesJson.read(JSONObject(good).apply { remove(field) }.toString()))
    }

    @Test
    fun `an action from a newer version is kept for when the app knows it`() {
        val page = PageKinds.fresh(PageKind.EMPTY, "own_1").let { it.copy(rows = it.rows + ButtonRow(listOf(PageButton("b1", Act.Named("teleport"))))) }
        val read = checkNotNull(PagesJson.read(PagesJson.write(ControlPages(PageKinds.standard().pages + page))))
        assertEquals(page, read.page("own_1"))
        assertEquals(Lack.NEWER_PHONE, PcAbilities("pc", "PC").lacks(Act.Named("teleport"), read))
    }

    @Test
    fun `steps inside steps are not something the app wrote`() {
        val steps = Act.Steps(listOf(Act.Steps(listOf(Act.Named("copy")))))
        val pages = PageKinds.standard().let { all -> all.copy(pages = all.pages.map { it.with(PadGesture.HOLD, steps) }) }
        assertNull(PagesJson.read(PagesJson.write(pages)))
    }

    @Test
    fun `texts and steps never show up when something is printed`() {
        val secret = "my address"
        val printed = listOf(Act.Typed(secret), Act.Steps(listOf(Act.Typed(secret))), Order.Text(secret)).joinToString()
        assertFalse(printed, secret in printed)
        assertTrue(secret in PagesJson.write(everything.copy(pages = everything.pages.map { it.with(PadGesture.HOLD, Act.Typed(secret)) })))
    }

    /** Renaming one loses what people set. */
    @Test
    fun `saved names stay as they are`() {
        assertEquals(
            "refresh full_screen close_window switch_window close_tab new_tab reopen_tab back forward task_view show_desktop search " +
                "notifications desktop_next desktop_previous app_next app_previous lock screenshot copy paste cut undo redo save find " +
                "select_all play previous_track next_track volume_down volume_up mute left_click middle_click right_click scroll_up " +
                "scroll_down zoom_in zoom_out ctrl alt shift win escape tab enter space backspace delete left up down right home end " +
                "page_up page_down print_screen insert slide_next slide_previous slide_start slide_stop slide_black keyboard dictate " +
                "keep_aiming touch_or_mouse monitor quality send_clipboard next_page previous_page nothing",
            Actions.all.joinToString(" ") { it.id },
        )
        assertEquals("touchpad air_mouse slides screen video tv drawing game empty", PageKind.entries.joinToString(" ") { it.saved })
        assertEquals(
            "tap hold tap_2 spread pinch tap_3 up_3 down_3 left_3 right_3 tap_4 up_4 down_4 left_4 right_4",
            PadGesture.entries.joinToString(" ") { it.saved },
        )
        assertEquals("touchpad air_mouse laser screen none", Surface.entries.joinToString(" ") { it.saved })
        assertEquals("once held stays", Press.entries.joinToString(" ") { it.saved })
        assertEquals("slim normal big tall", RowSize.entries.joinToString(" ") { it.saved })
        assertEquals("pointer page arrows", Moves.entries.joinToString(" ") { it.saved })
        assertEquals("left right hidden", Strip.entries.joinToString(" ") { it.saved })
        assertEquals("off light strong", Buzz.entries.joinToString(" ") { it.saved })
    }

    @Test
    fun `every action named in the code is there`() {
        assertEquals(Actions.all.size, Actions.all.map { it.id }.toSet().size)
        val used = PageKind.entries.flatMap { kind ->
            val page = PageKinds.fresh(kind)
            page.buttons.map { it.act } + page.gestures.values + listOfNotNull(page.volume.up, page.volume.down)
        } + PadGesture.entries.map { it.standard } + PageKinds.STANDARD_BAR.map { Act.Named(it) }
        for (act in used) if (act is Act.Named) assertTrue(act.id, Actions.of(act.id) != null)
    }
}
