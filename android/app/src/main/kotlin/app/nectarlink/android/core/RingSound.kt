// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

/**
 * Which sound rings the phone when a PC finds it: the one picked in
 * Settings, or the default alarm sound. Pure, so the fallback order is
 * testable; [Ringer] plays it.
 */
object RingSound {
    /** One way to play a sound: in this app's own player, or Android's ringtone player. */
    data class Attempt(val uri: String, val throughSystem: Boolean)

    /**
     * What to try, in order. A picked sound first plays in the app's own
     * player. Where Android keeps that file from the app (a ringtone in
     * shared storage), its ringtone player plays it instead, when it can
     * loop ([systemCanLoop]). The default alarm sound always comes last,
     * so a sound that's gone or won't play still rings.
     */
    fun attempts(picked: String?, default: String?, systemCanLoop: Boolean): List<Attempt> = buildList {
        val chosen = picked?.takeIf { it.isNotBlank() && it != default }
        if (chosen != null) {
            add(Attempt(chosen, throughSystem = false))
            if (systemCanLoop) add(Attempt(chosen, throughSystem = true))
        }
        if (default != null) add(Attempt(default, throughSystem = false))
    }

    /**
     * The [attempts] played in order: one that won't start, or that stops
     * working once started (Android's ringtone player can fail without
     * saying so), gives way to the next.
     */
    class Fallback(private val attempts: List<Attempt>) {
        private var next = 0

        /** Starts the next attempt [start] can start, or gives null when none is left. */
        fun startNext(start: (Attempt) -> Boolean): Attempt? {
            while (next < attempts.size) {
                val attempt = attempts[next++]
                if (start(attempt)) return attempt
            }
            return null
        }
    }

    /**
     * What to keep from the ringtone picker: `null` (the default sound) for
     * "Default", for no answer, or for one of Android's default-sound
     * addresses, which follow whatever the system's default is.
     */
    fun fromPicker(picked: String?, defaults: Set<String>): String? =
        picked?.takeIf { it.isNotBlank() && it !in defaults }
}
