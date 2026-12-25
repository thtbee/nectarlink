// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.calls

/** The decisions about an app's voice chat on a PC (`call.audio.app`), apart from Android. */
object VoiceChatRules {
    /** An app in a voice chat now: its [uid], package and the name Android shows. */
    data class Chat(val uid: Int, val pkg: String, val name: String)

    /** `calls::MAX_AUDIO_APPS` in the protocol: most apps in one answer. */
    const val MAX_APPS = 16

    /** `calls::MAX_TEXT_BYTES` in the protocol: the longest name, in UTF-8 bytes. */
    const val MAX_NAME_BYTES = 256

    /**
     * The apps to offer for the uids playing voice chat: one per uid, without
     * NectarLink itself and without uids no package answers for. At most
     * [MAX_APPS], each name made fit to send ([label]): the PC refuses the
     * whole list over one name it can't take.
     */
    fun chats(
        uids: List<Int>,
        packagesOf: (Int) -> List<String>,
        nameOf: (String) -> String,
        own: String,
    ): List<Chat> = uids.mapNotNull { uid ->
        val packages = packagesOf(uid)
        if (own in packages) return@mapNotNull null
        // Packages sharing a uid share its sound: the first by name stands for them.
        val pkg = packages.minOrNull() ?: return@mapNotNull null
        Chat(uid, pkg, label(nameOf(pkg), pkg))
    }.take(MAX_APPS)

    /**
     * An app's [name] as the protocol takes it: no control characters (line
     * breaks and tabs become spaces), at most [MAX_NAME_BYTES] of UTF-8 cut on
     * a character, and the package [pkg] when nothing is left.
     */
    fun label(name: String, pkg: String): String {
        val plain = name.map { if (it.isISOControl()) ' ' else it }.joinToString("").trim()
        val cut = StringBuilder()
        var bytes = 0
        var i = 0
        while (i < plain.length) {
            val cp = plain.codePointAt(i)
            val size = when {
                cp <= 0x7F -> 1
                cp <= 0x7FF -> 2
                cp <= 0xFFFF -> 3
                else -> 4
            }
            if (bytes + size > MAX_NAME_BYTES) break
            cut.appendCodePoint(cp)
            bytes += size
            i += Character.charCount(cp)
        }
        return cut.toString().trim().ifEmpty { pkg }
    }

    /**
     * Whether a PC may take the sound of the app running as [uid]: only while it
     * is in a voice chat. [playing] is null when the phone can't tell, which
     * refuses.
     */
    fun mayTake(uid: Int, playing: List<Int>?): Boolean = playing?.contains(uid) == true

    /**
     * Says when an app left its voice chat: not playing for [graceMs] on end.
     * A shorter gap is an app switching its audio around.
     */
    class LeftWatch(private val graceMs: Long) {
        private var goneSince: Long? = null

        /** [playing] is null when the helper couldn't say, which changes nothing. */
        fun left(playing: Boolean?, now: Long): Boolean {
            when (playing) {
                true -> goneSince = null
                false -> if (goneSince == null) goneSince = now
                null -> {}
            }
            return goneSince?.let { now - it >= graceMs } ?: false
        }
    }
}
