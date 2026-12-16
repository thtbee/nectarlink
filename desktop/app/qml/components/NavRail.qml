// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// The main window's leading navigation rail: logo mark at the top, page
// destinations in the middle, paired device chip (or pinned device stack, #873)
// and pair button anchored at the bottom. As the window shrinks, destination
// gaps tighten, items go compact, and only then do the middle destinations
// scroll so the bottom phone entry stays reachable at every allowed height in
// every theme.
Rectangle {
    id: rail

    property string page: "home"
    property int notificationsBadge: 0
    property int messagesBadge: 0
    property int callsBadge: 0
    property int currentDeviceIndex: 0
    property string currentDeviceName: ""
    property int otherDevicesBadge: 0
    property var railPinned: []
    property var deviceBadges: ({})
    property bool deviceMenuOpen: false

    signal pageSelected(string page)
    signal devicePicked(int row)
    signal deviceMenuRequested()
    signal pairRequested()

    readonly property var shownPinnedIds: deviceStack.active ? deviceStack.shownIds : []
    readonly property var foldedPinnedIds: deviceStack.active ? deviceStack.foldedIds : []

    property string hoveredNav: ""

    // Room between the logo mark and the bottom controls (device chip / pinned
    // stack + pair button). Keeping that reserve guarantees the phone entry is
    // never dropped at small heights in any theme.
    readonly property real navTop: mark.y + mark.height + Theme.gutter
    readonly property real bottomReserve: deviceStack.active
        ? deviceStack.compactHeight + deviceStack.anchors.topMargin + deviceStack.anchors.bottomMargin
        : (DeviceList.count > 0
            ? deviceChip.height + deviceChip.anchors.bottomMargin + 8
            : 10)
    readonly property real navRoom: Math.max(0, pairButton.y - navTop - bottomReserve)

    function revealNav(item) {
        if (!item || !navFlick.overflows)
            return
        const top = item.y
        const bottom = item.y + item.height
        if (top < navFlick.contentY)
            navFlick.contentY = top
        else if (bottom > navFlick.contentY + navFlick.height)
            navFlick.contentY = Math.max(0, bottom - navFlick.height)
    }

    function revealSelectedNav() {
        for (let i = 0; i < navColumn.children.length; i++) {
            const child = navColumn.children[i]
            if (child && child.selected) {
                revealNav(child)
                return
            }
        }
    }

    onPageChanged: Qt.callLater(revealSelectedNav)

    width: Theme.railWidth
    color: "transparent"

    Rectangle {
        id: mark
        anchors.horizontalCenter: parent.horizontalCenter
        // Centered on the top bar, level with the page title and the window buttons.
        y: (Theme.topBarHeight - height) / 2
        width: 38; height: 38
        radius: Theme.radiusSm
        color: Theme.graphite ? Theme.surfaceContent : Theme.primary
        PathIcon {
            anchors.centerIn: parent
            size: 22
            path: Icons.mark
            largePath: Icons.markLarge
            color: Theme.graphite ? Theme.surface : Theme.primaryContent
        }
    }

    Flickable {
        id: navFlick
        objectName: "railNavFlick"
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: mark.bottom
        anchors.topMargin: Theme.gutter
        height: Math.max(0, Math.min(navColumn.height, rail.navRoom))
        contentWidth: width
        contentHeight: navColumn.height
        readonly property bool overflows: contentHeight > height + 0.5
        clip: overflows
        interactive: overflows
        boundsBehavior: Flickable.StopAtBounds
        onOverflowsChanged: {
            if (!overflows)
                contentY = 0
            else
                rail.revealSelectedNav()
        }
        onHeightChanged: {
            const maxY = Math.max(0, contentHeight - height)
            if (contentY > maxY)
                contentY = maxY
        }
        onContentHeightChanged: {
            const maxY = Math.max(0, contentHeight - height)
            if (contentY > maxY)
                contentY = maxY
        }

        Column {
            id: navColumn
            objectName: "railNavColumn"
            anchors.horizontalCenter: parent.horizontalCenter
            // Up to 8 px between the items in a tall window, down to 2 px in a
            // short one (#912), then compact items before navFlick scrolls so
            // the device entry below never disappears.
            readonly property int gaps: Math.max(1, children.length - 1)
            readonly property int fullItemHeight: Theme.fluent ? 52 : 54
            readonly property bool compactItems: rail.navRoom < children.length * fullItemHeight + gaps * 2
            readonly property int itemsHeight: children.length > 0 ? children.length * children[0].implicitHeight : 0
            spacing: {
                if (deviceStack.active) {
                    // Pinned devices (#873) come first: room for them with
                    // their names if the gaps keep 2 px (a long one on two
                    // lines if it can, #1066), else without; the gaps get
                    // what's left.
                    const room = Math.max(0, pairButton.y - rail.navTop - itemsHeight
                        - deviceStack.anchors.topMargin - deviceStack.anchors.bottomMargin)
                    for (const named of [deviceStack.tallNeed, deviceStack.fullNeed]) {
                        const withNames = Math.floor((room - named) / gaps)
                        if (withNames >= 2)
                            return Math.min(8, withNames)
                    }
                    return Math.max(2, Math.min(8, Math.floor((room - deviceStack.compactNeed) / gaps)))
                }
                const room = Math.max(0, rail.navRoom - itemsHeight)
                return Math.max(2, Math.min(8, Math.floor(room / gaps)))
            }
            NavItem {
                objectName: "railNav_home"
                compact: navColumn.compactItems
                iconPath: Icons.home
                text: qsTranslate("MainWindow", "Home")
                selected: rail.page === "home" || rail.page === "timeline" || rail.page === "chat"
                activeHover: rail.hoveredNav === "home"
                onHoveredChanged: {
                    if (hovered) rail.hoveredNav = "home"
                    else if (rail.hoveredNav === "home") rail.hoveredNav = ""
                }
                onActiveFocusChanged: if (activeFocus) rail.revealNav(this)
                onClicked: rail.pageSelected("home")
            }
            NavItem {
                objectName: "railNav_notifications"
                compact: navColumn.compactItems
                iconPath: Icons.bell
                text: qsTranslate("MainWindow", "Notifications", "Side rail label; keep it short")
                badge: rail.notificationsBadge
                selected: rail.page === "notifications"
                activeHover: rail.hoveredNav === "notifications"
                onHoveredChanged: {
                    if (hovered) rail.hoveredNav = "notifications"
                    else if (rail.hoveredNav === "notifications") rail.hoveredNav = ""
                }
                onActiveFocusChanged: if (activeFocus) rail.revealNav(this)
                onClicked: rail.pageSelected("notifications")
            }
            NavItem {
                objectName: "railNav_messages"
                compact: navColumn.compactItems
                iconPath: Icons.messages
                text: qsTranslate("MainWindow", "Messages")
                badge: rail.messagesBadge
                selected: rail.page === "messages"
                activeHover: rail.hoveredNav === "messages"
                onHoveredChanged: {
                    if (hovered) rail.hoveredNav = "messages"
                    else if (rail.hoveredNav === "messages") rail.hoveredNav = ""
                }
                onActiveFocusChanged: if (activeFocus) rail.revealNav(this)
                onClicked: rail.pageSelected("messages")
            }
            NavItem {
                objectName: "railNav_calls"
                compact: navColumn.compactItems
                iconPath: Icons.call
                text: qsTranslate("MainWindow", "Calls")
                badge: rail.callsBadge
                selected: rail.page === "calls"
                activeHover: rail.hoveredNav === "calls"
                onHoveredChanged: {
                    if (hovered) rail.hoveredNav = "calls"
                    else if (rail.hoveredNav === "calls") rail.hoveredNav = ""
                }
                onActiveFocusChanged: if (activeFocus) rail.revealNav(this)
                onClicked: rail.pageSelected("calls")
            }
            NavItem {
                objectName: "railNav_photos"
                compact: navColumn.compactItems
                iconPath: Icons.photo
                text: qsTranslate("MainWindow", "Photos")
                selected: rail.page === "photos"
                activeHover: rail.hoveredNav === "photos"
                onHoveredChanged: {
                    if (hovered) rail.hoveredNav = "photos"
                    else if (rail.hoveredNav === "photos") rail.hoveredNav = ""
                }
                onActiveFocusChanged: if (activeFocus) rail.revealNav(this)
                onClicked: rail.pageSelected("photos")
            }
            NavItem {
                objectName: "railNav_apps"
                compact: navColumn.compactItems
                iconPath: Icons.apps
                text: qsTranslate("MainWindow", "Apps")
                selected: rail.page === "apps"
                activeHover: rail.hoveredNav === "apps"
                onHoveredChanged: {
                    if (hovered) rail.hoveredNav = "apps"
                    else if (rail.hoveredNav === "apps") rail.hoveredNav = ""
                }
                onActiveFocusChanged: if (activeFocus) rail.revealNav(this)
                onClicked: rail.pageSelected("apps")
            }
            NavItem {
                objectName: "railNav_deck"
                compact: navColumn.compactItems
                iconPath: Icons.deck
                text: qsTranslate("MainWindow", "Deck")
                selected: rail.page === "deck"
                activeHover: rail.hoveredNav === "deck"
                onHoveredChanged: {
                    if (hovered) rail.hoveredNav = "deck"
                    else if (rail.hoveredNav === "deck") rail.hoveredNav = ""
                }
                onActiveFocusChanged: if (activeFocus) rail.revealNav(this)
                onClicked: rail.pageSelected("deck")
            }
            NavItem {
                objectName: "railNav_guide"
                compact: navColumn.compactItems
                iconPath: Icons.book
                text: qsTranslate("MainWindow", "Guide")
                selected: rail.page === "guide"
                activeHover: rail.hoveredNav === "guide"
                onHoveredChanged: {
                    if (hovered) rail.hoveredNav = "guide"
                    else if (rail.hoveredNav === "guide") rail.hoveredNav = ""
                }
                onActiveFocusChanged: if (activeFocus) rail.revealNav(this)
                onClicked: rail.pageSelected("guide")
            }
            NavItem {
                objectName: "railNav_settings"
                compact: navColumn.compactItems
                iconPath: Icons.settings
                text: qsTranslate("MainWindow", "Settings")
                selected: rail.page === "settings"
                activeHover: rail.hoveredNav === "settings"
                onHoveredChanged: {
                    if (hovered) rail.hoveredNav = "settings"
                    else if (rail.hoveredNav === "settings") rail.hoveredNav = ""
                }
                onActiveFocusChanged: if (activeFocus) rail.revealNav(this)
                onClicked: rail.pageSelected("settings")
            }
        }
    }
    ScrollRail {
        objectName: "railNavScrollRail"
        flick: navFlick
        inset: 1
    }

    // The device the pages show: click to pick another. Always stays
    // reachable above the pair button (the middle nav items tighten and scroll
    // first).
    FocusScope {
        id: deviceChip
        objectName: "railDeviceChip"
        visible: DeviceList.count > 0 && !deviceStack.active
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: pairButton.top
        anchors.bottomMargin: 14
        width: Theme.railWidth - 8
        height: chipIcon.height + chipName.height + 8
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: rail.otherDevicesBadge > 0
            ? qsTranslate("MainWindow", "Device: %1. Switch device, %n new on the others", "", rail.otherDevicesBadge).arg(rail.currentDeviceName)
            : qsTranslate("MainWindow", "Device: %1. Switch device").arg(rail.currentDeviceName)
        Accessible.onPressAction: rail.deviceMenuRequested()
        Keys.onPressed: (event) => {
            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                rail.deviceMenuRequested()
                event.accepted = true
            }
        }
        Rectangle {
            id: chipIcon
            anchors.horizontalCenter: parent.horizontalCenter
            width: 40; height: 40
            radius: width / 2
            color: chipMouse.containsMouse || rail.deviceMenuOpen ? Theme.secondaryContainer : Theme.surfaceContainerHigh
            border.width: Theme.focusVisible(deviceChip) ? 2 : 1
            border.color: Theme.focusVisible(deviceChip) ? Theme.primary : Theme.outlineVariant
            Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }
            // The row of the device shown gives its kind and whether it's online.
            Repeater {
                model: DeviceList
                delegate: Item {
                    required property int index
                    required property string kind
                    required property bool online
                    visible: index === rail.currentDeviceIndex
                    anchors.fill: parent
                    Icon {
                        anchors.centerIn: parent
                        size: Theme.iconLg
                        name: kind === "tablet" || kind === "phone" ? Icons.phone : Icons.laptop
                        color: Theme.surfaceContent
                    }
                    StatusDot {
                        anchors.right: parent.right
                        anchors.bottom: parent.bottom
                        anchors.rightMargin: -2
                        anchors.bottomMargin: -2
                        online: parent.online
                    }
                }
            }
        }
        // What's waiting on the other devices: a reason to click.
        Badge {
            readonly property real ltrX: chipIcon.x + chipIcon.width - width / 2 - 2
            x: LayoutMirroring.enabled ? parent.width - ltrX - width : ltrX
            y: chipIcon.y - 4
            count: rail.otherDevicesBadge
        }
        Txt {
            id: chipName
            objectName: "railDeviceChipLabel"
            anchors.top: chipIcon.bottom
            anchors.topMargin: 4
            anchors.horizontalCenter: parent.horizontalCenter
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            text: rail.currentDeviceName
            role: "caption"
            muted: true
            elide: Text.ElideRight
        }
        MouseArea {
            id: chipMouse
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Theme.controlCursor
            onClicked: rail.deviceMenuRequested()
        }
    }

    // With devices pinned (#873), they stand here in place of the chip:
    // each one a click away, More for the rest.
    RailDeviceStack {
        id: deviceStack
        objectName: "railDeviceStack"
        readonly property bool active: rail.railPinned.length > 0
        visible: active
        anchors.top: navFlick.bottom
        anchors.topMargin: 8
        anchors.bottom: pairButton.top
        anchors.bottomMargin: 14
        anchors.horizontalCenter: parent.horizontalCenter
        width: Theme.railWidth
        pinnedIds: active ? rail.railPinned : []
        currentIndex: rail.currentDeviceIndex
        badges: rail.deviceBadges
        menuOpen: rail.deviceMenuOpen
        onPicked: (row) => rail.devicePicked(row)
        onMoreRequested: rail.deviceMenuRequested()
        // The last pin was unpinned from the keyboard: the chip is back.
        onFocusReleased: if (deviceChip.visible) deviceChip.forceActiveFocus(Qt.TabFocusReason)
    }

    IconButton {
        id: pairButton
        objectName: "railPairButton"
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 18
        iconPath: Icons.plus
        label: qsTranslate("MainWindow", "Pair a new device")
        tonal: true
        onClicked: rail.pairRequested()
    }
}
