// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.phonescreen

import app.nectarlink.core.PhoneScreenEnd
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/**
 * One look at another phone's or tablet's screen, from this side: asking, seeing it, and why it's
 * over. Over stays over: only [ask] starts again, and that asks someone there again.
 */
internal class PhoneScreenSession(
    private val scope: CoroutineScope,
    /** How a look at that phone ended, from the core. */
    overs: Flow<PhoneScreenEnd>,
    /** Asks it, while the question is still wanted: null once someone there is asked. */
    private val askThere: suspend (wanted: () -> Boolean) -> PhoneScreenEnd?,
    /** Leaves, or stops waiting. */
    private val leaveThere: () -> Unit,
    /** Whether that phone takes touches and keys now. */
    private val takesTouch: () -> Boolean,
) {
    sealed interface State {
        /** Someone there has to tap Allow. */
        data object Asking : State

        /** Its picture shows. */
        data object Live : State

        data class Over(val why: PhoneScreenEnd) : State
    }

    private val _state = MutableStateFlow<State>(State.Asking)
    val state: StateFlow<State> = _state.asStateFlow()

    private val _usable = MutableStateFlow(false)

    /**
     * Whether that phone took touches and keys as it was asked. Its question said so, and that
     * holds until the end: what's turned on there meanwhile counts from the next question on.
     */
    val usable: StateFlow<Boolean> = _usable.asStateFlow()

    /** Which question the answers are for: an older one's come too late. */
    @Volatile private var round = 0

    /** The question that went out last. What ends before the newest one does is an older one's. */
    @Volatile private var out = 0

    init {
        // Listening before the first question goes out.
        scope.launch(start = CoroutineStart.UNDISPATCHED) { overs.collect { if (out == round) over(it) } }
    }

    fun ask() {
        val mine = ++round
        _state.value = State.Asking
        _usable.value = takesTouch()
        scope.launch {
            val refused = askThere { goesOn(mine) } ?: return@launch
            if (round == mine) over(refused)
        }
    }

    /** Whether someone here still waits for [question], as it goes out and once it's there. */
    private fun goesOn(question: Int): Boolean {
        if (round != question) return false
        out = question
        return true
    }

    /** Its first picture is on the screen. */
    fun shows() {
        if (_state.value == State.Asking) _state.value = State.Live
    }

    /** The viewer went out of sight or was closed: it never goes on unseen. */
    fun leave() {
        if (_state.value is State.Over) return
        round++
        _state.value = State.Over(PhoneScreenEnd.LEFT)
        leaveThere()
    }

    private fun over(why: PhoneScreenEnd) {
        if (_state.value !is State.Over) _state.value = State.Over(why)
    }
}
