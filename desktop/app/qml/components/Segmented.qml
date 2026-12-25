// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A segmented choice: `options` is a list of { value, label }. A value can be a
// number, as in the app size: `value` holds it as text, so they're compared as text.
Rectangle {
    id: segmented
    property var options: []
    property string value
    // When > 0, options wrap onto more lines instead of growing wider than this,
    // and any option wider than a line elides its label.
    property real maxWidth: 0
    // The same limit when the owner sets none: a ListRow gives its trailing
    // Segmented the row's width, so a choice too long for the row wraps there
    // instead of running off it. maxWidth wins when it's narrower.
    property real fitWidth: 0
    readonly property real widthLimit: maxWidth > 0 && fitWidth > 0 ? Math.min(maxWidth, fitWidth)
        : Math.max(maxWidth, fitWidth, 0)
    // The options built so far. In a Settings section built in the background
    // the options come one by one after the Repeater counts them, and itemAt()
    // tells no binding when they do: the widths below read this so they're
    // worked out again as each one arrives, not once with none there, which
    // left a Flow a few pixels wide and stacked every option.
    property int builtCount: 0
    signal picked(string value)

    readonly property int selectedIndex: {
        const opts = options || []
        for (let i = 0; i < opts.length; i++) {
            if (String(opts[i].value) === value)
                return i
        }
        return -1
    }
    readonly property Item selectedItem: (builtCount >= 0 && selectedIndex >= 0 && selectedIndex < segRepeater.count)
        ? segRepeater.itemAt(selectedIndex) : null

    readonly property int singleHeight: Theme.fluent ? 32 : 36
    readonly property int itemHeight: singleHeight - 6
    readonly property real maxInnerWidth: widthLimit > 0 ? Math.max(0, widthLimit - 6) : 0
    readonly property real unwrappedWidth: {
        let total = 0
        const n = builtCount >= 0 ? segRepeater.count : 0
        for (let i = 0; i < n; i++) {
            const item = segRepeater.itemAt(i)
            if (item)
                total += item.naturalWidth
        }
        if (n > 1)
            total += (n - 1) * row.spacing
        return total + 6
    }

    implicitHeight: Math.max(singleHeight, Math.ceil(row.implicitHeight) + 6)
    implicitWidth: Math.ceil(row.implicitWidth) + 6
    radius: Theme.graphite ? Theme.radiusSm : Theme.pill(singleHeight)
    color: Theme.graphite
        ? "transparent"
        : (Theme.fluent ? Theme.controlAltFill
            : (Theme.glass ? (Theme.dark ? Qt.rgba(0, 0, 0, 0.24) : Qt.rgba(0, 0, 0, 0.06)) : Theme.surfaceContainerHigh))
    border.width: Theme.graphite || Theme.glass || Theme.fluent ? 1 : 0
    border.color: Theme.fluent ? Theme.controlStroke : Theme.glass
        ? Qt.rgba(1, 1, 1, Theme.dark ? 0.14 : 0.56)
        : Theme.outlineVariant

    Accessible.role: Accessible.PageTabList

    // Sliding selection pill behind the segments.
    Rectangle {
        id: slideIndicator
        objectName: "segmentedHighlight"
        visible: segmented.selectedItem !== null
        // It slides on the snappy spring; at once the first time, when it
        // wasn't anywhere yet.
        property bool placed: false
        readonly property bool slides: placed && !Theme.reduceMotion
        function settle() { placed = width > 0 }
        onWidthChanged: if (placed !== (width > 0)) Qt.callLater(slideIndicator.settle)
        MotionSpring {
            id: sideX
            target: segmented.selectedItem ? row.x + segmented.selectedItem.x : row.x
            stiffness: Theme.springSnappy.stiffness
            damping: Theme.springSnappy.damping
            restDistance: 0.1
            restSpeed: 5
            enabled: slideIndicator.slides
        }
        MotionSpring {
            id: sideY
            target: segmented.selectedItem ? row.y + segmented.selectedItem.y : row.y
            stiffness: Theme.springSnappy.stiffness
            damping: Theme.springSnappy.damping
            restDistance: 0.1
            restSpeed: 5
            enabled: slideIndicator.slides
        }
        MotionSpring {
            id: sideWidth
            target: segmented.selectedItem ? segmented.selectedItem.width : 0
            stiffness: Theme.springSnappy.stiffness
            damping: Theme.springSnappy.damping
            restDistance: 0.1
            restSpeed: 5
            enabled: slideIndicator.slides
        }
        x: sideX.value
        y: sideY.value
        width: sideWidth.value
        height: segmented.selectedItem ? segmented.selectedItem.height : segmented.itemHeight
        radius: Theme.graphite ? Math.max(2, Theme.radiusSm - 2) : Theme.pill(height)
        color: Theme.graphite
            ? Theme.surfaceContent
            : Theme.fluent ? (Theme.dark ? Qt.rgba(1, 1, 1, 0.084) : "#FFFFFF")
            : (Theme.glass
                ? Qt.tint(Qt.rgba(1, 1, 1, Theme.dark ? 0.18 : 0.88), Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, Theme.dark ? 0.22 : 0.10))
                : (Theme.hive ? Theme.primaryContainer : Theme.surface))
        border.width: Theme.fluent ? 1 : 0
        border.color: Theme.fluent ? Theme.controlStroke : "transparent"
        GlassRim {
            radius: slideIndicator.radius
            strength: 1.15
            sheen: 1.1
        }
        // Fluent: an accent pill under the selected label.
        Rectangle {
            visible: Theme.fluent
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.bottom: parent.bottom
            anchors.bottomMargin: 2
            width: 16
            height: 3
            radius: 1.5
            color: Theme.primary
        }
    }

    Flow {
        id: row
        x: Math.max(3, Math.round((parent.width - implicitWidth) / 2))
        y: Math.max(3, Math.round((parent.height - implicitHeight) / 2))
        width: segmented.widthLimit > 0
            ? Math.min(Math.max(0, segmented.unwrappedWidth - 6), segmented.maxInnerWidth)
            : Math.max(0, segmented.unwrappedWidth - 6)
        spacing: 2
        Repeater {
            id: segRepeater
            model: segmented.options
            onItemAdded: segmented.builtCount += 1
            onItemRemoved: segmented.builtCount -= 1
            delegate: FocusScope {
                id: option
                required property var modelData
                required property int index
                readonly property bool selected: String(modelData.value) === segmented.value
                readonly property real naturalWidth: Math.ceil(label.implicitWidth) + 26
                width: segmented.widthLimit > 0
                    ? Math.min(naturalWidth, segmented.maxInnerWidth)
                    : naturalWidth
                height: segmented.itemHeight
                activeFocusOnTab: true
                scale: segMouse.pressed && !Theme.reduceMotion ? Theme.pressScale : 1.0
                Behavior on scale {
                    enabled: !Theme.reduceMotion
                    NumberAnimation { duration: 120; easing.type: Easing.OutCubic }
                }
                Accessible.role: Accessible.PageTab
                Accessible.name: modelData.label
                Accessible.selected: selected
                Accessible.onPressAction: segmented.picked(modelData.value)
                Keys.onPressed: (event) => {
                    if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                        segmented.picked(modelData.value)
                        event.accepted = true
                    }
                }
                Rectangle {
                    anchors.fill: parent
                    radius: Theme.graphite ? Math.max(2, Theme.radiusSm - 2) : Theme.pill(height)
                    color: "transparent"
                    Rectangle {
                        anchors.fill: parent
                        anchors.margins: -3
                        radius: parent.radius + 3
                        color: "transparent"
                        border.width: 2
                        border.color: Theme.primary
                        visible: Theme.focusVisible(option)
                    }
                }
                Txt {
                    id: label
                    objectName: "segmentedLabel"
                    anchors.centerIn: parent
                    width: Math.min(Math.ceil(implicitWidth), Math.max(0, parent.width - 26))
                    horizontalAlignment: Text.AlignHCenter
                    text: option.modelData.label
                    role: "label"
                    size: Theme.fluent ? 14 : Theme.typography.label.size
                    weight: Theme.fluent ? (option.selected ? 600 : 400) : Theme.typography.label.weight
                    color: option.selected
                        ? (Theme.graphite ? Theme.surface : (Theme.hive ? Theme.primaryContainerContent : Theme.surfaceContent))
                        : (segMouse.containsMouse ? Theme.surfaceContent : Theme.surfaceContentVariant)
                    Behavior on color { enabled: !Theme.reduceMotion; ColorAnimation { duration: Theme.fadeFast } }
                }
                MouseArea {
                    id: segMouse
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Theme.controlCursor
                    onClicked: segmented.picked(option.modelData.value)
                }
            }
        }
    }
}
