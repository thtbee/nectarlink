// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// The main window's leading navigation rail: logo mark at the top, page
// destinations in the middle, paired device chip (or pinned device stack, #873)
// and pair button anchored at the bottom. As the window shrinks, destination
// gaps tighten, items go compact, then show their icons alone (their names in
// a tip), and only then do the middle destinations scroll, with Settings and
// the phone standing below them, in reach at every height in every theme.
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
    property var hiddenPages: []
    property int holdDelayMs: 280

    signal pageSelected(string page)
    signal reorderSheetRequested()
    signal devicePicked(int row)
    signal deviceMenuRequested()
    signal pairRequested()

    readonly property var shownPinnedIds: deviceStack.active ? deviceStack.shownIds : []
    readonly property var foldedPinnedIds: deviceStack.active ? deviceStack.foldedIds : []

    // Room between the logo mark and the bottom controls (device chip / pinned
    // stack + pair button). Keeping that reserve guarantees the phone entry is
    // never dropped at small heights in any theme.
    readonly property real navTop: mark.y + mark.height + Theme.gutter
    readonly property real bottomReserve: deviceStack.active
        ? deviceStack.compactHeight + deviceStack.anchors.topMargin + deviceStack.anchors.bottomMargin
        : (DeviceList.count > 0
            ? deviceChip.height + deviceChip.anchors.bottomMargin + 8
            : 10)
    readonly property real pagesRoom: Math.max(0, pairButton.y - navTop - bottomReserve)
    // Not even the icons fit: the list scrolls, and Settings stands below it.
    readonly property bool settingsPinned: pagesRoom < navColumn.totalCount * navColumn.iconItemHeight + (navColumn.totalCount - 1) * 2
    readonly property real navRoom: Math.max(0, pagesRoom - (settingsPinned ? navColumn.iconItemHeight + 4 : 0))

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
        const item = navColumn.selectedItem()
        if (item)
            revealNav(item)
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
        interactive: overflows && navColumn.dragFrom < 0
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

        RailNavList {
            id: navColumn
            objectName: "railNavColumn"
            anchors.horizontalCenter: parent.horizontalCenter
            scrollFlick: navFlick
            // Up to 8 px between the items in a tall window, down to 2 px in a
            // short one (#912), then compact items before navFlick scrolls so
            // the device entry below never disappears.
            readonly property int gaps: Math.max(1, itemCount - 1)
            readonly property bool compactItems: rail.pagesRoom < totalCount * fullItemHeight + (totalCount - 1) * 2
            iconOnly: rail.pagesRoom < totalCount * compactItemHeight + (totalCount - 1) * 2
            settingsPinned: rail.settingsPinned
            readonly property int itemsHeight: itemCount * itemHeight
            compact: compactItems
            spacing: {
                if (deviceStack.active) {
                    // Pinned devices (#873) come first: room for them with
                    // their names if the gaps keep 2 px (a long one on two
                    // lines if it can, #1066), else without; the gaps get
                    // what's left.
                    const room = Math.max(0, pairButton.y - rail.navTop - itemsHeight
                        - (rail.settingsPinned ? iconItemHeight + 4 : 0)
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
            currentPage: rail.page
            notificationsBadge: rail.notificationsBadge
            messagesBadge: rail.messagesBadge
            callsBadge: rail.callsBadge
            hiddenPages: rail.hiddenPages
            holdDelayMs: rail.holdDelayMs
            onPageSelected: (key) => rail.pageSelected(key)
            onReorderSheetRequested: rail.reorderSheetRequested()
            onItemFocused: (item) => rail.revealNav(item)
        }
    }
    NavItem {
        id: pinnedSettings
        objectName: rail.settingsPinned ? "navItem_settings" : ""
        visible: rail.settingsPinned
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.top: navFlick.bottom
        anchors.topMargin: visible ? 4 : 0
        height: visible ? implicitHeight : 0
        iconOnly: true
        iconPath: navColumn.iconFor("settings")
        text: navColumn.labelFor("settings")
        selected: navColumn.isSelected("settings")
        contextMenuEnabled: true
        onClicked: rail.pageSelected("settings")
        onMenuRequested: (x, y, byKeyboard) => navColumn.openMenu(pinnedSettings, x, y, "settings", byKeyboard)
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
        Accessible.description: chipBattery.description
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
        // The battery of the device shown (#1019).
        BatteryMark {
            id: chipBattery
            objectName: "railDeviceChipBattery"
            readonly property real ltrX: Math.max(-3, chipIcon.x + 6 - width)
            x: LayoutMirroring.enabled ? parent.width - ltrX - width : ltrX
            y: chipIcon.y - 1
            deviceRow: rail.currentDeviceIndex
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
        anchors.top: pinnedSettings.bottom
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
