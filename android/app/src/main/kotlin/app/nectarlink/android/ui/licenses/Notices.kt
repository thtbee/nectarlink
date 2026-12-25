// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.licenses

import android.content.res.AssetManager
import java.io.EOFException
import java.io.InputStream
import org.json.JSONArray
import org.json.JSONObject

/** The lists on the Licenses page, in its order. [key] is what the build calls each. */
internal enum class NoticePart(val key: String) {
    APP("app"),
    ASSET("asset"),
    LIBRARY("library"),
    CRATE("crate"),
}

/** Where a license text is in the file that has them all, in bytes. */
internal data class TextPlace(val offset: Int, val length: Int)

/** One thing the app is made with, and the license texts that come with it. */
internal data class Notice(
    val part: NoticePart,
    val name: String,
    /** Empty for what has no version, like a font. */
    val version: String,
    val license: String,
    /** The project's address, only ever shown as text: the Google Play build links no code. */
    val url: String,
    val texts: List<TextPlace>,
)

/**
 * What the app is made with, as the build found it (`BundleNotices` in `app/build.gradle.kts`):
 * `licenses/index.json` lists it, and `licenses/texts.txt` has every license text once, so
 * the list opens without reading the texts.
 */
internal class Notices(val entries: List<Notice>) {
    fun of(part: NoticePart): List<Notice> = entries.filter { it.part == part }

    fun find(name: String, version: String): Notice? = entries.firstOrNull { it.name == name && it.version == version }

    companion object {
        private const val INDEX = "licenses/index.json"
        private const val TEXTS = "licenses/texts.txt"

        /** Reads the list. Blocking: not on the main thread. */
        fun load(assets: AssetManager): Notices = parse(assets.open(INDEX).use { it.readBytes().decodeToString() })

        /** Reads [notice]'s license texts. Blocking: not on the main thread. */
        fun texts(assets: AssetManager, notice: Notice): List<String> =
            notice.texts.map { place -> assets.open(TEXTS).use { it.readText(place) } }

        fun parse(index: String): Notices {
            val json = JSONObject(index)
            val places = json.getJSONArray("texts").let { all ->
                List(all.length()) { all.getJSONArray(it).let { place -> TextPlace(place.getInt(0), place.getInt(1)) } }
            }
            val entries = json.getJSONArray("entries")
            return Notices(
                List(entries.length()) { i ->
                    val entry = entries.getJSONObject(i)
                    val part = entry.getString("part")
                    Notice(
                        part = NoticePart.entries.first { it.key == part },
                        name = entry.getString("name"),
                        version = entry.getString("version"),
                        license = entry.getString("license"),
                        url = entry.getString("url"),
                        texts = entry.getJSONArray("texts").ints().map(places::get),
                    )
                },
            )
        }

        private fun JSONArray.ints(): List<Int> = List(length()) { getInt(it) }
    }
}

/** The text at [place] in this stream, which is at its start. */
internal fun InputStream.readText(place: TextPlace): String {
    var ahead = place.offset.toLong()
    while (ahead > 0) {
        val skipped = skip(ahead)
        when {
            skipped > 0 -> ahead -= skipped
            // It may skip nothing before the end, too: reading tells the two apart.
            read() >= 0 -> ahead--
            else -> throw EOFException("the texts end before ${place.offset}")
        }
    }
    val bytes = ByteArray(place.length)
    var at = 0
    while (at < bytes.size) {
        val count = read(bytes, at, bytes.size - at)
        if (count < 0) throw EOFException("the texts end inside the one at ${place.offset}")
        at += count
    }
    return bytes.decodeToString()
}

/** A line this long was cut to fit a page's columns, and goes on in the next one. */
private const val FULL_LINE = 45

/** A copyright line, which stands alone. */
private val COPYRIGHT = Regex("""(copyright\s+(\(c\)|©|\d{4})|©).*""", RegexOption.IGNORE_CASE)

/** A line that starts with a list's mark, a letter or a number. */
private val LIST_LINE = Regex("""([-*•]|\(?[0-9A-Za-z]{1,3}[.)])\s.*""")

/**
 * [text] in paragraphs for a phone's width: the lines a paragraph was cut into are joined
 * again, so it wraps where the screen does. Only spaces and line breaks change. Each
 * paragraph is a piece of its own, so the longest license scrolls as lightly as a short one.
 */
internal fun paragraphs(text: String): List<String> {
    val done = mutableListOf<String>()
    val current = StringBuilder()
    var before = ""
    for (raw in text.lineSequence()) {
        val line = raw.trim()
        if (line.isEmpty()) {
            if (current.isNotEmpty()) done += current.toString()
            current.clear()
        } else {
            if (current.isNotEmpty()) {
                val goesOn = before.length >= FULL_LINE && before.any { it.isLetter() } &&
                    listOf(before, line).none { COPYRIGHT.matches(it) } && !LIST_LINE.matches(line)
                current.append(if (goesOn) ' ' else '\n')
            }
            current.append(line)
        }
        before = line
    }
    if (current.isNotEmpty()) done += current.toString()
    return done
}
