// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.banking

/**
 * Android's list of enabled accessibility services, as stored in Settings: names
 * joined by `:`. One service can be written two ways, `pkg/pkg.Service` or the
 * short `pkg/.Service`, and both mean the same to Android, so matching them as
 * plain text misses it. Kept apart from Android so it can be tested.
 */
internal object AccessibilityServices {
    private const val SEPARATOR = ':'

    fun parse(setting: String?): List<String> =
        setting?.split(SEPARATOR)?.filter { it.isNotBlank() }.orEmpty()

    fun contains(setting: String?, service: String): Boolean =
        parse(setting).any { sameService(it, service) }

    fun containsExact(setting: String?, service: String): Boolean =
        parse(setting).any { sameServiceExact(it, service) }

    /** The list with [service] taken out, however it was written. */
    fun without(setting: String?, service: String): List<String> =
        parse(setting).filterNot { sameService(it, service) }

    /** The list with [services] taken out, matching each one's class name exactly. */
    fun withoutExact(setting: String?, services: Set<String>): List<String> =
        parse(setting).filterNot { entry -> services.any { sameServiceExact(entry, it) } }

    /** Inserts missing paused services before the next surviving entry from the original list. */
    fun restorePaused(current: String?, original: String, paused: Set<String>): List<String> {
        val restored = parse(current).toMutableList()
        var insertionIndex = restored.size
        for (service in parse(original).asReversed()) {
            val existingIndex = restored.indexOfFirst { sameServiceExact(it, service) }
            if (existingIndex >= 0) {
                insertionIndex = existingIndex
            } else if (paused.any { sameServiceExact(it, service) }) {
                restored.add(insertionIndex, service)
            }
        }
        return restored
    }

    fun enabledFlag(services: List<String>): Int = if (services.isEmpty()) 0 else 1

    fun join(services: List<String>): String = services.joinToString(SEPARATOR.toString())

    private fun sameService(a: String, b: String): Boolean = longForm(a).equals(longForm(b), ignoreCase = true)

    private fun sameServiceExact(a: String, b: String): Boolean = longForm(a) == longForm(b)

    private fun longForm(name: String): String {
        val slash = name.indexOf('/')
        if (slash <= 0 || name.getOrNull(slash + 1) != '.') return name
        val pkg = name.substring(0, slash)
        return "$pkg/$pkg${name.substring(slash + 1)}"
    }
}
