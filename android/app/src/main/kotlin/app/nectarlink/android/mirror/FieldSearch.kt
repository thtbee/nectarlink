// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

/**
 * Finds a text box in the windows on screen when Android doesn't say which one has the
 * focus. Every node is a call into its app, and a page in a browser has thousands, so the
 * search has its limits ([MAX_DEPTH], [MAX_NODES]) and goes over them only once.
 */
internal object FieldSearch {
    /**
     * The first box with the focus under [roots]; without one, the first box at all, unless
     * [focusedOnly]. Null when there's none within the limits.
     */
    fun <N : Any> find(
        roots: List<N>,
        focusedOnly: Boolean,
        children: (N) -> Int,
        child: (N, Int) -> N?,
        editable: (N) -> Boolean,
        focused: (N) -> Boolean,
    ): N? {
        var left = MAX_NODES
        var other: N? = null

        fun walk(node: N, depth: Int): N? {
            if (left-- <= 0) return null
            if (editable(node)) {
                if (focused(node)) return node
                if (other == null) other = node
            }
            if (depth >= MAX_DEPTH) return null
            for (i in 0 until children(node)) {
                if (left <= 0) return null
                child(node, i)?.let { walk(it, depth + 1) }?.let { return it }
            }
            return null
        }

        for (root in roots) walk(root, 0)?.let { return it }
        return other.takeIf { !focusedOnly }
    }

    const val MAX_DEPTH = 50
    const val MAX_NODES = 800

    /** After finding nothing, how long until it looks again without anything having changed. */
    const val LOOK_AGAIN_MS = 500L
}
