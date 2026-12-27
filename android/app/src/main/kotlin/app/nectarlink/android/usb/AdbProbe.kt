// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.usb

/**
 * What the adb probe provider ([AdbProbeProvider]) answers. A PC about to open a USB
 * tunnel to a phone it isn't paired with asks it through adb (`adb shell content query
 * --uri content://app.nectarlink.adbprobe/usb/<pc>/<nonce>`): the core keeps the nonce
 * for that PC, and the tunnel whose hello carries it may pair without pairing mode
 * (usb.rs). The answer is this phone's device ID, so the PC knows which listener is the
 * phone, and its signature on the PC and the nonce, so no other device in the PC's adb can
 * give it (docs/protocol/elevated-usb.md §5).
 *
 * Only the shell (adb) or root may ask. That is the caller's kernel UID, which no Android
 * permission an app can be granted changes (DUMP, for one, can be granted to any app that
 * asks for it).
 */
internal object AdbProbe {
    /** The answer's columns: the device ID, then the signature. PCs read them by name. */
    val COLUMNS = arrayOf("phone", "sig")

    private const val ROOT_UID = 0
    private const val SHELL_UID = 2000
    /**
     * UIDs per Android user (`UserHandle.PER_USER_RANGE`, the same on every version): an
     * app's ID is its UID modulo this, as `UserHandle.getAppId` works it out. Worked out
     * here so the unit tests check the real arithmetic, not android.jar's stub.
     */
    private const val PER_USER_RANGE = 100_000
    private const val USB = "usb"
    private val PC = Regex("[a-km-uw-z13-9]{52}")
    private val NONCE = Regex("[0-9a-f]{32}")

    /** Whether [callingUid] is the shell's or root's, in any user. */
    fun isShellOrRoot(callingUid: Int): Boolean {
        if (callingUid < 0) return false
        val appId = callingUid % PER_USER_RANGE
        return appId == SHELL_UID || appId == ROOT_UID
    }

    /**
     * What [allow] answers a probe from [callingUid] with the URI's path
     * [segments] (`usb`, the PC's device ID, the nonce), keeping the nonce for that
     * PC; null for anyone but the shell or root, or a path that isn't
     * one, or when [allow] says no (the core isn't running).
     */
    fun <T : Any> answer(callingUid: Int, segments: List<String>, allow: (pc: String, nonce: String) -> T?): T? {
        if (!isShellOrRoot(callingUid)) return null
        if (segments.size != 3 || segments[0] != USB) return null
        val (pc, nonce) = segments[1] to segments[2]
        if (!PC.matches(pc) || !NONCE.matches(nonce)) return null
        return allow(pc, nonce)
    }
}
