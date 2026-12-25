// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.clipboard

/**
 * What text, links, pictures and files dropped onto NectarLink from another
 * app (#1237), or text sent from another app's selection menu, hand to the
 * share path in [SendActivity]. Decided here without Android types, so it can
 * be tested; [U] is the content URI type.
 */
internal object ShareDrops {
    /** A ClipData item holding an Intent (ClipDescription.MIMETYPE_TEXT_INTENT): nothing to send. */
    const val MIME_INTENT = "text/vnd.android.intent"

    /** Links that go as text, like a link shared from a browser. */
    private val TEXT_SCHEMES = setOf("http", "https", "geo")

    /** One dropped item: a content stream we may read, or text (a dragged link is text). */
    data class Item<U>(val stream: U? = null, val text: String? = null, val html: String? = null)

    /** What the drop sends, shaped like a share from another app. */
    sealed interface Plan<out U> {
        /** Files: one goes like one shared file, several like several. */
        data class Files<U>(val uris: List<U>) : Plan<U>

        /** Text or a link, with its HTML when one item carried it. */
        data class Text(val text: String, val html: String?) : Plan<Nothing>
    }

    /** Whether a drag holding [mimeTypes] has anything NectarLink could send. */
    fun accepts(mimeTypes: Collection<String>): Boolean =
        mimeTypes.any { it.isNotBlank() && !it.equals(MIME_INTENT, ignoreCase = true) }

    /**
     * One ClipData item as something to send: a content [uri] we were granted
     * ([readable]) is a stream; otherwise its [text], or a web or map link
     * given only as a URI. Anything else (a file path, an unreadable stream
     * with no text) is nothing.
     */
    fun <U> item(uri: U?, scheme: String?, uriText: String?, readable: Boolean, text: CharSequence?, html: String?): Item<U>? {
        val lowerScheme = scheme?.lowercase()
        if (uri != null && lowerScheme == "content" && readable) return Item(stream = uri)
        val plain = text?.toString()?.takeIf { it.isNotBlank() }
            ?: uriText?.takeIf { uri != null && lowerScheme in TEXT_SCHEMES && it.isNotBlank() }
            ?: return null
        return Item(text = plain, html = html?.takeIf { it.isNotBlank() })
    }

    /**
     * What [items] send: their streams when there are any (like a share, a
     * file's caption doesn't go with it), else their text, one item per line.
     * Null when there's nothing.
     */
    fun <U> plan(items: List<Item<U>>): Plan<U>? {
        val streams = items.mapNotNull { it.stream }.distinct()
        if (streams.isNotEmpty()) return Plan.Files(streams)
        val texts = items.filter { !it.text.isNullOrBlank() }
        if (texts.isEmpty()) return null
        return Plan.Text(
            text = texts.joinToString("\n") { it.text.orEmpty() },
            html = texts.singleOrNull()?.html,
        )
    }

    /** The text another app's selection menu sent (ACTION_PROCESS_TEXT), or null when blank. */
    fun selectedText(text: CharSequence?): String? = text?.toString()?.takeIf { it.isNotBlank() }

    /**
     * The device a drop goes to, when it's known before the drop: [explicit]
     * (the chat's device), else the one the share sheet would use on its own,
     * the only connected device or, with none connected, the only paired one.
     * Null when the user picks, or the text goes to every connected device.
     */
    fun <D> knownTarget(explicit: D?, devices: List<D>, online: (D) -> Boolean): D? =
        explicit ?: devices.filter(online).ifEmpty { devices }.singleOrNull()
}
