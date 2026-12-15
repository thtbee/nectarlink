// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.calls

/** The decisions about an app's voice chat on a PC (`call.audio.app`), apart from Android. */
object VoiceChatRules {
    /** An app in a voice chat now: its [uid], package and the name Android shows. */
    data class Chat(val uid: Int, val pkg: String, val name: String)

    /**
     * The apps to offer for the uids playing voice chat: one per uid, without
     * NectarLink itself and without uids no package answers for.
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
        Chat(uid, pkg, nameOf(pkg))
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
