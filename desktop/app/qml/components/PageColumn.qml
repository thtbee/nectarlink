// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The column a page's content stands in: it starts at the same edge on every
// page, level with the page's title, and never grows wider than reads well.
// Declare it in the page (or its Flickable's content); a list that scrolls
// by itself takes its `x` and `width`.
Column {
    id: column
    property real maxWidth: 1040
    // The page's own width: the content item of a Flickable has none.
    property real room: parent ? parent.width : 0

    width: Math.max(0, Math.min(maxWidth, room - Theme.contentPadding * 2))
    x: LayoutMirroring.enabled ? room - width - Theme.contentPadding : Theme.contentPadding
    y: Theme.contentPadding
    spacing: Theme.gutter
}
