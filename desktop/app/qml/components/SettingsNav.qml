// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// The Settings sidebar: the sections in their groups (wide windows, Sidebar
// layout). A short window scrolls it, with a scrollbar beside it, and the
// section shown, or the one Tab moves to, is kept in view (#1158).
Item {
    id: nav
    // [{ id, title }]
    property var groups: []
    // [{ id, group, title, icon, light }]
    property var categories: []
    // The section shown.
    property string currentSection: ""
    // Each section's problem chip, by ID: { kind, text }.
    property var statuses: ({})
    // The sections with settings not looked at yet.
    property var newSections: []
    signal picked(string id)

    readonly property alias flick: categoryRail

    function statusOf(id) {
        return statuses[id] || ({ kind: "", text: "" })
    }

    // The row for a section, once built.
    function itemFor(id) {
        for (let g = 0; g < groupRows.count; g++) {
            const group = groupRows.itemAt(g)
            const item = group ? group.itemFor(id) : null
            if (item)
                return item
        }
        return null
    }

    // Scrolls the list just enough for `item` to show, with a little room
    // around it; a group's first section brings its heading too.
    function reveal(item) {
        if (!item || categoryRail.contentHeight <= categoryRail.height)
            return
        const top = (item.index === 0 ? item.parent : item).mapToItem(railCol, 0, 0).y
        const bottom = item.mapToItem(railCol, 0, item.height).y
        const margin = 8
        const max = Math.max(0, categoryRail.contentHeight - categoryRail.height)
        let to = categoryRail.contentY
        if (top - margin < to)
            to = top - margin
        else if (bottom + margin > to + categoryRail.height)
            to = bottom + margin - categoryRail.height
        to = Math.max(0, Math.min(max, to))
        if (Math.abs(to - categoryRail.contentY) > 0.5) {
            categoryRail.cancelFlick()
            categoryRail.contentY = to
        }
    }

    function revealCurrent() {
        reveal(itemFor(currentSection))
    }

    // A link, search or the keyboard opened another section; or the window got
    // shorter, or the list was built.
    onCurrentSectionChanged: Qt.callLater(nav.revealCurrent)
    onHeightChanged: Qt.callLater(nav.revealCurrent)
    Component.onCompleted: Qt.callLater(nav.revealCurrent)

    Flickable {
        id: categoryRail
        objectName: "settingsNavList"
        anchors.fill: parent
        contentHeight: railCol.height
        interactive: contentHeight > height
        boundsBehavior: Flickable.StopAtBounds
        clip: true

        Column {
            id: railCol
            width: parent.width
            spacing: 2
            property string hoveredCategoryId: ""

            Repeater {
                id: groupRows
                model: nav.groups
                delegate: Column {
                    id: railGroup
                    required property var modelData
                    required property int index
                    width: railCol.width
                    spacing: 2

                    function itemFor(id) {
                        for (let i = 0; i < sectionRows.count; i++) {
                            const item = sectionRows.itemAt(i)
                            if (item && item.modelData.id === id)
                                return item
                        }
                        return null
                    }

                    Txt {
                        width: parent.width
                        topPadding: railGroup.index === 0 ? 0 : 12
                        bottomPadding: 4
                        leftPadding: 12
                        role: "label"
                        size: 11.5
                        font.family: Theme.fontLabel
                        font.capitalization: Theme.graphite ? Font.AllUppercase : Font.MixedCase
                        font.letterSpacing: Theme.graphite && !Theme.arabic ? 0.8 : 0
                        muted: true
                        wrapMode: Text.WordWrap
                        elide: Text.ElideNone
                        text: railGroup.modelData.title
                        Accessible.role: Accessible.Heading
                    }

                    Repeater {
                        id: sectionRows
                        model: nav.categories.filter((c) => c.group === railGroup.modelData.id)
                        delegate: Rectangle {
                            id: navItem
                            required property var modelData
                            required property int index
                            objectName: "settingsNav_" + modelData.id
                            readonly property bool selected: nav.currentSection === modelData.id
                            readonly property bool isHovered: railCol.hoveredCategoryId === modelData.id && navMouse.containsMouse
                            readonly property var status: nav.statusOf(modelData.id)
                            readonly property bool needs: status.kind === "need"
                            readonly property color fg: selected && !Theme.fluent && !Theme.glass
                                ? (Theme.graphite ? Theme.surface : Theme.secondaryContainerContent)
                                : Theme.surfaceContent
                            width: railGroup.width
                            // Long translations wrap to two lines.
                            height: Math.max(36, navLabel.implicitHeight + 16)
                            radius: Theme.radiusMd
                            activeFocusOnTab: true
                            // Tab moved here: the list scrolls to it.
                            onActiveFocusChanged: if (activeFocus) nav.reveal(navItem)
                            color: Theme.fluent
                                ? (navMouse.pressed ? Theme.subtleFillTertiary : (selected || isHovered ? Theme.subtleFillSecondary : "transparent"))
                                : selected
                                ? (Theme.graphite ? Theme.surfaceContent
                                    : (Theme.glass
                                        ? Qt.tint(Qt.rgba(1, 1, 1, Theme.dark ? 0.14 : 0.72), Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, Theme.dark ? 0.24 : 0.14))
                                        : Theme.secondaryContainer))
                                : (isHovered
                                    ? (Theme.glass ? Qt.rgba(1, 1, 1, Theme.dark ? 0.08 : 0.36)
                                        : Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, Theme.dark ? 0.06 : 0.04))
                                    : "transparent")

                            GlassRim {
                                visible: Theme.glass && navItem.selected && width > 0 && height > 0
                                radius: navItem.radius
                                elevated: false
                                strength: navItem.isHovered ? 1.25 : 1.0
                                Behavior on strength { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
                            }

                            // Fluent: the accent pill of the selected item, as in WinUI's NavigationView.
                            Rectangle {
                                visible: Theme.fluent && navItem.selected
                                anchors.left: parent.left
                                anchors.verticalCenter: parent.verticalCenter
                                width: 3
                                height: navMouse.pressed ? 10 : 16
                                radius: 1.5
                                color: Theme.primary
                            }
                            border.width: Theme.focusVisible(navItem) ? 2 : (Theme.graphite && selected ? 1 : 0)
                            border.color: Theme.focusVisible(navItem) ? Theme.primary : Theme.outlineVariant

                            Accessible.role: Accessible.PageTab
                            Accessible.name: modelData.title
                            Accessible.description: status.text
                            Accessible.selected: selected
                            Accessible.onPressAction: nav.picked(modelData.id)
                            Keys.onPressed: (event) => {
                                if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                                    nav.picked(navItem.modelData.id)
                                    event.accepted = true
                                }
                            }

                            SettingsIcon {
                                id: navIcon
                                readonly property bool light: navItem.modelData.light === true
                                anchors.left: parent.left
                                anchors.leftMargin: 12
                                anchors.verticalCenter: parent.verticalCenter
                                // Appearance's glyph is 20 px in the same 18 px slot,
                                // so every label starts in one column.
                                width: 18; height: 18
                                glyphSize: light ? Theme.iconMd : Theme.iconSm
                                weight: light ? Theme.iconLightWeight : Theme.iconWeight
                                opticalSize: light ? Theme.iconLightOpticalSize : 0
                                source: navItem.modelData.icon
                                color: light && !navItem.selected ? Theme.surfaceContentVariant : navItem.fg
                            }
                            Txt {
                                id: navLabel
                                anchors.left: navIcon.right
                                anchors.leftMargin: 12
                                anchors.right: navTrail.left
                                anchors.rightMargin: 8
                                anchors.verticalCenter: parent.verticalCenter
                                role: "label"
                                size: 13
                                text: navItem.modelData.title
                                color: navItem.fg
                                wrapMode: Text.WordWrap
                                maximumLineCount: 2
                                elide: Text.ElideRight
                            }

                            Row {
                                id: navTrail
                                anchors.right: parent.right
                                anchors.rightMargin: 10
                                anchors.verticalCenter: parent.verticalCenter
                                spacing: 6
                                NewPill {
                                    visible: nav.newSections.indexOf(navItem.modelData.id) >= 0
                                    anchors.verticalCenter: parent.verticalCenter
                                }
                                // Not by color alone: an icon with its own name.
                                StrokeIcon {
                                    visible: navItem.needs
                                    anchors.verticalCenter: parent.verticalCenter
                                    width: 14; height: 14
                                    path: StrokeIcons.settingsWarning
                                    color: navItem.selected && !Theme.fluent ? navItem.fg : Theme.warning
                                    Accessible.role: Accessible.Graphic
                                    Accessible.name: navItem.status.text
                                }
                                Rectangle {
                                    visible: navItem.modelData.id === "devices" && DeviceList.count > 0
                                    anchors.verticalCenter: parent.verticalCenter
                                    height: 20
                                    width: Math.max(20, navBadgeTxt.implicitWidth + 10)
                                    radius: Theme.graphite ? Theme.radiusSm : 10
                                    color: navItem.selected
                                        ? Qt.rgba(navItem.fg.r, navItem.fg.g, navItem.fg.b, 0.16)
                                        : Theme.surfaceContainerHighest
                                    Txt {
                                        id: navBadgeTxt
                                        anchors.centerIn: parent
                                        role: "caption"
                                        text: String(DeviceList.count)
                                        color: navItem.selected ? navItem.fg : Theme.surfaceContentVariant
                                    }
                                }
                            }

                            MouseArea {
                                id: navMouse
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onContainsMouseChanged: {
                                    if (containsMouse)
                                        railCol.hoveredCategoryId = navItem.modelData.id
                                    else if (railCol.hoveredCategoryId === navItem.modelData.id)
                                        railCol.hoveredCategoryId = ""
                                }
                                onClicked: nav.picked(navItem.modelData.id)
                            }
                        }
                    }
                }
            }
        }
    }

    // In the gap between the list and the line beside it, clear of the rows'
    // badges. It brings the wheel scrolling too.
    ScrollRail {
        objectName: "settingsNavScrollRail"
        flick: categoryRail
        inset: -10
    }
}
