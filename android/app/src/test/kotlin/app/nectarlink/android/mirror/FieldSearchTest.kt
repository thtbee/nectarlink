// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class FieldSearchTest {
    private class Node(val name: String, val editable: Boolean = false, val focused: Boolean = false, vararg val children: Node)

    private var asked = 0

    private fun find(vararg roots: Node, focusedOnly: Boolean = false) = FieldSearch.find(
        roots.toList(),
        focusedOnly,
        children = { it.children.size },
        child = { node, i -> asked++; node.children[i] },
        editable = { it.editable },
        focused = { it.focused },
    )?.name

    @Test
    fun `the box with the focus wins, in whichever window, over one before it`() {
        val first = Node("window", children = arrayOf(Node("search", editable = true)))
        val second = Node("other", children = arrayOf(Node("message", editable = true, focused = true)))
        assertEquals("message", find(first, second))
        assertEquals("search", find(first))
        assertNull(find(first, focusedOnly = true))
        assertNull(find(Node("window", focused = true)))
    }

    @Test
    fun `a page with thousands of nodes is given up on, and gone over once`() {
        val page = Node("page", children = Array(10_000) { Node("text $it") })
        assertNull(find(page))
        assertTrue("$asked", asked <= FieldSearch.MAX_NODES)
    }

    @Test
    fun `a tree nested without end stops too`() {
        var deep = Node("box", editable = true, focused = true)
        repeat(FieldSearch.MAX_DEPTH + 1) { deep = Node("layer", children = arrayOf(deep)) }
        assertNull(find(deep))
    }
}
