// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The devices as chips in the title bar, after the page's title, when more
// than one is paired (#913). It takes `room` at most: long names get shorter
// first, then the chips that don't fit fold into one ("+2") that opens a menu
// with the rest. The selected one is the last to fold.
Item {
    id: bar
    objectName: "devicePillBar"
    property int current: 0
    property bool showAllOption: false
    property string allLabel: qsTr("All phones")
    property bool allSelected: false
    property string selectedDeviceId: ""
    // The most it may take.
    property real room: Infinity
    signal picked(int index, string deviceId)
    signal allClicked()
    // The chip for the rest was pressed: a menu with `entries` (ContextMenu's)
    // under `source`, whose pick comes back through pick().
    signal moreRequested(Item source, var entries, bool fromKeyboard)

    readonly property int gap: 7
    // A chip's width once not all of them fit, and the least the selected one is worth showing at.
    readonly property int longest: 180
    readonly property int shortest: 72

    // Every chip in order, All (at -1) first: how wide it wants to be, and
    // whether it's selected. In the rows' order, which the Repeater's own
    // follows a moment later when a row moves.
    readonly property var entries: {
        const list = []
        for (let i = 0; i < chips.count; i++) {
            const chip = chips.itemAt(i)
            if (chip)
                list.push({ at: chip.index, width: Math.ceil(chip.implicitWidth), selected: chip.selected })
        }
        list.sort((a, b) => a.at - b.at)
        if (showAllOption)
            list.unshift({ at: -1, width: Math.ceil(allChip.implicitWidth), selected: allSelected })
        return list
    }
    // All of them with their whole names.
    readonly property real naturalWidth: total(entries.map(entry => entry.width))
    // The chip for the rest alone.
    readonly property real leastWidth: Math.min(naturalWidth, moreWidth)
    readonly property real moreWidth: Math.ceil(moreProbe.implicitWidth) + 2
    readonly property var folded: fold(entries, room)

    function total(widths) {
        return widths.reduce((sum, width) => sum + width, 0) + gap * Math.max(0, widths.length - 1)
    }
    // Which chips show in `most` px, as their widths by place, how many don't,
    // and what it all takes.
    function fold(list, most) {
        const shown = {}
        const natural = naturalWidth <= most
        const widths = list.map(entry => natural ? entry.width : Math.min(entry.width, longest))
        if (total(widths) <= most) {
            list.forEach((entry, i) => { shown[entry.at] = widths[i] })
            return { shown: shown, hidden: 0, width: total(widths) }
        }
        let used = moreWidth
        let count = 0
        const selected = list.findIndex(entry => entry.selected)
        if (selected >= 0) {
            const width = Math.min(widths[selected], Math.floor(most - used - gap))
            if (width < Math.min(widths[selected], shortest))
                return { shown: shown, hidden: list.length, width: used }
            shown[list[selected].at] = width
            used += width + gap
            count++
        }
        for (let i = 0; i < list.length; i++) {
            if (i === selected)
                continue
            if (used + gap + widths[i] > most)
                break
            shown[list[i].at] = widths[i]
            used += widths[i] + gap
            count++
        }
        return { shown: shown, hidden: list.length - count, width: used }
    }

    // The menu for the ones that don't show. All's key is "".
    function foldedEntries() {
        const list = []
        const add = (key, chip) => {
            const entry = { key: key, label: chip.text, icon: chip.iconPath }
            if (chip.selected)
                entry.checked = true
            list.push(entry)
        }
        for (const entry of entries) {
            if (folded.shown[entry.at] !== undefined)
                continue
            if (entry.at < 0) {
                add("", allChip)
                continue
            }
            for (let i = 0; i < chips.count; i++) {
                const chip = chips.itemAt(i)
                if (chip && chip.index === entry.at)
                    add(chip.deviceId, chip)
            }
        }
        return list
    }
    // What was picked in that menu.
    function pick(key) {
        if (key === "") {
            bar.allClicked()
            return
        }
        // It may have been unpaired while the menu was open.
        const row = DeviceList.rowOf(key)
        if (row >= 0)
            bar.picked(row, key)
    }

    visible: DeviceList.count > 1
    implicitWidth: folded.width
    implicitHeight: 28

    // The title bar drags the window everywhere else.
    CaptionHole { target: bar }

    // The chips' own fills, under the marker.
    Item { id: under }
    Marker {
        id: mark
        objectName: "deviceBarMarker"
        readonly property Item chosen: {
            if (bar.showAllOption && bar.allSelected)
                return allChip.visible ? allChip : null
            for (let i = 0; i < chips.count; i++) {
                const chip = chips.itemAt(i)
                if (chip && chip.visible && (bar.showAllOption ? chip.deviceId === bar.selectedDeviceId : chip.index === bar.current))
                    return chip
            }
            return null
        }
        at: chosen ? { key: chosen === allChip ? "" : chosen.deviceId, x: chosen.x, y: chosen.y,
                       width: chosen.width, height: chosen.height } : null
        radius: allChip.radius
        color: allChip.selectedFill
        border.width: Theme.glass ? 0 : 1
        border.color: allChip.selectedEdge
    }
    Row {
        height: parent.height
        spacing: bar.gap

        Chip {
            id: allChip
            objectName: "deviceBarAllChip"
            visible: bar.showAllOption && bar.folded.shown[-1] !== undefined
            width: bar.folded.shown[-1] !== undefined ? bar.folded.shown[-1] : implicitWidth
            compact: true
            interactive: true
            text: bar.allLabel
            plates: under
            selected: bar.allSelected
            onClicked: bar.allClicked()
        }

        Repeater {
            id: chips
            model: DeviceList.count > 1 ? DeviceList : null
            delegate: Chip {
                required property int index
                required property string deviceId
                required property string name
                required property string kind
                readonly property var given: bar.folded.shown[index]
                objectName: "deviceBarChip_" + index
                visible: given !== undefined
                width: given !== undefined ? given : implicitWidth
                compact: true
                interactive: true
                text: name
                iconPath: kind === "tablet" || kind === "phone" ? Icons.phone : Icons.laptop
                verbatim: true
                plates: under
                selected: bar.showAllOption
                    ? (!bar.allSelected && deviceId === bar.selectedDeviceId)
                    : index === bar.current
                onClicked: bar.picked(index, deviceId)
            }
        }

        Chip {
            id: moreChip
            objectName: "deviceBarMoreChip"
            visible: bar.folded.hidden > 0
            width: bar.moreWidth
            compact: true
            interactive: true
            text: "+" + bar.folded.hidden
            verbatim: true
            Accessible.name: qsTranslate("RailDevice", "More devices")
            Accessible.description: text
            // Under the bar, from the chip's leading edge.
            onClicked: bar.moreRequested(moreChip, bar.foldedEntries(), Theme.focusVisible(moreChip))
        }
    }

    // As wide as the chip for the rest gets, whichever number it shows.
    Chip {
        id: moreProbe
        visible: false
        compact: true
        verbatim: true
        text: "+" + "8".repeat(String(bar.entries.length).length)
    }
}
