// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.wifi

/**
 * The Wi-Fi password copied last, while it may still be on the clipboard. Android lets an app
 * look at the clipboard only while it's in front, so without Elevated it's cleared when
 * NectarLink is opened again. In memory only.
 */
internal class CopiedPassword {
    private var password: String? = null
    private var copiedAtMs = 0L

    @Synchronized
    fun put(password: String, nowMs: Long) {
        this.password = password
        copiedAtMs = nowMs
    }

    /** The password to clear now that NectarLink is in front, once. Not in the moment between the copy and Wi-Fi settings. */
    @Synchronized
    fun takeOnReturn(nowMs: Long): String? = if (nowMs - copiedAtMs < LEAVING_MS) null else take()

    /** The same after its time is up, for the copy made at [copiedAtMs]. */
    @Synchronized
    fun takeAfter(copiedAtMs: Long): String? = if (copiedAtMs == this.copiedAtMs) take() else null

    private fun take(): String? = password.also { password = null }

    private companion object {
        const val LEAVING_MS = 3_000L
    }
}
