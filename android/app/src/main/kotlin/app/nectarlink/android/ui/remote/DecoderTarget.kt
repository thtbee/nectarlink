// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

/** One decoder at a time under decoderMutex. The view never waits for codec shutdown. */
internal class DecoderTarget<T>(val output: T, private val release: (T) -> Unit) {
    private var decoding = false
    private var retired: (() -> Unit)? = null

    @Synchronized
    fun begin(): Boolean {
        if (retired != null) return false
        decoding = true
        return true
    }

    @Synchronized
    fun end() {
        decoding = false
        retired?.invoke()
    }

    @Synchronized
    fun retire(releaseTexture: () -> Unit = {}) {
        if (retired != null) return
        retired = {
            release(output)
            releaseTexture()
        }
        if (!decoding) retired?.invoke()
    }
}
