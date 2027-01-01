// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote.pages

import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/**
 * The pages as JSON: `{ "format": 1, "first": "last" or a page, "pages": [...], "screens": { pc: ... } }`.
 * Names in it are the enums' `saved` and the actions' ids: never rename one.
 */
internal object PagesJson {
    /** What this version writes. A newer one is refused whole: its names may mean something else. */
    const val FORMAT = 1

    private const val LAST = "last"

    /** Deeper than this, steps in steps, isn't something the app wrote. */
    private const val DEEPEST = 2

    fun write(pages: ControlPages): String = JSONObject()
        .put("format", FORMAT)
        .put("first", (pages.first as? OpensFirst.Page)?.id ?: LAST)
        .put("pages", JSONArray(pages.pages.map(::page)))
        .put("screens", JSONObject().also { all -> pages.screens.forEach { (pc, screen) -> all.put(pc, screen(screen)) } })
        .toString()

    /** Reads what [write] wrote, put right by [PageRules]; null when it's damaged or from a newer version. */
    fun read(text: String): ControlPages? = try {
        val file = JSONObject(text)
        if (file.getInt("format") != FORMAT) {
            null
        } else {
            val first = file.getString("first")
            val screens = file.optJSONObject("screens") ?: JSONObject()
            PageRules.mended(
                ControlPages(
                    pages = file.getJSONArray("pages").objects().map(::readPage),
                    first = if (first == LAST) OpensFirst.LastUsed else OpensFirst.Page(first),
                    screens = screens.keys().asSequence().associateWith { readScreen(screens.getJSONObject(it)) },
                ),
            )
        }
    } catch (_: JSONException) {
        null
    } catch (_: Damaged) {
        null
    } catch (_: StackOverflowError) {
        // Nested thousands deep: not something the app wrote.
        null
    }

    private class Damaged : Exception()

    // ---- Writing ----

    private fun page(page: ControlPage): JSONObject {
        val pad = page.pad
        return JSONObject()
            .put("id", page.id)
            .put("kind", page.kind.saved)
            .putOpt("name", page.name)
            .put("surface", page.surface.saved)
            .put("rows", JSONArray(page.rows.map(::row)))
            .put(
                "pad",
                JSONObject()
                    .put("moves", pad.moves.saved)
                    // As written, not as the nearest double: 1.1, not 1.10000002.
                    .put("speed", pad.speed.toString().toDouble())
                    .put("strip", pad.strip.saved)
                    .put("strip_flipped", pad.stripFlipped)
                    .put("zoom_buttons", pad.zoomButtons)
                    .put("below", pad.below),
            )
            .put("gestures", JSONObject().also { all -> page.gestures.forEach { (gesture, act) -> all.put(gesture.saved, act(act)) } })
            .putOpt("volume_up", page.volume.up?.let(::act))
            .putOpt("volume_down", page.volume.down?.let(::act))
            .put("buzz", page.buzz.saved)
            .put("hidden", page.hidden)
            .putOpt("screen", page.screen?.let(::screen))
    }

    private fun screen(screen: ScreenButtons): JSONObject = JSONObject()
        .put("bar", row(screen.bar))
        .put("left", row(screen.left))
        .put("right", row(screen.right))
        .put("in_menu", JSONArray(screen.inMenu))
        .put("touchpad", screen.touchpad)

    private fun row(row: ButtonRow): JSONObject = JSONObject()
        .put("buttons", JSONArray(row.buttons.map(::button)))
        .put("size", row.size.saved)
        .put("with_keyboard", row.withKeyboard)

    private fun button(button: PageButton): JSONObject = act(button.act)
        .put("id", button.id)
        .put("width", button.width)
        .put("press", button.press.saved)
        .putOpt("name", button.name)

    private fun act(act: Act): JSONObject {
        val json = JSONObject()
        return when (act) {
            is Act.Named -> json.put("do", act.id)
            is Act.Combo -> json.put("keys", act.chord.toString())
            is Act.Typed -> json.put("text", act.text).put("off", act.off)
            is Act.Steps -> json.put("steps", JSONArray(act.steps.map(::act))).put("off", act.off)
            is Act.GoTo -> json.put("page", act.page)
            is Act.Deck -> json.put("deck", act.tile).put("pc", act.pc)
        }
    }

    // ---- Reading ----

    private fun readPage(json: JSONObject): ControlPage {
        val pad = json.getJSONObject("pad")
        val gestures = json.getJSONObject("gestures")
        val page = ControlPage(
            id = json.getString("id"),
            kind = one(PageKind.entries, json.getString("kind")) { it.saved },
            name = json.text("name"),
            surface = one(Surface.entries, json.getString("surface")) { it.saved },
            rows = json.getJSONArray("rows").objects().map(::readRow),
            pad = PadOptions(
                moves = one(Moves.entries, pad.getString("moves")) { it.saved },
                speed = pad.getDouble("speed").toFloat(),
                strip = one(Strip.entries, pad.getString("strip")) { it.saved },
                stripFlipped = pad.getBoolean("strip_flipped"),
                zoomButtons = pad.getBoolean("zoom_buttons"),
                below = pad.getBoolean("below"),
            ),
            volume = VolumeActs(up = json.optJSONObject("volume_up")?.let { readAct(it) }, down = json.optJSONObject("volume_down")?.let { readAct(it) }),
            buzz = one(Buzz.entries, json.getString("buzz")) { it.saved },
            hidden = json.getBoolean("hidden"),
            screen = json.optJSONObject("screen")?.let(::readScreen),
        )
        // Through `with`, so one that's the gesture's own doesn't count as a change.
        return gestures.keys().asSequence().fold(page) { so, name ->
            so.with(one(PadGesture.entries, name) { it.saved }, readAct(gestures.getJSONObject(name)))
        }
    }

    private fun readScreen(json: JSONObject): ScreenButtons = ScreenButtons(
        bar = readRow(json.getJSONObject("bar")),
        left = readRow(json.getJSONObject("left")),
        right = readRow(json.getJSONObject("right")),
        inMenu = json.getJSONArray("in_menu").let { names -> (0 until names.length()).map { names.getString(it) } },
        touchpad = json.getBoolean("touchpad"),
    )

    private fun readRow(json: JSONObject): ButtonRow = ButtonRow(
        buttons = json.getJSONArray("buttons").objects().map { button ->
            PageButton(
                id = button.getString("id"),
                act = readAct(button),
                width = button.getInt("width"),
                press = one(Press.entries, button.getString("press")) { it.saved },
                name = button.text("name"),
            )
        },
        size = one(RowSize.entries, json.getString("size")) { it.saved },
        withKeyboard = json.getBoolean("with_keyboard"),
    )

    private fun readAct(json: JSONObject, depth: Int = 0): Act {
        if (depth >= DEEPEST) throw Damaged()
        return when {
            json.has("do") -> Act.Named(json.getString("do"))
            json.has("keys") -> Act.Combo(Chord.parse(json.getString("keys")) ?: throw Damaged())
            json.has("text") -> Act.Typed(json.getString("text").take(ActLimits.TEXT), json.getBoolean("off"))
            json.has("steps") -> Act.Steps(
                json.getJSONArray("steps").objects().map { readAct(it, depth + 1) }.take(ActLimits.STEPS),
                json.getBoolean("off"),
            )
            json.has("page") -> Act.GoTo(json.getString("page"))
            json.has("deck") -> Act.Deck(pc = json.getString("pc"), tile = json.getString("deck"))
            else -> throw Damaged()
        }
    }

    private fun <T> one(all: List<T>, name: String, saved: (T) -> String): T = all.firstOrNull { saved(it) == name } ?: throw Damaged()

    private fun JSONObject.text(name: String): String? = if (has(name)) getString(name).take(MOST_NAME).ifBlank { null } else null

    private fun JSONArray.objects(): List<JSONObject> = (0 until length()).map { getJSONObject(it) }

    /** Letters of a page's or a button's name. */
    const val MOST_NAME = 24
}
