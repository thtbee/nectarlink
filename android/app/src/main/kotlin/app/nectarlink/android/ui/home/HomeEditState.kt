// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.home

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue

/**
 * UI state for a Home editing session (undo/redo history, gallery sheet, Choose sheet,
 * newly-added highlight pulse). Structured so phase 2 drag state plugs straight in here
 * without changing card or screen call sites.
 */
@Stable
internal class HomeEditState {
    var editing by mutableStateOf(false)
        private set

    var galleryOpen by mutableStateOf(false)

    var chooseCardId by mutableStateOf<String?>(null)

    /** Card recently added from Add cards, used to scroll into view and pulse once. */
    var flashCardId by mutableStateOf<String?>(null)
    var flashTick by mutableIntStateOf(0)

    /** Reserved hook for phase 2 drag-to-reorder; always null in phase 1. */
    var draggingCardId by mutableStateOf<String?>(null)
        internal set

    private var history by mutableStateOf<HomeEditHistory?>(null)

    val canUndo: Boolean get() = history?.canUndo == true
    val canRedo: Boolean get() = history?.canRedo == true

    fun enterEdit(currentLayout: HomeLayout) {
        history = HomeEditHistory(sessionStart = currentLayout)
        editing = true
    }

    /**
     * Leaves edit mode. Returns the pre-session layout when at least one change was
     * made during the session so the caller can show "Home layout saved · Undo",
     * or null when nothing changed.
     */
    fun exitEdit(): HomeLayout? {
        val snap = history
        editing = false
        galleryOpen = false
        chooseCardId = null
        draggingCardId = null
        history = null
        return if (snap != null && snap.hasChanges) snap.sessionStart else null
    }

    /** Records a change while editing and invokes [persist] immediately (saves as you go). */
    fun commitEdit(next: HomeLayout, persist: (HomeLayout) -> Unit) {
        val h = history
        if (editing && h != null) {
            val updated = h.record(next)
            history = updated
            if (updated.current != h.current) {
                persist(updated.current)
            }
        } else {
            persist(next)
        }
    }

    fun undo(persist: (HomeLayout) -> Unit) {
        val h = history ?: return
        if (!h.canUndo) return
        val updated = h.undo()
        history = updated
        persist(updated.current)
    }

    fun redo(persist: (HomeLayout) -> Unit) {
        val h = history ?: return
        if (!h.canRedo) return
        val updated = h.redo()
        history = updated
        persist(updated.current)
    }

    /** Syncs history if an external layout reset/restore occurred while editing. */
    fun syncCurrent(layout: HomeLayout) {
        val h = history ?: return
        if (h.current != layout) {
            history = h.record(layout)
        }
    }

    fun triggerFlash(cardId: String) {
        flashCardId = cardId
        flashTick++
    }

    fun clearFlash() {
        flashCardId = null
    }
}

@Composable
internal fun rememberHomeEditState(deviceKey: String?): HomeEditState =
    remember(deviceKey) { HomeEditState() }
