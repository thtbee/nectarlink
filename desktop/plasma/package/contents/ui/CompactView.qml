// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Layouts
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.components as PlasmaComponents
import org.kde.kirigami as Kirigami
import "../code/widget.js" as Widget

// In a panel: the phone and its charge. Nothing but a faint phone while it's away.
MouseArea {
    id: view

    required property var widget

    readonly property bool inPanel: Plasmoid.formFactor === PlasmaCore.Types.Horizontal || vertical
    readonly property bool vertical: Plasmoid.formFactor === PlasmaCore.Types.Vertical
    readonly property int level: Widget.level(widget.shown)
    readonly property bool percentage: level >= 0 && Plasmoid.configuration.panelShows !== "icon"
    readonly property bool icon: !percentage || Plasmoid.configuration.panelShows !== "percentage"
    // The panel's thickness less its own margins is what we get.
    readonly property int iconSize: Kirigami.Units.iconSizes.roundedIconSize(
        vertical ? width : inPanel ? height : Math.min(width, height * (percentage ? 0.7 : 1)))

    property bool wasExpanded: false

    Layout.minimumWidth: vertical ? 0 : inPanel ? content.implicitWidth : Kirigami.Units.iconSizes.small
    Layout.maximumWidth: inPanel && !vertical ? Layout.minimumWidth : -1
    Layout.minimumHeight: vertical ? content.implicitHeight : 0
    Layout.maximumHeight: vertical ? Layout.minimumHeight : -1

    hoverEnabled: true
    acceptedButtons: Qt.LeftButton
    onPressed: wasExpanded = widget.expanded
    onClicked: widget.expanded = !wasExpanded

    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: widget.toolTipMainText
    Accessible.description: widget.toolTipSubText
    Accessible.onPressAction: widget.expanded = !widget.expanded
    Keys.onPressed: event => {
        if ([Qt.Key_Space, Qt.Key_Enter, Qt.Key_Return, Qt.Key_Select].indexOf(event.key) >= 0) {
            widget.expanded = !widget.expanded
            event.accepted = true
        } else if (widget.paste(event, widget.shown)) {
            // As after a drop: it says what came of it, and closes.
            widget.openForDrag()
            widget.dragLeft(true)
        }
    }

    GridLayout {
        id: content
        anchors.centerIn: parent
        flow: view.inPanel && !view.vertical ? GridLayout.LeftToRight : GridLayout.TopToBottom
        rowSpacing: 0
        columnSpacing: Kirigami.Units.smallSpacing

        DeviceIcon {
            visible: view.icon
            Layout.alignment: Qt.AlignCenter
            Layout.preferredWidth: view.iconSize
            Layout.preferredHeight: view.iconSize
            device: view.widget.shown
        }

        PlasmaComponents.Label {
            visible: view.percentage
            Layout.alignment: Qt.AlignCenter
            Layout.maximumWidth: view.vertical ? view.width : -1
            text: view.widget.percent(view.level)
            textFormat: Text.PlainText
            horizontalAlignment: Text.AlignHCenter
            fontSizeMode: view.vertical ? Text.HorizontalFit : Text.FixedSize
            minimumPixelSize: 6
            color: Widget.low(view.widget.shown) ? Kirigami.Theme.negativeTextColor : Kirigami.Theme.textColor
        }
    }

    // Files dropped here go to the device shown when they came over it, even if
    // another is shown by then. The popup opens meanwhile: it says which one
    // that is, and takes them for another.
    DropArea {
        anchors.fill: parent
        onEntered: drag => {
            if (drag.hasUrls) {
                view.widget.dragEntered()
                view.widget.dropTarget = view.widget.shown ? view.widget.shown.id : ""
                open.start()
            } else {
                drag.accepted = false
            }
        }
        onExited: {
            open.stop()
            view.widget.dropTarget = ""
            view.widget.dragLeft(false)
        }
        onDropped: drop => {
            open.stop()
            const device = Widget.withId(view.widget.devices, view.widget.dropTarget)
            view.widget.dropTarget = ""
            if (device)
                view.widget.sendFiles(device, drop.urls)
            view.widget.openForDrag()
            view.widget.dragLeft(true)
            drop.accept(Qt.CopyAction)
        }
    }

    Timer {
        id: open
        interval: 400
        onTriggered: view.widget.openForDrag()
    }
}
