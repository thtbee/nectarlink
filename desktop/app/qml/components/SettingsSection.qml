// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
    // While the page's search looks through it: folded or not the picked one, its rows then
    // say by `visible` whether they'd show with the section open. Nothing is drawn meanwhile.
    property bool reading: false
    signal toggled()
    default property Component body
    readonly property alias header: fold
    // The rows, once built.
    readonly property alias bodyItem: bodyLoader.item
    readonly property bool loaded: bodyLoader.status === Loader.Ready

    // Builds the rows now, if they aren't yet: a background build still
    // under way finishes at once.
    function load() {
        build(true)
    }

    // Started from handlers, not bindings: a build in this frame runs
    // inside the write, and a binding mustn't. Once started it's kept.
    function build(now) {
        if (now && bodyLoader.asynchronous)
            bodyLoader.asynchronous = false
        if (!bodyLoader.active)
            bodyLoader.active = true
    }
    onShownChanged: if (shown) build(true)
    onPrefetchChanged: if (prefetch) build(false)
    Component.onCompleted: {
        if (shown)
            build(true)
        else if (prefetch)
            build(false)
    }

    width: parent ? parent.width : 0
    visible: onePage || shown || reading
    spacing: 0

    Txt {
        visible: section.onePage && section.groupLabel.length > 0
        width: parent.width
        topPadding: 18
        bottomPadding: 8
        leftPadding: 4
        role: "label"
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

    // On one page it opens under its header; the sections below make room.
    Grow {
        id: opening
        width: parent.width
        open: section.shown
        moves: section.onePage
        reading: section.reading
        Column {
            width: parent.width
            Item {
                visible: section.onePage
                width: 1
                height: 10
            }
            // Shown, or asked for through load(), it builds in this frame; in the
            // background it builds between frames. Turning synchronous part way
            // through a background build finishes that build at once.
            Loader {
                id: bodyLoader
                width: parent.width
                active: false
                asynchronous: true
                sourceComponent: section.body
            }
            Item {
                visible: section.onePage
                width: 1
                height: 18
            }
        }
    }
}
