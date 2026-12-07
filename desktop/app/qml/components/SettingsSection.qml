// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// One section of Settings (#813, #293). In the sidebar layout only the
// picked section shows, under the page's own heading; on one page (and in
// narrow windows) every section has a fold header and opens in place.
// Folded sections keep their rows, so search still finds them.
Column {
    id: section
    // Read by the page's search and deep links.
    property string settingsSection
    property string iconPath
    // The header icon in Appearance's lighter set (FoldHeader.lightIcon).
    property bool lightIcon: false
    property string title
    property string subtitle
    // The group label above the section on one page ("Your devices"), or "".
    property string groupLabel
    property bool onePage: false
    // Whether the body shows: the picked section, or an open one.
    property bool shown: false
    property bool isNew: false
    property string badgeText
    property string chipKind
    property string chipText
    signal toggled()
    default property alias content: body.data
    readonly property alias header: fold

    width: parent ? parent.width : 0
    visible: onePage || shown
    spacing: 0

    Txt {
        visible: section.onePage && section.groupLabel.length > 0
        width: parent.width
        topPadding: 18
        bottomPadding: 8
        leftPadding: 4
        role: "label"
        font.family: Theme.fontLabel
        font.capitalization: Theme.graphite ? Font.AllUppercase : Font.MixedCase
        font.letterSpacing: Theme.graphite && !Theme.arabic ? 0.8 : 0
        muted: true
        text: section.groupLabel
        Accessible.role: Accessible.Heading
    }

    FoldHeader {
        id: fold
        visible: section.onePage
        width: parent.width
        iconPath: section.iconPath
        lightIcon: section.lightIcon
        title: section.title
        subtitle: section.subtitle
        open: section.shown
        isNew: section.isNew
        badgeText: section.badgeText
        chipKind: section.chipKind
        chipText: section.chipText
        onToggled: section.toggled()
    }

    Item {
        visible: section.onePage && section.shown
        width: 1
        height: 10
    }

    Column {
        id: body
        visible: section.shown
        width: parent.width
        spacing: Theme.gutter
        bottomPadding: section.onePage ? 18 : 0
    }
}
