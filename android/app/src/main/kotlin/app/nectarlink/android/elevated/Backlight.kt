// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import java.io.File

/**
 * The phone's backlight turned to 0 through its kernel node, for a helper
 * that may write it ([writable], [ScreenDark.Way.BACKLIGHT], #1314). The display stays on
 * and keeps drawing, so a mirror of the screen keeps moving behind a black
 * panel, where the panel's power mode can't be used and the brightness
 * setting is ignored (ColorOS 16).
 *
 * The nodes are every display backlight under `/sys/class/backlight` and the
 * older `/sys/class/leds/lcd-backlight`. Each node turned off has what it
 * showed kept, and gets it back ([restore]), never above its
 * `max_brightness`. What's kept is also written to [record], so a helper that
 * was killed with the backlight off has it put back by the next one
 * ([restoreLeftover]); only nodes found here again are written.
 */
internal class Backlight(
    private val sysClass: File = File("/sys/class"),
    private val record: File? = File(RECORD),
    private val bootId: () -> String? = { runCatching { File(PanelProbe.BOOT_ID).readText().trim() }.getOrNull() },
) {
    /** A backlight node: its directory, its `max_brightness` and its `brightness`. */
    data class Node(val dir: String, val max: Int, val value: Int)

    /** Each node turned off, with the value it gets back. */
    private val saved = LinkedHashMap<String, Int>()

    /** Whether any node is turned off. */
    val held: Boolean @Synchronized get() = saved.isNotEmpty()

    /** The backlight nodes found, with what they show now. */
    fun nodes(): List<Node> {
        val classes = File(sysClass, "backlight").list()?.toList()
        return candidateDirs(sysClass.path, classes).mapNotNull { dir ->
            usable(dir, readInt(File(dir, MAX)), readInt(File(dir, BRIGHTNESS)))
        }
    }

    /**
     * Whether this process may write any backlight node: root, or a phone that
     * lets the shell user write it. Most keep it for the system alone.
     */
    fun writable(): Boolean = nodes().any { File(it.dir, BRIGHTNESS).canWrite() }

    /**
     * Turns every lit node to 0, keeping what it showed. True when at least
     * one reads back 0 afterwards; a node that doesn't take 0 gets its value back.
     */
    @Synchronized
    fun turnOff(): Boolean {
        for (node in nodes()) {
            if (node.dir in saved || node.value == 0) continue
            if (write(node.dir, 0) && readInt(File(node.dir, BRIGHTNESS)) == 0) {
                saved[node.dir] = node.value
            } else {
                write(node.dir, node.value)
            }
        }
        keepRecord()
        return saved.isNotEmpty()
    }

    /**
     * Turns a node the phone lit again back to 0, keeping the value the phone
     * gave it as the one it gets back: the phone's own brightness (adaptive
     * brightness, say) writes over it while it's off.
     */
    @Synchronized
    fun keepDark() {
        var changed = false
        for (node in nodes()) {
            if (node.dir !in saved || node.value == 0) continue
            saved[node.dir] = node.value
            write(node.dir, 0)
            changed = true
        }
        if (changed) keepRecord()
    }

    /** Puts back every node turned off; true when there was one. */
    @Synchronized
    fun restore(): Boolean {
        if (saved.isEmpty()) return false
        val max = nodes().associate { it.dir to it.max }
        for ((dir, value) in saved) {
            val limit = max[dir] ?: continue
            write(dir, restoreValue(value, limit))
        }
        saved.clear()
        keepRecord()
        return true
    }

    /**
     * Puts back what an earlier helper of this boot turned off and couldn't
     * put back (it was killed). True when there was something.
     */
    @Synchronized
    fun restoreLeftover(): Boolean {
        if (saved.isNotEmpty()) return false
        val file = record ?: return false
        val text = runCatching { file.readText() }.getOrNull() ?: return false
        val nodes = nodes().associateBy { it.dir }
        val left = parseRecord(text, bootId(), nodes.keys)
        for ((dir, value) in left) write(dir, restoreValue(value, nodes.getValue(dir).max))
        runCatching { file.delete() }
        return left.isNotEmpty()
    }

    private fun keepRecord() {
        val file = record ?: return
        runCatching {
            if (saved.isEmpty()) {
                file.delete()
            } else {
                val boot = bootId()?.takeIf { it.isNotBlank() } ?: return
                file.writeText(recordText(boot, saved))
            }
        }.onFailure { System.err.println("can't keep the backlight's value: $it") }
    }

    private fun write(dir: String, value: Int): Boolean =
        runCatching { File(dir, BRIGHTNESS).writeText(value.toString()) }
            .onFailure { System.err.println("backlight $dir: $it") }
            .isSuccess

    companion object {
        /** What an earlier helper turned off, for the next one if it was killed. */
        const val RECORD = "/data/local/tmp/.nectarlink-trial-backlight"

        private const val BRIGHTNESS = "brightness"
        private const val MAX = "max_brightness"

        /**
         * The directories looked in under [sysClass]: each entry of its
         * `backlight` class ([backlightEntries], in name order), then the older
         * `leds/lcd-backlight`.
         */
        fun candidateDirs(sysClass: String, backlightEntries: List<String>?): List<String> =
            backlightEntries.orEmpty()
                .filter { it.isNotEmpty() && '/' !in it && it != "." && it != ".." }
                .sorted()
                .map { "$sysClass/backlight/$it" } + "$sysClass/leds/lcd-backlight"

        /** A node at [dir] whose [max] and [value] read as a backlight's; null otherwise. */
        fun usable(dir: String, max: Int?, value: Int?): Node? =
            if (max != null && max > 0 && value != null && value >= 0) Node(dir, max, value) else null

        /** What a node turned off from [saved] gets back: never above its [max], never below 0. */
        fun restoreValue(saved: Int, max: Int): Int = saved.coerceIn(0, max)

        /** The [record] of what's turned off, in this boot ([bootId]). */
        fun recordText(bootId: String, saved: Map<String, Int>): String = buildString {
            appendLine(bootId)
            for ((dir, value) in saved) appendLine("$dir $value")
        }

        /**
         * What a [record] says to put back: only when it's from this boot
         * ([bootId]), and only nodes found now ([nodes]), so nothing else is
         * ever written from it.
         */
        fun parseRecord(text: String, bootId: String?, nodes: Set<String>): Map<String, Int> {
            if (bootId.isNullOrBlank()) return emptyMap()
            val lines = text.lines()
            if (lines.firstOrNull()?.trim() != bootId) return emptyMap()
            return buildMap {
                for (line in lines.drop(1)) {
                    val dir = line.substringBeforeLast(' ', "")
                    val value = line.substringAfterLast(' ').trim().toIntOrNull() ?: continue
                    if (dir in nodes && value >= 0) put(dir, value)
                }
            }
        }

        private fun readInt(file: File): Int? = runCatching { file.readText().trim().toIntOrNull() }.getOrNull()
    }
}
