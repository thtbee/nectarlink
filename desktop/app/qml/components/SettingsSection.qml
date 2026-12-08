// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// One section of Settings (#813, #293). In the sidebar layout only the
// picked section shows, under the page's own heading; on one page (and in
// narrow windows) every section has a fold header and opens in place.
//
// The section's rows are its one child (a SettingsBody when there are
// several), built the first time they're wanted rather than with the page,
// so opening Settings builds only the section on screen. A shown section is
// built at once; with `prefetch` the others are built in the background, a
// little each frame. load() builds them now, for search and links. Once
// built they stay, folded or not, so search still finds them.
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
    // Build the rows in the background, if they aren't yet.
    property bool prefetch: false
    signal toggled()
    default property Component body
    readonly property alias header: fold
    // The rows, once built.
    readonly property alias bodyItem: bodyLoader.item
    readonly property bool loaded: bodyLoader.status === Loader.Ready

    // Builds the rows now, if they aren't yet: a background build still
    // under way finishes at once.
    function load() {
        forced = true
        built = true
    }

    // Set once the rows are first wanted; they're kept from then on.
    property bool built: false
    property bool forced: false
    readonly property bool wanted: shown || prefetch
    onWantedChanged: if (wanted) built = true
    Component.onCompleted: if (wanted) built = true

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

    // Shown, or asked for through load(), it builds in this frame; in the
    // background it builds between frames. Turning synchronous part way
    // through a background build finishes that build at once.
    Loader {
        id: bodyLoader
        visible: section.shown
        width: parent.width
        active: section.built || section.wanted
        asynchronous: !section.shown && !section.forced
        sourceComponent: section.body
    }

    Item {
        visible: section.onePage && section.shown
        width: 1
        height: 18
    }
}
