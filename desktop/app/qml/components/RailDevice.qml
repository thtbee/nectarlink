// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// A device in the navigation rail (#873): one pinned there, or `more`, the
// item that opens the rest. A round icon with the device's status dot, its
// name under it; `compact` leaves the name out (it's in the tooltip and the
// accessible name) so more devices fit in a short window, and `twoLines` lets
// a long name wrap onto a second line before it's cut short (#1066).
FocusScope {
    id: item
    property string deviceId
    // Its row in DeviceList, for its battery (#1019); -1 for none.
    property int deviceRow: -1
    property string name
    property string kind
    property bool online: false
    // The device the pages show.
    property bool selected: false
    // What's waiting on it (or, for `more`, on the devices it holds).
    property int badge: 0
    property bool compact: false
    // The name may take two lines; the item grows by one to hold them.
    property bool twoLines: false
    property bool more: false
    // `more` stands for the device the pages show: it isn't pinned, or it
    // didn't fit.
    property bool showsDevice: false
    // Ctrl+Shift+Up/Down and dragging move it (pinned items only).
    property bool movable: false
    // Its menu or the device list it opens is showing.
    property bool active: false
    // Lifted while it's dragged.
    property bool lifted: false

    readonly property bool hovered: mouse.containsMouse
    readonly property bool showingDevice: !more || showsDevice
    readonly property bool dim: showingDevice && !online
    // How wide the name can be, 4 px in from each side.
    readonly property real labelWidth: width - 8
    // What a larger Text size adds to the battery. It hangs that much lower,
    // so it doesn't cover the icon, and every item is that much taller, with
    // a battery or without, so they keep their rhythm.
    readonly property int batteryRoom: Preferences.batteryOnDevices ? battery.implicitHeight - 14 : 0

    signal activated
    // A right click, Shift+F10 or the Menu key, at a point in this item.
    signal menuRequested(real x, real y, bool byKeyboard)
    signal moveRequested(int by)
    // A drag, in scene coordinates: started past 8 px, then moved, then let go.
    signal dragStarted(point scenePos)
    signal dragMoved(point scenePos)
    signal dragFinished(point scenePos)
    signal dragCancelled

    implicitWidth: 84
    implicitHeight: batteryRoom + (compact ? 38 : 52 + (twoLines ? label.lineHeight : 0))
    activeFocusOnTab: true

    readonly property bool asleep: !online && Iphone.asleep(deviceId)
    readonly property string statusLine: (online
        ? qsTr("%1 · Connected", "Sidebar device tooltip; %1 is the device name").arg(name)
        : asleep ? qsTr("%1 · Asleep", "Sidebar device tooltip; %1 is the device name").arg(name)
        : qsTr("%1 · Not connected", "Sidebar device tooltip; %1 is the device name").arg(name))
        + (battery.shown ? " · " + battery.description : "")
    readonly property string spokenStatus: (online
        ? qsTr("%1, connected").arg(name)
        : asleep ? qsTr("%1, asleep").arg(name)
        : qsTr("%1, not connected").arg(name))
        + (battery.shown ? ", " + battery.description : "")
    readonly property string tip: more
        ? (showsDevice
            ? qsTr("More devices · %1", "Sidebar tooltip; %1 is a device name and its status").arg(statusLine)
            : qsTr("More devices"))
        : statusLine

    Accessible.role: Accessible.PageTab
    Accessible.name: {
        const base = !more ? spokenStatus
            : (showsDevice ? qsTr("More devices, showing %1").arg(spokenStatus) : qsTr("More devices"))
        return badge > 0 ? qsTr("%1, %n new", "", badge).arg(base) : base
    }
    Accessible.description: !movable ? ""
        : (Qt.platform.os === "osx"
            ? qsTr("Command+Shift+Up or Command+Shift+Down moves it.")
            : qsTr("Ctrl+Shift+Up or Ctrl+Shift+Down moves it."))
    Accessible.selected: selected
    Accessible.onPressAction: item.activated()

    Keys.onPressed: (event) => {
        const reorder = (event.modifiers & Qt.ControlModifier) && (event.modifiers & Qt.ShiftModifier)
        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
            item.activated()
            event.accepted = true
        } else if (reorder && (event.key === Qt.Key_Up || event.key === Qt.Key_Down)) {
            // Taken even where it can't move, so the keys don't reach the page.
            if (item.movable)
                item.moveRequested(event.key === Qt.Key_Up ? -1 : 1)
            event.accepted = true
        } else if (event.key === Qt.Key_Menu
                || (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier))) {
            item.menuRequested(circle.x + circle.width / 2, circle.y + circle.height / 2, true)
            event.accepted = true
        }
    }

    // Fluent: a subtle fill on hover and when selected, and an accent pill at
    // the left edge of the selected one, as on the pages above.
    Rectangle {
        visible: Theme.fluent
        anchors.fill: parent
        anchors.leftMargin: 2
        anchors.rightMargin: 2
        radius: 4
        color: mouse.pressed ? Theme.subtleFillTertiary
            : (item.selected || item.hovered || item.active || item.lifted ? Theme.subtleFillSecondary : "transparent")
        Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: 83 } }
        Rectangle {
            anchors.left: parent.left
            anchors.verticalCenter: parent.verticalCenter
            width: 3
            height: mouse.pressed ? 10 : 16
            radius: 1.5
            color: Theme.primary
            opacity: item.selected ? 1 : 0
            Behavior on height { enabled: !Theme.reduceMotion; NumberAnimation { duration: 167; easing.type: Easing.OutCubic } }
            Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: 167 } }
        }
    }

    Rectangle {
        id: circle
        objectName: "railDeviceCircle"
        anchors.horizontalCenter: parent.horizontalCenter
        y: item.compact ? (item.height - item.batteryRoom - height) / 2 : 2
        width: 32; height: 32
        radius: width / 2
        scale: mouse.pressed && !item.lifted ? Theme.pressScale : 1.0
        Behavior on scale { enabled: !Theme.reduceMotion; NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
        // Selected: the rail's indicator, as a page's pill is drawn (Fluent
        // marks it with the accent pill instead).
        readonly property bool indicated: item.selected && !Theme.fluent
        color: indicated
            ? (Theme.glass
                ? Qt.tint(Qt.rgba(1, 1, 1, Theme.dark ? 0.14 : 0.62), Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, Theme.dark ? 0.28 : 0.22))
                : Theme.indicator)
            : (item.hovered || item.active || item.lifted ? Theme.secondaryContainer : Theme.surfaceContainerHigh)
        border.width: 1
        border.color: indicated && Theme.glass ? Qt.rgba(1, 1, 1, Theme.dark ? 0.28 : 0.78) : Theme.outlineVariant
        Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }

        Icon {
            objectName: "railDeviceIcon"
            anchors.centerIn: parent
            // Up a little, clear of the battery under it.
            anchors.verticalCenterOffset: battery.shown ? -5 : 0
            size: Theme.iconSm
            opacity: item.dim ? 0.6 : 1
            name: !item.showingDevice ? Icons.more
                : (item.kind === "tablet" || item.kind === "phone" ? Icons.phone : Icons.laptop)
            color: circle.indicated ? Theme.indicatorContent
                : (Theme.fluent && item.selected ? Theme.primary
                    : (item.hovered || item.active || item.lifted ? Theme.secondaryContainerContent : Theme.surfaceContent))
            Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }
        }
        // The battery takes its place: only a connected device shows one.
        StatusDot {
            objectName: "railDeviceStatus"
            visible: item.showingDevice && !battery.shown
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.rightMargin: -3
            anchors.bottomMargin: -3
            online: item.online
        }
    }
    // Centered on the circle's lower edge, clear of the name (#1714).
    BatteryMark {
        id: battery
        objectName: "railDeviceBattery"
        anchors.horizontalCenter: circle.horizontalCenter
        // The nub at its end doesn't count (mirrored, this is too).
        anchors.horizontalCenterOffset: 1
        y: circle.y + circle.height + 2 + item.batteryRoom - height
        deviceRow: item.showingDevice ? item.deviceRow : -1
    }
    Badge {
        objectName: "railDeviceBadge"
        readonly property real ltrX: circle.x + circle.width - width / 2 - 2
        x: LayoutMirroring.enabled ? parent.width - ltrX - width : ltrX
        y: circle.y - 4
        count: item.badge
    }
    Txt {
        id: label
        objectName: "railDeviceLabel"
        visible: !item.compact
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.top: circle.bottom
        anchors.topMargin: 3 + (battery.shown ? item.batteryRoom : 0)
        width: item.labelWidth
        horizontalAlignment: Text.AlignHCenter
        // Two lines at most, then cut short; the whole name is in the
        // tooltip and the accessible name.
        wrapMode: item.twoLines ? Text.Wrap : Text.NoWrap
        maximumLineCount: item.twoLines ? 2 : 1
        elide: Text.ElideRight
        opacity: item.dim ? 0.6 : 1
        text: item.showingDevice ? item.name : qsTr("More", "Side rail label; keep it short")
        role: "caption"
        weight: Theme.graphite || Theme.fluent ? 400 : (item.selected ? 600 : 500)
        // As the pages' labels: full strength over Fluent's and Glass's see-through rail (#733).
        color: Theme.fluent || Theme.glass ? Theme.surfaceContent
            : (item.selected || item.hovered ? Theme.surfaceContent : Theme.surfaceContentVariant)
        Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }
    }
    // The focus ring, around the circle as around a page's pill.
    Rectangle {
        anchors.fill: Theme.fluent ? item : circle
        anchors.margins: Theme.fluent ? 0 : -3
        radius: Theme.fluent ? 6 : circle.radius + 3
        color: "transparent"
        border.width: 2
        border.color: Theme.primary
        visible: Theme.focusVisible(item)
    }

    Timer {
        id: tipTimer
        interval: 600
        running: mouse.containsMouse && !mouse.pressed && !item.lifted && !tipPill.shown
        onTriggered: {
            tipPill.reposition()
            tipPill.shown = true
        }
    }
    // Beside the item, in the window's top layer.
    Rectangle {
        id: tipPill
        objectName: "railDeviceTip"
        property bool shown: false
        parent: item.Window.contentItem ? item.Window.contentItem : item
        z: 1000
        visible: opacity > 0
        opacity: shown && mouse.containsMouse && !mouse.pressed && !item.lifted && item.visible ? 1 : 0
        Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }
        width: Math.min(tipText.implicitWidth + 18, 300)
        height: tipText.implicitHeight + 10
        radius: Theme.graphite ? Theme.radiusXs : Theme.radiusSm
        color: Theme.graphite ? Theme.surface : Theme.surfaceContainerHighest
        border.width: 1
        border.color: Theme.outlineVariant

        function reposition() {
            const host = parent
            if (!host || host.height <= 0)
                return
            const rtl = item.LayoutMirroring.enabled
            const at = item.mapToItem(host, rtl ? 0 : item.width, circle.y + circle.height / 2 - height / 2)
            x = Math.round(at.x + (rtl ? -width - 4 : 4))
            y = Math.round(Math.max(8, Math.min(host.height - height - 8, at.y)))
        }

        Txt {
            id: tipText
            anchors.centerIn: parent
            width: Math.min(implicitWidth, 282)
            role: "caption"
            color: Theme.surfaceContent
            text: item.tip
        }
    }
    Component.onDestruction: tipPill.shown = false

    MouseArea {
        id: mouse
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        cursorShape: item.lifted ? Qt.ClosedHandCursor : Theme.controlCursor
        property point pressAt: Qt.point(0, 0)
        property bool dragging: false
        // The release that ends a drag is also a click (the item moved with
        // the pointer); this skips that one.
        property bool dragged: false
        onContainsMouseChanged: if (!containsMouse) tipPill.shown = false
        onPressed: (event) => {
            tipPill.shown = false
            dragging = false
            dragged = false
            pressAt = mapToItem(null, event.x, event.y)
        }
        onPositionChanged: (event) => {
            if (!pressed || !(pressedButtons & Qt.LeftButton) || !item.movable)
                return
            const at = mapToItem(null, event.x, event.y)
            if (!dragging && Math.abs(at.y - pressAt.y) > 8) {
                dragging = true
                // The rail's own Flickable and the window mustn't take it now.
                preventStealing = true
                item.dragStarted(pressAt)
            }
            if (dragging)
                item.dragMoved(at)
        }
        onReleased: (event) => {
            if (dragging) {
                dragging = false
                dragged = true
                preventStealing = false
                item.dragFinished(mapToItem(null, event.x, event.y))
            }
        }
        onCanceled: {
            if (dragging) {
                dragging = false
                preventStealing = false
                item.dragCancelled()
            }
        }
        onClicked: (event) => {
            if (dragged) {
                dragged = false
                return
            }
            if (event.button === Qt.RightButton)
                item.menuRequested(event.x, event.y, false)
            else
                item.activated()
        }
    }
}
