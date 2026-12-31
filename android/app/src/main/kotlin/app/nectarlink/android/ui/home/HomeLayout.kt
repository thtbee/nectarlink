// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import androidx.compose.runtime.Immutable
import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.abs

/** Stable card identifiers for Android's customizable Home (#476). */
object HomeCardIds {
    const val PC = "pc"
    const val PEER = "peer"
    const val NOW_PLAYING = "nowPlaying"
    const val CONTROL = "control"
    const val SEND = "send"
    const val SOUND = "sound"
    const val SYSTEM_POWER = "systemPower"
    const val LOCAL_SEND = "localSend"
    const val CLIPBOARD = "clipboard"
    const val TIMELINE = "timeline"

    // Live cards: there only while something is going on.
    const val SEND_QUEUE = "sendQueue"
    const val TRANSFERS = "transfers"

    /** The live cards, in their default order. They move and resize but can't be hidden. */
    val LIVE: List<String> = listOf(SEND_QUEUE, TRANSFERS)
}

/** Stable item identifiers inside cards that support "Choose what it shows". */
object HomeCardItemIds {
    // Control card
    const val REMOTE = "remote"
    const val DECK = "deck"
    const val DESK = "desk"
    const val WEBCAM = "webcam"

    // Send card
    const val SEND_FILES = "sendFiles"
    const val SEND_FOLDER = "sendFolder"
    const val SEND_CLIPBOARD = "sendClipboard"
    const val BROWSE_PC_FILES = "browsePcFiles"
    const val CHAT = "chat"
    const val SHARE_WIFI = "shareWifi"

    // System & power card
    const val RADIOS = "radios"
    const val BRIGHTNESS = "brightness"
    const val RECORD = "record"
    const val RING = "ring"
    const val UNLOCK = "unlock"
    const val LOCK = "lock"
    const val SLEEP = "sleep"
    const val HIBERNATE = "hibernate"
    const val SHUTDOWN = "shutdown"
    const val RESTART = "restart"
    const val SCREEN_OFF = "screenOff"

    // Peer card (paired Android phone/tablet)
    const val PEER_RING = "ring"
    const val PEER_SEND_FILES = "sendFiles"
    const val PEER_SEND_CLIPBOARD = "sendClipboard"
    const val PEER_CHAT = "chat"
    const val PEER_CONTROL = "control"
    const val PEER_SCREEN = "seeScreen"
}

/** Named card size steps; each card only exposes the sizes designed for it. */
enum class CardSize(val wire: String) {
    S("s"),
    M("m"),
    L("l");

    companion object {
        fun fromWire(value: String?): CardSize? =
            entries.firstOrNull { it.wire.equals(value, ignoreCase = true) }
    }
}

/** Which kind of paired device a Home layout belongs to. */
enum class HomeDeviceKind(val key: String) {
    PC("pc"),
    PEER("peer"),
}

/** Band placement produced by [normalize] and [layoutBands]. */
enum class CardBand {
    TOP_WIDE,
    LANE,
    BOTTOM_WIDE,
}

/** Catalogue entry describing one Home card's capabilities and defaults. */
@Immutable
data class CardSpec(
    val id: String,
    val sizes: List<CardSize>,
    val defaultSize: CardSize,
    val defaultLane: Int = 0,
    val allowWide: Boolean = false,
    val hideable: Boolean = true,
    val defaultHidden: Boolean = false,
    val defaultAutoHide: Boolean = false,
    val supportsAutoHide: Boolean = false,
    val defaultItems: List<String> = emptyList(),
    /** Items "Choose what it shows" lists unticked: off until the user picks them. */
    val optionalItems: List<String> = emptyList(),
) {
    /** Every item the card can show: the default ones in their order, then the optional ones. */
    val choosableItems: List<String>
        get() = defaultItems + optionalItems
}

/** One card's persisted layout settings. */
@Immutable
data class HomeCardEntry(
    val id: String,
    val lane: Int = 0,
    val size: CardSize = CardSize.M,
    val wide: Boolean = false,
    val hidden: Boolean = false,
    val folded: Boolean = false,
    val autoHide: Boolean = false,
    val items: List<String>? = null,
)

/** One device's (or kind default's) persisted Home layout. */
@Immutable
data class HomeLayout(
    val v: Int = CURRENT_VERSION,
    val columns: Int = DEFAULT_COLUMNS,
    val weights: Map<Int, List<Int>> = DEFAULT_WEIGHTS,
    val cards: List<HomeCardEntry>,
) {
    companion object {
        /**
         * 2: Control comes before Now playing in the PC default.
         * 3: from test builds, with the main actions on the PC's own card.
         * 4: every action is on Control, Send or System & power again, as in version 2
         * (see [HomeLayoutRules.normalizeLoaded]).
         * 5: See screen is on another phone's card.
         * 6: the PC's brightness is on System & power, unless its items were picked.
         */
        const val CURRENT_VERSION = 6
        const val MIN_COLUMNS = 1
        const val MAX_COLUMNS = 3
        const val DEFAULT_COLUMNS = 2
        val DEFAULT_WEIGHTS: Map<Int, List<Int>> = mapOf(
            2 to listOf(3, 2),
            3 to listOf(2, 1, 1),
        )
    }
}

/** Visible cards grouped into top wide band, equal-width lanes, and bottom wide band. */
@Immutable
data class NormalizedBands(
    val topWide: List<HomeCardEntry>,
    val lanes: List<List<HomeCardEntry>>,
    val bottomWide: List<HomeCardEntry>,
)

/** Result of loading and normalizing a serialized Home layout. */
@Immutable
data class LoadLayoutResult(
    val layout: HomeLayout,
    val newCardIds: Set<String>,
    val corrupt: Boolean,
)

/** Pure layout rules shared conceptually with desktop `home_layout.rs`. */
object HomeLayoutRules {

    private val pcCatalogue: List<CardSpec> = listOf(
        CardSpec(
            id = HomeCardIds.PC,
            sizes = listOf(CardSize.S, CardSize.M, CardSize.L),
            defaultSize = CardSize.M,
            defaultLane = 0,
            allowWide = true,
            hideable = false,
        ),
        CardSpec(
            id = HomeCardIds.CONTROL,
            sizes = listOf(CardSize.S, CardSize.M),
            defaultSize = CardSize.M,
            defaultLane = 0,
            allowWide = true,
            hideable = true,
            defaultItems = listOf(
                HomeCardItemIds.REMOTE,
                HomeCardItemIds.DECK,
                HomeCardItemIds.DESK,
                HomeCardItemIds.WEBCAM,
            ),
        ),
        CardSpec(
            id = HomeCardIds.NOW_PLAYING,
            sizes = listOf(CardSize.S, CardSize.M, CardSize.L),
            defaultSize = CardSize.M,
            defaultLane = 1,
            allowWide = true,
            hideable = true,
            defaultAutoHide = true,
            supportsAutoHide = true,
        ),
        liveCard(HomeCardIds.SEND_QUEUE),
        liveCard(HomeCardIds.TRANSFERS),
        CardSpec(
            id = HomeCardIds.SEND,
            sizes = listOf(CardSize.S, CardSize.M),
            defaultSize = CardSize.M,
            defaultLane = 0,
            allowWide = true,
            hideable = true,
            defaultItems = listOf(
                HomeCardItemIds.SEND_FILES,
                HomeCardItemIds.SEND_FOLDER,
                HomeCardItemIds.SEND_CLIPBOARD,
                HomeCardItemIds.BROWSE_PC_FILES,
                HomeCardItemIds.CHAT,
            ),
            // For a few times a year: only once it's picked.
            optionalItems = listOf(HomeCardItemIds.SHARE_WIFI),
        ),
        CardSpec(
            id = HomeCardIds.SOUND,
            sizes = listOf(CardSize.S, CardSize.M),
            defaultSize = CardSize.M,
            defaultLane = 1,
            allowWide = false,
            hideable = true,
        ),
        CardSpec(
            id = HomeCardIds.SYSTEM_POWER,
            sizes = listOf(CardSize.S, CardSize.M),
            defaultSize = CardSize.M,
            defaultLane = 1,
            allowWide = false,
            hideable = true,
            defaultItems = listOf(
                HomeCardItemIds.RADIOS,
                HomeCardItemIds.BRIGHTNESS,
                HomeCardItemIds.RECORD,
                HomeCardItemIds.RING,
                HomeCardItemIds.UNLOCK,
                HomeCardItemIds.LOCK,
                HomeCardItemIds.SLEEP,
                HomeCardItemIds.HIBERNATE,
                HomeCardItemIds.SHUTDOWN,
                HomeCardItemIds.RESTART,
            ),
            optionalItems = listOf(HomeCardItemIds.SCREEN_OFF),
        ),
        CardSpec(
            id = HomeCardIds.LOCAL_SEND,
            sizes = listOf(CardSize.M),
            defaultSize = CardSize.M,
            defaultLane = 1,
            allowWide = false,
            hideable = true,
        ),
        CardSpec(
            id = HomeCardIds.CLIPBOARD,
            sizes = listOf(CardSize.S, CardSize.M),
            defaultSize = CardSize.M,
            defaultLane = 0,
            allowWide = false,
            hideable = true,
        ),
        CardSpec(
            id = HomeCardIds.TIMELINE,
            sizes = listOf(CardSize.S, CardSize.M),
            defaultSize = CardSize.M,
            defaultLane = 1,
            allowWide = true,
            hideable = true,
        ),
    )

    private val peerCatalogue: List<CardSpec> = listOf(
        CardSpec(
            id = HomeCardIds.PEER,
            sizes = listOf(CardSize.S, CardSize.M),
            defaultSize = CardSize.M,
            defaultLane = 0,
            allowWide = true,
            hideable = false,
            defaultItems = listOf(
                HomeCardItemIds.PEER_SCREEN,
                HomeCardItemIds.PEER_CONTROL,
                HomeCardItemIds.PEER_SEND_FILES,
                HomeCardItemIds.PEER_SEND_CLIPBOARD,
                HomeCardItemIds.PEER_RING,
                HomeCardItemIds.PEER_CHAT,
            ),
        ),
        CardSpec(
            id = HomeCardIds.NOW_PLAYING,
            sizes = listOf(CardSize.S, CardSize.M, CardSize.L),
            defaultSize = CardSize.M,
            defaultLane = 1,
            allowWide = true,
            hideable = true,
            defaultAutoHide = true,
            supportsAutoHide = true,
        ),
        liveCard(HomeCardIds.SEND_QUEUE),
        liveCard(HomeCardIds.TRANSFERS),
        CardSpec(
            id = HomeCardIds.LOCAL_SEND,
            sizes = listOf(CardSize.M),
            defaultSize = CardSize.M,
            defaultLane = 1,
            allowWide = false,
            hideable = true,
        ),
        CardSpec(
            id = HomeCardIds.CLIPBOARD,
            sizes = listOf(CardSize.S, CardSize.M),
            defaultSize = CardSize.M,
            defaultLane = 0,
            allowWide = false,
            hideable = true,
        ),
        CardSpec(
            id = HomeCardIds.TIMELINE,
            sizes = listOf(CardSize.S, CardSize.M),
            defaultSize = CardSize.M,
            defaultLane = 1,
            allowWide = true,
            hideable = true,
        ),
    )

    /**
     * What waits to send, or the transfers: shown only while there's something in it, at
     * Small (the latest few) or Medium (all of them). It can't be hidden: what it shows
     * needs seeing.
     */
    private fun liveCard(id: String): CardSpec = CardSpec(
        id = id,
        sizes = listOf(CardSize.S, CardSize.M),
        defaultSize = CardSize.M,
        defaultLane = 0,
        allowWide = true,
        hideable = false,
    )

    /** How many rows a live card shows at [size], or null for all of them. */
    fun liveRowLimit(size: CardSize): Int? = if (size == CardSize.S) LIVE_SMALL_ROWS else null

    /** Rows a Small live card shows. */
    const val LIVE_SMALL_ROWS = 3

    fun catalogueFor(kind: HomeDeviceKind): List<CardSpec> = when (kind) {
        HomeDeviceKind.PC -> pcCatalogue
        HomeDeviceKind.PEER -> peerCatalogue
    }

    fun specFor(kind: HomeDeviceKind, id: String): CardSpec? =
        catalogueFor(kind).firstOrNull { it.id == id }

    fun defaultEntry(spec: CardSpec): HomeCardEntry = HomeCardEntry(
        id = spec.id,
        lane = spec.defaultLane,
        size = spec.defaultSize,
        wide = false,
        hidden = spec.defaultHidden,
        folded = false,
        autoHide = spec.defaultAutoHide,
        items = spec.defaultItems.takeIf { it.isNotEmpty() },
    )

    fun defaultLayout(kind: HomeDeviceKind): HomeLayout = HomeLayout(
        v = HomeLayout.CURRENT_VERSION,
        columns = HomeLayout.DEFAULT_COLUMNS,
        weights = HomeLayout.DEFAULT_WEIGHTS,
        cards = catalogueFor(kind).map(::defaultEntry),
    )

    /** When fewer lanes show than saved, lane k folds into min(k, visibleLanes - 1). */
    fun effectiveLane(savedLane: Int, visibleLanes: Int): Int {
        val maxLane = (visibleLanes.coerceIn(HomeLayout.MIN_COLUMNS, HomeLayout.MAX_COLUMNS) - 1).coerceAtLeast(0)
        return savedLane.coerceIn(0, maxLane)
    }

    /** Clamps [size] to the nearest supported size for [spec]. */
    fun clampSize(size: CardSize, spec: CardSpec): CardSize {
        if (size in spec.sizes) return size
        return spec.sizes.minWith(
            compareBy<CardSize> { abs(it.ordinal - size.ordinal) }
                .thenBy { abs(it.ordinal - spec.defaultSize.ordinal) },
        )
    }

    /**
     * Normalizes wide bands: visible wide cards before the first visible lane card form
     * the top band; every other visible wide card moves to the bottom band. Lane cards
     * keep their order and hidden cards keep their relative slots.
     */
    fun normalize(cards: List<HomeCardEntry>): List<HomeCardEntry> {
        val firstVisibleLaneIdx = cards.indexOfFirst { !it.hidden && !it.wide }
        if (firstVisibleLaneIdx < 0) return cards
        val kept = ArrayList<HomeCardEntry>(cards.size)
        val bottomWide = ArrayList<HomeCardEntry>()
        cards.forEachIndexed { index, card ->
            if (!card.hidden && card.wide && index > firstVisibleLaneIdx) {
                bottomWide.add(card)
            } else {
                kept.add(card)
            }
        }
        if (bottomWide.isEmpty()) return cards
        kept.addAll(bottomWide)
        return kept
    }

    /** Computes the band of every visible card in [cards] (assuming normalized order). */
    private fun visibleCardBands(cards: List<HomeCardEntry>, autoHiddenIds: Set<String> = emptySet()): Map<String, CardBand> {
        val normalized = normalize(cards)
        val firstLaneIdx = normalized.indexOfFirst { !it.hidden && it.id !in autoHiddenIds && !it.wide }
        val result = LinkedHashMap<String, CardBand>()
        normalized.forEachIndexed { index, card ->
            if (card.hidden || card.id in autoHiddenIds) return@forEachIndexed
            val band = when {
                !card.wide -> CardBand.LANE
                firstLaneIdx < 0 || index < firstLaneIdx -> CardBand.TOP_WIDE
                else -> CardBand.BOTTOM_WIDE
            }
            result[card.id] = band
        }
        return result
    }

    /** Splits visible (non-hidden, non-auto-hidden) cards into top band, lanes, and bottom band. */
    fun layoutBands(
        layout: HomeLayout,
        visibleLanes: Int,
        autoHiddenIds: Set<String> = emptySet(),
    ): NormalizedBands {
        val laneCount = visibleLanes.coerceIn(HomeLayout.MIN_COLUMNS, HomeLayout.MAX_COLUMNS)
        val normalized = normalize(layout.cards)
        val topWide = ArrayList<HomeCardEntry>()
        val lanes = List(laneCount) { ArrayList<HomeCardEntry>() }
        val bottomWide = ArrayList<HomeCardEntry>()
        var seenLaneCard = false
        for (card in normalized) {
            if (card.hidden || card.id in autoHiddenIds) continue
            if (card.wide) {
                if (!seenLaneCard) topWide.add(card) else bottomWide.add(card)
            } else {
                seenLaneCard = true
                lanes[effectiveLane(card.lane, laneCount)].add(card)
            }
        }
        return NormalizedBands(topWide = topWide, lanes = lanes, bottomWide = bottomWide)
    }

    /** Visible cards in reading order (for single-lane rendering and TalkBack). */
    fun visibleReadingOrder(
        layout: HomeLayout,
        autoHiddenIds: Set<String> = emptySet(),
    ): List<HomeCardEntry> = normalize(layout.cards).filter { !it.hidden && it.id !in autoHiddenIds }

    /**
     * Sanitizes a loaded layout against the current catalogue:
     * - Unknown ids dropped, duplicate ids keep first
     * - Newly added catalogue ids inserted after their predecessor in the default (returned in second);
     *   the live cards go where the send queue and transfers showed before they were cards:
     *   right after the device card and the Control and Now playing cards that follow it
     * - Unsupported sizes clamped, lanes clamped 0..2, unsupported wide/hidden/autoHide dropped
     * - Unknown items dropped; empty items restored to default
     * - A version 3 layout gets the actions back on the cards they came from
     *   ([moveMainActionsBack]); an older one already has them there
     * - Wide bands normalized
     */
    fun normalizeLoaded(raw: HomeLayout, kind: HomeDeviceKind): Pair<HomeLayout, Set<String>> {
        val catalogue = catalogueFor(kind)
        val specById = catalogue.associateBy { it.id }
        val seen = HashSet<String>()
        val cleaned = ArrayList<HomeCardEntry>(catalogue.size)

        for (entry in raw.cards) {
            val spec = specById[entry.id] ?: continue
            if (!seen.add(entry.id)) continue
            val sanitizedItems = if (spec.defaultItems.isEmpty()) {
                null
            } else {
                val allowed = spec.choosableItems.toSet()
                val kept = entry.items.orEmpty().filter { it in allowed }.distinct()
                kept.ifEmpty { spec.defaultItems }
            }
            cleaned.add(
                HomeCardEntry(
                    id = spec.id,
                    lane = entry.lane.coerceIn(0, HomeLayout.MAX_COLUMNS - 1),
                    size = clampSize(entry.size, spec),
                    wide = entry.wide && spec.allowWide,
                    hidden = entry.hidden && spec.hideable,
                    folded = entry.folded,
                    autoHide = entry.autoHide && spec.supportsAutoHide,
                    items = sanitizedItems,
                ),
            )
        }

        if (raw.v < 2 && kind == HomeDeviceKind.PC) {
            moveControlAheadOfNowPlayingIfUnarranged(cleaned)
        }
        if (raw.v == 3 && kind == HomeDeviceKind.PC) {
            moveMainActionsBack(cleaned, raw.cards)
        }
        if (raw.v < 5 && kind == HomeDeviceKind.PEER) {
            // See screen is new: it shows on the card, first, whatever its owner chose of the rest.
            val at = cleaned.indexOfFirst { it.id == HomeCardIds.PEER }
            specFor(kind, HomeCardIds.PEER)?.takeIf { at >= 0 }?.let { spec ->
                cleaned[at] = cleaned[at].let { it.copy(items = withItemsInPlace(it.items.orEmpty(), listOf(HomeCardItemIds.PEER_SCREEN), spec)) }
            }
        }
        if (raw.v < 6 && kind == HomeDeviceKind.PC) {
            addBrightnessIfUnpicked(cleaned)
        }

        val addedIds = LinkedHashSet<String>()
        for (defaultIndex in catalogue.indices) {
            val spec = catalogue[defaultIndex]
            if (spec.id in seen) continue
            addedIds.add(spec.id)
            seen.add(spec.id)
            val newEntry = defaultEntry(spec)
            if (spec.id in HomeCardIds.LIVE) {
                val lastLive = cleaned.indexOfLast { it.id in HomeCardIds.LIVE }
                val insertAt = if (lastLive >= 0) lastLive + 1 else leadCardCount(cleaned.map { it.id })
                cleaned.add(insertAt, newEntry)
                continue
            }
            var insertAt = 0
            for (prevIdx in (defaultIndex - 1) downTo 0) {
                val prevId = catalogue[prevIdx].id
                val existingIdx = cleaned.indexOfFirst { it.id == prevId }
                if (existingIdx >= 0) {
                    insertAt = existingIdx + 1
                    break
                }
            }
            cleaned.add(insertAt, newEntry)
        }

        val sanitizedWeights = linkedMapOf<Int, List<Int>>()
        for (laneCount in 2..3) {
            val w = raw.weights[laneCount]
            val valid = w != null && w.size == laneCount && w.all { it > 0 }
            sanitizedWeights[laneCount] = if (valid) w!! else HomeLayout.DEFAULT_WEIGHTS.getValue(laneCount)
        }

        val normalizedLayout = HomeLayout(
            v = HomeLayout.CURRENT_VERSION,
            columns = raw.columns.coerceIn(HomeLayout.MIN_COLUMNS, HomeLayout.MAX_COLUMNS),
            weights = sanitizedWeights,
            cards = normalize(cleaned),
        )
        return normalizedLayout to addedIds
    }

    /** The PC default's card order before version 2, when Now playing came before Control. */
    private val LEGACY_V1_PC_ORDER = listOf(
        HomeCardIds.PC,
        HomeCardIds.NOW_PLAYING,
        HomeCardIds.CONTROL,
        HomeCardIds.SEND,
        HomeCardIds.SOUND,
        HomeCardIds.SYSTEM_POWER,
        HomeCardIds.LOCAL_SEND,
        HomeCardIds.CLIPBOARD,
        HomeCardIds.TIMELINE,
    )

    /**
     * A version 1 layout still in the old default order (cards missing from it are fine, they
     * come back in their default place) gets Control ahead of Now playing like today's default.
     * A layout whose order was changed is left as its owner arranged it.
     */
    private fun moveControlAheadOfNowPlayingIfUnarranged(cards: MutableList<HomeCardEntry>) {
        val ids = cards.map { it.id }
        val present = ids.toSet()
        if (ids != LEGACY_V1_PC_ORDER.filter { it in present }) return
        val nowPlaying = ids.indexOf(HomeCardIds.NOW_PLAYING)
        val control = ids.indexOf(HomeCardIds.CONTROL)
        if (nowPlaying < 0 || control < 0 || control < nowPlaying) return
        val controlEntry = cards.removeAt(control)
        cards.add(nowPlaying, controlEntry)
    }

    /** What each card showed by default in version 3. */
    private val V3_ITEMS = mapOf(
        HomeCardIds.PC to listOf(HomeCardItemIds.REMOTE, HomeCardItemIds.SEND_FILES, HomeCardItemIds.SEND_CLIPBOARD),
        HomeCardIds.CONTROL to listOf(
            HomeCardItemIds.DECK,
            HomeCardItemIds.DESK,
            HomeCardItemIds.WEBCAM,
            HomeCardItemIds.RECORD,
        ),
        HomeCardIds.SEND to listOf(
            HomeCardItemIds.SEND_FOLDER,
            HomeCardItemIds.BROWSE_PC_FILES,
            HomeCardItemIds.CHAT,
            HomeCardItemIds.RING,
        ),
        HomeCardIds.SYSTEM_POWER to listOf(
            HomeCardItemIds.RADIOS,
            HomeCardItemIds.UNLOCK,
            HomeCardItemIds.LOCK,
            V3_POWER,
        ),
    )

    /** Version 3's one tile for all the ways to turn the PC off, and the ones a card has by default. */
    private const val V3_POWER = "power"
    private val POWER_ITEMS = listOf(
        HomeCardItemIds.SLEEP,
        HomeCardItemIds.HIBERNATE,
        HomeCardItemIds.SHUTDOWN,
        HomeCardItemIds.RESTART,
    )

    /**
     * Version 3 had Control PC, Send files and Send clipboard on the PC's own card, Record on
     * Control, Ring PC on Send, and one Power tile. Each goes back to the card it belongs to:
     * - An untouched layout gets today's defaults.
     * - One its owner arranged keeps what was picked and its order; what comes back goes in its
     *   default place, and nothing that was unticked returns.
     * - A card hidden in version 3 while the PC's card still had its main actions shows again
     *   with only those, so Home doesn't lose them. One hidden before that stays hidden.
     */
    private fun moveMainActionsBack(cards: MutableList<HomeCardEntry>, raw: List<HomeCardEntry>) {
        val showed = V3_ITEMS.mapValues { (id, defaults) ->
            raw.firstOrNull { it.id == id }?.items.orEmpty().distinct().ifEmpty { defaults }
        }
        fun shows(id: String, item: String) = cards.any { it.id == id && !it.hidden } && item in showed.getValue(id)
        val main = showed.getValue(HomeCardIds.PC)
        val record = shows(HomeCardIds.CONTROL, HomeCardItemIds.RECORD)
        val ring = shows(HomeCardIds.SEND, HomeCardItemIds.RING)
        cards.forEachIndexed { index, card ->
            val spec = specFor(HomeDeviceKind.PC, card.id)
            if (spec == null || card.id == HomeCardIds.PC || card.id !in V3_ITEMS) return@forEachIndexed
            val own = showed.getValue(card.id)
                .flatMap { if (it == V3_POWER) POWER_ITEMS else listOf(it) }
                .filter { it in spec.choosableItems }
                .distinct()
            cards[index] = if (card.id == HomeCardIds.SYSTEM_POWER) {
                val back = listOfNotNull(
                    HomeCardItemIds.RECORD.takeIf { record },
                    HomeCardItemIds.RING.takeIf { ring },
                )
                card.copy(items = withItemsInPlace(own, back, spec))
            } else {
                val back = main.filter { it in spec.defaultItems && it !in own }
                if (card.hidden && back.isNotEmpty()) {
                    card.copy(hidden = false, items = back)
                } else {
                    card.copy(items = withItemsInPlace(own, back, spec))
                }
            }
        }
    }

    /** Brightness is new: it shows on a card that still has the default items, in their order. */
    private fun addBrightnessIfUnpicked(cards: MutableList<HomeCardEntry>) {
        val at = cards.indexOfFirst { it.id == HomeCardIds.SYSTEM_POWER }
        val spec = specFor(HomeDeviceKind.PC, HomeCardIds.SYSTEM_POWER)
        if (at < 0 || spec == null) return
        if (cards[at].items == spec.defaultItems - HomeCardItemIds.BRIGHTNESS) {
            cards[at] = cards[at].copy(items = spec.defaultItems)
        }
    }

    /** [items] with each of [added] after the nearest item that comes before it by default. */
    private fun withItemsInPlace(items: List<String>, added: List<String>, spec: CardSpec): List<String> {
        val result = items.toMutableList()
        for (item in added) {
            if (item in result) continue
            val before = spec.defaultItems.take(spec.defaultItems.indexOf(item)).lastOrNull { it in result }
            result.add(if (before == null) 0 else result.indexOf(before) + 1, item)
        }
        return result.ifEmpty { spec.defaultItems }
    }

    /**
     * How many of the visible cards (in reading order) come before Home's setup prompts and
     * transfers: the device card, then the Control and Now playing cards when they follow it
     * directly. Arranged layouts keep their order; the prompts just sit under the device card
     * and whatever of those two comes right after it. With no device card they go first.
     */
    fun leadCardCount(visibleIds: List<String>): Int {
        val device = visibleIds.indexOfFirst { it == HomeCardIds.PC || it == HomeCardIds.PEER }
        if (device < 0) return 0
        var count = device + 1
        while (count < visibleIds.size && visibleIds[count] in LEAD_FOLLOWERS) count++
        return count
    }

    private val LEAD_FOLLOWERS = setOf(HomeCardIds.CONTROL, HomeCardIds.NOW_PLAYING)

    /**
     * Moves [cardId] to [targetIndex] (and optionally [targetLane]).
     * Rejects any move that would push another visible card into a different band.
     */
    fun applyMove(
        layout: HomeLayout,
        cardId: String,
        targetIndex: Int,
        targetLane: Int? = null,
        autoHiddenIds: Set<String> = emptySet(),
    ): HomeLayout {
        val current = normalize(layout.cards)
        val fromIndex = current.indexOfFirst { it.id == cardId }
        if (fromIndex < 0) return layout
        val clampedTarget = targetIndex.coerceIn(0, current.lastIndex)
        val moving = current[fromIndex]
        val nextLane = if (moving.wide) {
            moving.lane
        } else {
            (targetLane ?: moving.lane).coerceIn(0, HomeLayout.MAX_COLUMNS - 1)
        }
        val updatedCard = moving.copy(lane = nextLane)
        if (fromIndex == clampedTarget && updatedCard.lane == moving.lane) return layout

        val beforeBands = visibleCardBands(current, autoHiddenIds)
        val candidate = current.toMutableList()
        candidate.removeAt(fromIndex)
        candidate.add(clampedTarget, updatedCard)
        val normalized = normalize(candidate)
        val afterBands = visibleCardBands(normalized, autoHiddenIds)

        for ((otherId, oldBand) in beforeBands) {
            if (otherId == cardId) continue
            val newBand = afterBands[otherId]
            if (newBand != null && newBand != oldBand) {
                return layout
            }
        }
        return layout.copy(cards = normalized)
    }

    /** Moves [cardId] by one step (-1 up, +1 down) among visible cards in its lane/band. */
    fun moveStep(
        layout: HomeLayout,
        cardId: String,
        delta: Int,
        visibleLanes: Int = 1,
        autoHiddenIds: Set<String> = emptySet(),
    ): HomeLayout {
        if (delta == 0) return layout
        val normalized = normalize(layout.cards)
        val card = normalized.firstOrNull { it.id == cardId } ?: return layout
        if (card.hidden || card.id in autoHiddenIds) return layout

        val laneCount = visibleLanes.coerceIn(HomeLayout.MIN_COLUMNS, HomeLayout.MAX_COLUMNS)
        val bands = visibleCardBands(normalized, autoHiddenIds)
        val myBand = bands[cardId] ?: return layout
        val myLane = effectiveLane(card.lane, laneCount)

        val peers = normalized.mapIndexedNotNull { idx, c ->
            if (c.hidden || c.id in autoHiddenIds) return@mapIndexedNotNull null
            val b = bands[c.id] ?: return@mapIndexedNotNull null
            val sameGroup = when {
                laneCount == 1 && myBand == CardBand.LANE -> b == CardBand.LANE
                myBand == CardBand.LANE -> b == CardBand.LANE && effectiveLane(c.lane, laneCount) == myLane
                else -> b == myBand
            }
            if (sameGroup) idx to c.id else null
        }

        val posInPeers = peers.indexOfFirst { it.second == cardId }
        if (posInPeers < 0) return layout
        val nextPos = posInPeers + if (delta < 0) -1 else 1
        if (nextPos !in peers.indices) {
            // Allow a wide card to step between top and bottom bands when no peer remains in its band.
            if (card.wide) {
                val targetIndex = if (delta > 0 && myBand == CardBand.TOP_WIDE) {
                    normalized.lastIndex
                } else if (delta < 0 && myBand == CardBand.BOTTOM_WIDE) {
                    0
                } else {
                    return layout
                }
                return applyMove(layout, cardId, targetIndex, autoHiddenIds = autoHiddenIds)
            }
            return layout
        }
        val targetIndex = peers[nextPos].first
        return applyMove(layout, cardId, targetIndex, autoHiddenIds = autoHiddenIds)
    }

    fun canMoveStep(
        layout: HomeLayout,
        cardId: String,
        delta: Int,
        visibleLanes: Int = 1,
        autoHiddenIds: Set<String> = emptySet(),
    ): Boolean = moveStep(layout, cardId, delta, visibleLanes, autoHiddenIds) != layout

    fun applySize(layout: HomeLayout, cardId: String, size: CardSize, kind: HomeDeviceKind = HomeDeviceKind.PC): HomeLayout {
        val spec = specFor(kind, cardId) ?: return layout
        val clamped = clampSize(size, spec)
        return layout.copy(cards = layout.cards.map { if (it.id == cardId) it.copy(size = clamped) else it })
    }

    /** Hides [cardId] in place, keeping its position, size, items and autoHide for Undo and re-adding. */
    fun hideCard(layout: HomeLayout, cardId: String, kind: HomeDeviceKind = HomeDeviceKind.PC): HomeLayout {
        val spec = specFor(kind, cardId) ?: return layout
        if (!spec.hideable) return layout
        val updated = layout.cards.map { if (it.id == cardId) it.copy(hidden = true) else it }
        return layout.copy(cards = normalize(updated))
    }

    /**
     * Adds a hidden card back from Add cards, placing it at the end of the shortest lane
     * (or bottom band if wide) with its kept settings.
     */
    fun showCard(
        layout: HomeLayout,
        cardId: String,
        kind: HomeDeviceKind = HomeDeviceKind.PC,
        visibleLanes: Int = 1,
        autoHiddenIds: Set<String> = emptySet(),
    ): HomeLayout {
        val current = normalize(layout.cards)
        val existingIdx = current.indexOfFirst { it.id == cardId }
        val spec = specFor(kind, cardId) ?: return layout
        val laneCount = visibleLanes.coerceIn(HomeLayout.MIN_COLUMNS, HomeLayout.MAX_COLUMNS)
        val bands = layoutBands(layout, laneCount, autoHiddenIds)
        val shortestLane = (0 until laneCount).minByOrNull { bands.lanes[it].size } ?: 0

        val restored = if (existingIdx >= 0) {
            val prev = current[existingIdx]
            prev.copy(
                hidden = false,
                lane = if (prev.wide) prev.lane else shortestLane,
            )
        } else {
            defaultEntry(spec).copy(hidden = false, lane = shortestLane)
        }

        val without = if (existingIdx >= 0) current.toMutableList().apply { removeAt(existingIdx) } else current.toMutableList()
        if (restored.wide) {
            without.add(restored)
        } else {
            // Insert after the last visible lane card (before bottom wide cards).
            val firstLane = without.indexOfFirst { !it.hidden && !it.wide }
            val insertAt = if (firstLane < 0) {
                without.size
            } else {
                val firstBottomWide = without.indices.firstOrNull { i ->
                    i > firstLane && !without[i].hidden && without[i].wide
                }
                firstBottomWide ?: without.size
            }
            without.add(insertAt, restored)
        }
        return layout.copy(cards = normalize(without))
    }

    fun setFolded(layout: HomeLayout, cardId: String, folded: Boolean): HomeLayout =
        layout.copy(cards = layout.cards.map { if (it.id == cardId) it.copy(folded = folded) else it })

    fun setAutoHide(layout: HomeLayout, cardId: String, autoHide: Boolean, kind: HomeDeviceKind = HomeDeviceKind.PC): HomeLayout {
        val spec = specFor(kind, cardId) ?: return layout
        if (!spec.supportsAutoHide) return layout
        return layout.copy(cards = layout.cards.map { if (it.id == cardId) it.copy(autoHide = autoHide) else it })
    }

    /** Updates a card's Choose items; keeps only valid unique ids and never allows an empty list. */
    fun setItems(layout: HomeLayout, cardId: String, items: List<String>, kind: HomeDeviceKind = HomeDeviceKind.PC): HomeLayout {
        val spec = specFor(kind, cardId) ?: return layout
        if (spec.defaultItems.isEmpty()) return layout
        val allowed = spec.choosableItems.toSet()
        val filtered = items.filter { it in allowed }.distinct()
        if (filtered.isEmpty()) return layout
        return layout.copy(cards = layout.cards.map { if (it.id == cardId) it.copy(items = filtered) else it })
    }

    /** Resets to the kind's default while keeping the user's [HomeLayout.columns] choice. */
    fun resetKeepingColumns(layout: HomeLayout, kind: HomeDeviceKind): HomeLayout =
        defaultLayout(kind).copy(columns = layout.columns)

    /** True when every hideable card is hidden. */
    fun isEmptyHome(layout: HomeLayout, kind: HomeDeviceKind): Boolean {
        val hideableIds = catalogueFor(kind).filter { it.hideable }.mapTo(HashSet()) { it.id }
        return layout.cards.filter { it.id in hideableIds }.all { it.hidden }
    }

    /**
     * Migrates today's Android Home preferences on first load:
     * - `show_now_playing=false` -> `nowPlaying.hidden = true`
     * - `HomeFolds` (`screen`, `transfer`, `sound`, `system`) -> `folded = true` on Control/Send/Sound/System & power
     */
    fun migrateLegacyHome(
        base: HomeLayout,
        kind: HomeDeviceKind,
        showNowPlaying: Boolean,
        foldedSections: Set<String>,
    ): HomeLayout {
        val cards = base.cards.map { card ->
            var updated = card
            if (card.id == HomeCardIds.NOW_PLAYING && !showNowPlaying) {
                updated = updated.copy(hidden = true)
            }
            if (kind == HomeDeviceKind.PC) {
                val folded = when (card.id) {
                    HomeCardIds.CONTROL -> HomeFolds.SCREEN in foldedSections
                    HomeCardIds.SEND -> HomeFolds.TRANSFER in foldedSections
                    HomeCardIds.SOUND -> HomeFolds.SOUND in foldedSections
                    HomeCardIds.SYSTEM_POWER -> HomeFolds.SYSTEM in foldedSections
                    else -> updated.folded
                }
                if (folded) updated = updated.copy(folded = true)
            }
            updated
        }
        return base.copy(cards = normalize(cards))
    }

    /** Serializes [layout] to JSON, omitting false booleans and null items per spec section 5. */
    fun toJson(layout: HomeLayout): String {
        val root = JSONObject()
        root.put("v", layout.v)
        root.put("columns", layout.columns)
        val weightsObj = JSONObject()
        for ((k, list) in layout.weights) {
            val arr = JSONArray()
            list.forEach { arr.put(it) }
            weightsObj.put(k.toString(), arr)
        }
        root.put("weights", weightsObj)
        val cardsArr = JSONArray()
        for (card in layout.cards) {
            val obj = JSONObject()
            obj.put("id", card.id)
            obj.put("lane", card.lane)
            obj.put("size", card.size.wire)
            if (card.wide) obj.put("wide", true)
            if (card.hidden) obj.put("hidden", true)
            if (card.folded) obj.put("folded", true)
            if (card.autoHide) obj.put("autoHide", true)
            if (card.items != null) {
                val itemsArr = JSONArray()
                card.items.forEach { itemsArr.put(it) }
                obj.put("items", itemsArr)
            }
            cardsArr.put(obj)
        }
        root.put("cards", cardsArr)
        return root.toString()
    }

    /** Parses JSON and normalizes against [kind]'s catalogue; falls back cleanly on corrupt input. */
    fun fromJson(raw: String, kind: HomeDeviceKind): LoadLayoutResult {
        return try {
            val root = JSONObject(raw)
            val v = root.optInt("v", HomeLayout.CURRENT_VERSION)
            if (v <= 0) error("invalid layout version $v")
            val columns = root.optInt("columns", HomeLayout.DEFAULT_COLUMNS)
            val weights = linkedMapOf<Int, List<Int>>()
            val weightsObj = root.optJSONObject("weights")
            if (weightsObj != null) {
                for (laneCount in 2..3) {
                    val arr = weightsObj.optJSONArray(laneCount.toString()) ?: continue
                    val list = (0 until arr.length()).map { arr.optInt(it, 0) }
                    weights[laneCount] = list
                }
            }
            val cardsArr = root.optJSONArray("cards") ?: error("missing cards array")
            val parsedCards = ArrayList<HomeCardEntry>(cardsArr.length())
            for (i in 0 until cardsArr.length()) {
                val obj = cardsArr.optJSONObject(i) ?: continue
                val id = obj.optString("id", "").trim()
                if (id.isEmpty()) continue
                val lane = obj.optInt("lane", 0)
                val size = CardSize.fromWire(obj.optString("size", "m")) ?: CardSize.M
                val wide = obj.optBoolean("wide", false)
                val hidden = obj.optBoolean("hidden", false)
                val folded = obj.optBoolean("folded", false)
                val autoHide = obj.optBoolean("autoHide", false)
                val itemsArr = obj.optJSONArray("items")
                val items = if (itemsArr != null) {
                    (0 until itemsArr.length()).mapNotNull { idx ->
                        itemsArr.optString(idx, "").takeIf { it.isNotEmpty() }
                    }
                } else {
                    null
                }
                parsedCards.add(
                    HomeCardEntry(
                        id = id,
                        lane = lane,
                        size = size,
                        wide = wide,
                        hidden = hidden,
                        folded = folded,
                        autoHide = autoHide,
                        items = items,
                    ),
                )
            }
            val parsed = HomeLayout(v = v, columns = columns, weights = weights, cards = parsedCards)
            val (normalized, newIds) = normalizeLoaded(parsed, kind)
            LoadLayoutResult(layout = normalized, newCardIds = newIds, corrupt = false)
        } catch (_: Throwable) {
            LoadLayoutResult(layout = defaultLayout(kind), newCardIds = emptySet(), corrupt = true)
        }
    }
}

/**
 * Pure 50-step undo/redo history for a single Home edit session.
 */
@Immutable
data class HomeEditHistory(
    val sessionStart: HomeLayout,
    val current: HomeLayout = sessionStart,
    val undoStack: List<HomeLayout> = emptyList(),
    val redoStack: List<HomeLayout> = emptyList(),
) {
    val canUndo: Boolean get() = undoStack.isNotEmpty()
    val canRedo: Boolean get() = redoStack.isNotEmpty()
    val hasChanges: Boolean get() = current != sessionStart

    fun record(next: HomeLayout): HomeEditHistory {
        if (next == current) return this
        val pushed = (undoStack + current).takeLast(MAX_STEPS)
        return copy(current = next, undoStack = pushed, redoStack = emptyList())
    }

    fun undo(): HomeEditHistory {
        if (undoStack.isEmpty()) return this
        val previous = undoStack.last()
        val nextRedo = (redoStack + current).takeLast(MAX_STEPS)
        return copy(current = previous, undoStack = undoStack.dropLast(1), redoStack = nextRedo)
    }

    fun redo(): HomeEditHistory {
        if (redoStack.isEmpty()) return this
        val next = redoStack.last()
        val nextUndo = (undoStack + current).takeLast(MAX_STEPS)
        return copy(current = next, undoStack = nextUndo, redoStack = redoStack.dropLast(1))
    }

    companion object {
        const val MAX_STEPS = 50
    }
}
