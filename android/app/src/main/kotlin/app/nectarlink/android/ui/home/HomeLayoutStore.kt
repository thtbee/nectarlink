// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.home

import android.content.Context
import android.content.SharedPreferences
import app.nectarlink.android.ui.Preferences
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged

/** Minimal key-value abstraction so [HomeLayoutRepository] can be unit-tested off-device. */
internal interface HomeKeyValueStore {
    fun getString(key: String): String?
    fun getStringSet(key: String): Set<String>
    fun allKeys(): Set<String>
    fun edit(block: HomeKeyValueEditor.() -> Unit)
}

internal interface HomeKeyValueEditor {
    fun putString(key: String, value: String)
    fun putStringSet(key: String, values: Set<String>)
    fun remove(key: String)
}

private class SharedPrefsStore(private val prefs: SharedPreferences) : HomeKeyValueStore {
    override fun getString(key: String): String? = prefs.getString(key, null)
    override fun getStringSet(key: String): Set<String> = prefs.getStringSet(key, emptySet()).orEmpty().toSet()
    override fun allKeys(): Set<String> = prefs.all.keys.toSet()
    override fun edit(block: HomeKeyValueEditor.() -> Unit) {
        val editor = prefs.edit()
        object : HomeKeyValueEditor {
            override fun putString(key: String, value: String) {
                editor.putString(key, value)
            }
            override fun putStringSet(key: String, values: Set<String>) {
                editor.putStringSet(key, values)
            }
            override fun remove(key: String) {
                editor.remove(key)
            }
        }.block()
        editor.apply()
    }
}

/** Snapshot of all persisted `layout_v1:*` entries for atomic Undo after Reset all or Use for all. */
internal data class HomeLayoutsSnapshot(
    val entries: Map<String, String>,
)

/**
 * Per-device and per-kind Home layout persistence with one-time legacy migration
 * from `appearance/show_now_playing` and `home/folded_sections` (without deleting
 * the old keys so downgrades stay safe).
 */
internal class HomeLayoutRepository(
    private val store: HomeKeyValueStore,
    private val readLegacyShowNowPlaying: () -> Boolean,
    private val readLegacyFoldedSections: () -> Set<String>,
) {
    private val lock = Any()
    private val flows = HashMap<String, MutableStateFlow<HomeLayout>>()
    private val kinds = HashMap<String, HomeDeviceKind>()
    /** Counts writes to the kinds' default layouts, which have no flow of their own. */
    private val defaultsChanged = MutableStateFlow(0)
    private val _newCardIds = MutableStateFlow<Set<String>>(emptySet())
    val newCardIds: StateFlow<Set<String>> = _newCardIds.asStateFlow()

    fun flow(deviceId: String, kind: HomeDeviceKind): StateFlow<HomeLayout> = synchronized(lock) {
        kinds[deviceId] = kind
        flows.getOrPut(deviceId) {
            MutableStateFlow(loadLocked(deviceId, kind))
        }.asStateFlow()
    }

    fun current(deviceId: String, kind: HomeDeviceKind): HomeLayout = synchronized(lock) {
        kinds[deviceId] = kind
        flows.getOrPut(deviceId) {
            MutableStateFlow(loadLocked(deviceId, kind))
        }.value
    }

    fun save(deviceId: String, kind: HomeDeviceKind, layout: HomeLayout) = synchronized(lock) {
        kinds[deviceId] = kind
        val (normalized, _) = HomeLayoutRules.normalizeLoaded(layout, kind)
        store.edit {
            putString(deviceKey(deviceId), HomeLayoutRules.toJson(normalized))
        }
        flows.getOrPut(deviceId) { MutableStateFlow(normalized) }.value = normalized
    }

    /** The layout a device of [kind] starts with. */
    fun startingLayout(kind: HomeDeviceKind): HomeLayout = synchronized(lock) { loadKindDefaultLocked(kind) }

    /** The one layout every device in [deviceIds] has, or [startingLayout] without one. */
    fun sharedLayout(kind: HomeDeviceKind, deviceIds: List<String>): HomeLayout = synchronized(lock) {
        deviceIds.map { current(it, kind) }.distinct().singleOrNull() ?: loadKindDefaultLocked(kind)
    }

    /** The starting layouts were saved from outside (an import): devices without one of their own show them. */
    fun startingLayoutsChanged() = synchronized(lock) {
        for ((id, flow) in flows) flow.value = loadLocked(id, kinds[id] ?: HomeDeviceKind.PC)
        defaultsChanged.value++
    }

    /** Resets one device to its kind's default (keeping columns) and returns the previous layout. */
    fun reset(deviceId: String, kind: HomeDeviceKind): HomeLayout = synchronized(lock) {
        val previous = flows[deviceId]?.value ?: loadLocked(deviceId, kind)
        val next = HomeLayoutRules.resetKeepingColumns(previous, kind)
        save(deviceId, kind, next)
        previous
    }

    /**
     * Writes [layout] as the default for [kind] and clears per-device overrides for every
     * device of that kind. Returns a [HomeLayoutsSnapshot] so Undo restores everything.
     */
    fun useForAll(
        layout: HomeLayout,
        kind: HomeDeviceKind,
        deviceIdsOfKind: List<String>,
    ): HomeLayoutsSnapshot = synchronized(lock) {
        val snap = snapshotLocked()
        val (normalized, _) = HomeLayoutRules.normalizeLoaded(layout, kind)
        val json = HomeLayoutRules.toJson(normalized)
        store.edit {
            putString(defaultKey(kind), json)
            for (id in deviceIdsOfKind) {
                remove(deviceKey(id))
            }
            // Also clear any cached flow keys of this kind.
            for ((id, k) in kinds) {
                if (k == kind) remove(deviceKey(id))
            }
        }
        for (id in deviceIdsOfKind) {
            kinds[id] = kind
            flows[id]?.value = normalized
        }
        for ((id, k) in kinds) {
            if (k == kind) flows[id]?.value = normalized
        }
        snap
    }

    /** Removes a device's saved layout when it is unpaired. */
    fun removeDevice(deviceId: String) = synchronized(lock) {
        store.edit {
            remove(deviceKey(deviceId))
            remove(corruptKey(deviceId))
        }
        flows.remove(deviceId)
        kinds.remove(deviceId)
    }

    /** The layout saved for the device [old] is [new]'s, unless that one has its own. */
    fun moveDevice(old: String, new: String) {
        synchronized(lock) {
            val saved = store.getString(deviceKey(old)) ?: return
            if (store.getString(deviceKey(new)) == null) {
                store.edit { putString(deviceKey(new), saved) }
                flows[new]?.value = loadLocked(new, kinds[new] ?: kinds[old] ?: HomeDeviceKind.PC)
            }
            removeDevice(old)
        }
    }

    /**
     * Resets Home on all devices back to clean defaults (never re-applying legacy folds
     * and never deleting legacy keys). Returns a snapshot for Undo.
     */
    fun resetAll(knownDevices: List<Pair<String, HomeDeviceKind>> = emptyList()): HomeLayoutsSnapshot = synchronized(lock) {
        val snap = snapshotLocked()
        val pcDefault = HomeLayoutRules.defaultLayout(HomeDeviceKind.PC)
        val peerDefault = HomeLayoutRules.defaultLayout(HomeDeviceKind.PEER)
        store.edit {
            for (key in store.allKeys()) {
                if (key.startsWith(PREFIX)) remove(key)
            }
            putString(defaultKey(HomeDeviceKind.PC), HomeLayoutRules.toJson(pcDefault))
            putString(defaultKey(HomeDeviceKind.PEER), HomeLayoutRules.toJson(peerDefault))
        }
        for ((id, kind) in knownDevices) {
            kinds[id] = kind
        }
        for ((id, flow) in flows) {
            val k = kinds[id] ?: HomeDeviceKind.PC
            flow.value = if (k == HomeDeviceKind.PEER) peerDefault else pcDefault
        }
        defaultsChanged.value++
        snap
    }

    /** Restores a previous [HomeLayoutsSnapshot] captured by [resetAll] or [useForAll]. */
    fun restore(snapshot: HomeLayoutsSnapshot, knownDevices: List<Pair<String, HomeDeviceKind>> = emptyList()) = synchronized(lock) {
        store.edit {
            for (key in store.allKeys()) {
                if (key.startsWith(PREFIX)) remove(key)
            }
            for ((k, v) in snapshot.entries) {
                putString(k, v)
            }
        }
        for ((id, kind) in knownDevices) {
            kinds[id] = kind
        }
        for ((id, flow) in flows) {
            val k = kinds[id] ?: HomeDeviceKind.PC
            flow.value = loadLocked(id, k)
        }
        defaultsChanged.value++
    }

    /**
     * Updates Now playing's `hidden` flag from Settings > Appearance > "Show Now playing on Home"
     * across both kind defaults and every saved per-device layout.
     */
    fun setNowPlayingHidden(hidden: Boolean, knownDevices: List<Pair<String, HomeDeviceKind>> = emptyList()) = synchronized(lock) {
        for ((id, kind) in knownDevices) {
            kinds[id] = kind
        }
        fun updateEntry(layout: HomeLayout, kind: HomeDeviceKind): HomeLayout =
            if (hidden) {
                HomeLayoutRules.hideCard(layout, HomeCardIds.NOW_PLAYING, kind)
            } else {
                val existing = layout.cards.firstOrNull { it.id == HomeCardIds.NOW_PLAYING }
                if (existing == null || existing.hidden) {
                    layout.copy(
                        cards = HomeLayoutRules.normalize(
                            layout.cards.map { if (it.id == HomeCardIds.NOW_PLAYING) it.copy(hidden = false) else it },
                        ),
                    )
                } else {
                    layout
                }
            }

        val updatedDefaults = linkedMapOf<HomeDeviceKind, HomeLayout>()
        for (kind in HomeDeviceKind.entries) {
            val base = loadKindDefaultLocked(kind)
            updatedDefaults[kind] = updateEntry(base, kind)
        }

        val perDeviceUpdates = linkedMapOf<String, HomeLayout>()
        for (key in store.allKeys()) {
            if (!key.startsWith(PREFIX)) continue
            if (key == defaultKey(HomeDeviceKind.PC) || key == defaultKey(HomeDeviceKind.PEER)) continue
            val devId = key.removePrefix(PREFIX)
            val kind = kinds[devId] ?: HomeDeviceKind.PC
            val current = loadLocked(devId, kind)
            perDeviceUpdates[devId] = updateEntry(current, kind)
        }

        store.edit {
            for ((kind, layout) in updatedDefaults) {
                putString(defaultKey(kind), HomeLayoutRules.toJson(layout))
            }
            for ((devId, layout) in perDeviceUpdates) {
                putString(deviceKey(devId), HomeLayoutRules.toJson(layout))
            }
        }

        for ((id, flow) in flows) {
            val k = kinds[id] ?: HomeDeviceKind.PC
            flow.value = perDeviceUpdates[id] ?: updatedDefaults.getValue(k)
        }
        defaultsChanged.value++
    }

    /**
     * Whether Now playing is on Home: for any of [knownDevices], or, without one, in the layout a
     * first PC would get. The switch in Settings shows this, so it never says otherwise than Home.
     */
    fun isNowPlayingShown(knownDevices: List<Pair<String, HomeDeviceKind>> = emptyList()): Boolean = synchronized(lock) {
        if (knownDevices.isEmpty()) {
            loadKindDefaultLocked(HomeDeviceKind.PC).showsNowPlaying()
        } else {
            knownDevices.any { (id, kind) -> current(id, kind).showsNowPlaying() }
        }
    }

    /** [isNowPlayingShown], and each change to it. */
    fun nowPlayingShown(knownDevices: List<Pair<String, HomeDeviceKind>>): Flow<Boolean> {
        val layouts: List<Flow<Any>> = knownDevices.map { (id, kind) -> flow(id, kind) } + defaultsChanged
        return combine(layouts) { isNowPlayingShown(knownDevices) }.distinctUntilChanged()
    }

    private fun HomeLayout.showsNowPlaying(): Boolean =
        cards.firstOrNull { it.id == HomeCardIds.NOW_PLAYING }?.hidden != true

    /** Clears New pills once edit mode has been opened. */
    fun markEditOpened() = synchronized(lock) {
        val allIds = (HomeLayoutRules.catalogueFor(HomeDeviceKind.PC) + HomeLayoutRules.catalogueFor(HomeDeviceKind.PEER))
            .mapTo(HashSet()) { it.id }
        store.edit { putStringSet(KEY_SEEN_IDS, allIds) }
        _newCardIds.value = emptySet()
    }

    private fun snapshotLocked(): HomeLayoutsSnapshot {
        val entries = linkedMapOf<String, String>()
        for (key in store.allKeys()) {
            if (key.startsWith(PREFIX)) {
                store.getString(key)?.let { entries[key] = it }
            }
        }
        return HomeLayoutsSnapshot(entries)
    }

    private fun loadKindDefaultLocked(kind: HomeDeviceKind): HomeLayout {
        val key = defaultKey(kind)
        val raw = store.getString(key)
        if (raw != null) {
            val parsed = HomeLayoutRules.fromJson(raw, kind)
            if (!parsed.corrupt) {
                recordNewIdsLocked(parsed.newCardIds)
                return parsed.layout
            }
            saveCorruptOnceLocked("default:${kind.key}", raw)
        }
        return HomeLayoutRules.migrateLegacyHome(
            base = HomeLayoutRules.defaultLayout(kind),
            kind = kind,
            showNowPlaying = readLegacyShowNowPlaying(),
            foldedSections = readLegacyFoldedSections(),
        )
    }

    private fun loadLocked(deviceId: String, kind: HomeDeviceKind): HomeLayout {
        val raw = store.getString(deviceKey(deviceId))
        if (raw != null) {
            val parsed = HomeLayoutRules.fromJson(raw, kind)
            if (!parsed.corrupt) {
                recordNewIdsLocked(parsed.newCardIds)
                return parsed.layout
            }
            saveCorruptOnceLocked(deviceId, raw)
        }
        return loadKindDefaultLocked(kind)
    }

    private fun saveCorruptOnceLocked(id: String, badText: String) {
        val cKey = corruptKey(id)
        if (store.getString(cKey) == null) {
            store.edit { putString(cKey, badText) }
        }
    }

    private fun recordNewIdsLocked(added: Set<String>) {
        if (added.isEmpty()) return
        val seen = store.getStringSet(KEY_SEEN_IDS)
        val unseen = added - seen
        if (unseen.isNotEmpty()) {
            _newCardIds.value = _newCardIds.value + unseen
        }
    }

    companion object {
        internal const val PREFS_HOME = "home"
        private const val PREFIX = "layout_v1:"
        private const val CORRUPT_PREFIX = "layout_v1_corrupt:"
        private const val KEY_SEEN_IDS = "layout_v1_seen_ids"

        internal fun deviceKey(deviceId: String): String = "$PREFIX$deviceId"
        internal fun defaultKey(kind: HomeDeviceKind): String = "${PREFIX}default:${kind.key}"
        internal fun corruptKey(id: String): String = "$CORRUPT_PREFIX$id"
    }
}

/**
 * Process-wide Android store backed by SharedPreferences `"home"` (same file as [HomeFolds]).
 */
internal object HomeLayoutStore {
    @Volatile
    private var repo: HomeLayoutRepository? = null

    private fun repository(context: Context): HomeLayoutRepository =
        repo ?: synchronized(this) {
            repo ?: run {
                val app = context.applicationContext
                val homePrefs = app.getSharedPreferences(HomeLayoutRepository.PREFS_HOME, Context.MODE_PRIVATE)
                val appearancePrefs = app.getSharedPreferences("appearance", Context.MODE_PRIVATE)
                HomeLayoutRepository(
                    store = SharedPrefsStore(homePrefs),
                    readLegacyShowNowPlaying = { appearancePrefs.getBoolean(Preferences.SHOW_NOW_PLAYING, true) },
                    readLegacyFoldedSections = { homePrefs.getStringSet(HomeFolds.KEY, emptySet()).orEmpty().toSet() },
                ).also { repo = it }
            }
        }

    fun flow(context: Context, deviceId: String, kind: HomeDeviceKind): StateFlow<HomeLayout> =
        repository(context).flow(deviceId, kind)

    fun newCardIds(context: Context): StateFlow<Set<String>> =
        repository(context).newCardIds

    fun startingLayout(context: Context, kind: HomeDeviceKind): HomeLayout =
        repository(context).startingLayout(kind)

    fun sharedLayout(context: Context, kind: HomeDeviceKind, deviceIds: List<String>): HomeLayout =
        repository(context).sharedLayout(kind, deviceIds)

    fun startingLayoutsChanged(context: Context) = repository(context).startingLayoutsChanged()

    fun save(context: Context, deviceId: String, kind: HomeDeviceKind, layout: HomeLayout) =
        repository(context).save(deviceId, kind, layout)

    fun reset(context: Context, deviceId: String, kind: HomeDeviceKind): HomeLayout =
        repository(context).reset(deviceId, kind)

    fun useForAll(
        context: Context,
        layout: HomeLayout,
        kind: HomeDeviceKind,
        deviceIdsOfKind: List<String>,
    ): HomeLayoutsSnapshot = repository(context).useForAll(layout, kind, deviceIdsOfKind)

    fun resetAll(
        context: Context,
        knownDevices: List<Pair<String, HomeDeviceKind>> = emptyList(),
    ): HomeLayoutsSnapshot = repository(context).resetAll(knownDevices)

    fun restore(
        context: Context,
        snapshot: HomeLayoutsSnapshot,
        knownDevices: List<Pair<String, HomeDeviceKind>> = emptyList(),
    ) = repository(context).restore(snapshot, knownDevices)

    fun removeDevice(context: Context, deviceId: String) =
        repository(context).removeDevice(deviceId)

    fun moveDevice(context: Context, old: String, new: String) =
        repository(context).moveDevice(old, new)

    fun setNowPlayingHidden(
        context: Context,
        hidden: Boolean,
        knownDevices: List<Pair<String, HomeDeviceKind>> = emptyList(),
    ) = repository(context).setNowPlayingHidden(hidden, knownDevices)

    fun isNowPlayingShown(context: Context, knownDevices: List<Pair<String, HomeDeviceKind>>): Boolean =
        repository(context).isNowPlayingShown(knownDevices)

    fun nowPlayingShown(context: Context, knownDevices: List<Pair<String, HomeDeviceKind>>): Flow<Boolean> =
        repository(context).nowPlayingShown(knownDevices)

    fun markEditOpened(context: Context) =
        repository(context).markEditOpened()
}
