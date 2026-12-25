// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The whole text of a clip its row on the Shelf cuts short, opened under it
// (#1695). Up to ten lines show at once and more scroll inside. The text is laid
// out a part at a time, as it comes into sight, so a clip of a megabyte opens
// as fast as a short one.
Item {
    id: clipText
    property string text: ""
    // The most room the Shelf has for it.
    property real room: Infinity
    // How far down it opens: where it was before its row was made again.
    property real startAt: 0
    signal scrolled(real y)
    // A tap on the text, with where in the window, and a second one after it.
    signal tapped(point at)
    signal doubleTapped()
    // The mouse takes the clip along. Only while nothing scrolls, as a drag scrolls then.
    signal dragStarted()

    readonly property real line: measure.lineHeight
    readonly property var parts: split(text)
    readonly property real fullHeight: {
        // Text of more than one part is longer than ten lines at any width.
        const whole = parts.length > 1 ? Infinity : measure.implicitHeight
        const most = Math.max(line * 3, room)
        if (whole <= Math.min(line * 10, most) + 0.5)
            return Math.ceil(whole)
        // Half a line more than ten, which shows that it goes on.
        return Math.round(Math.min(line * 10.5, most))
    }
    readonly property bool scrolls: list.contentHeight > height + 0.5
    property bool ready: false

    height: fullHeight

    // Parts of whole lines, at most `most` characters or 60 lines each. One line
    // longer than that is cut, at a space where there is one.
    function split(text) {
        const most = 4000
        let end = text.length
        while (end > 0 && /\s/.test(text[end - 1]))
            end--
        const lines = text.slice(0, end).split(/\r\n|[\n\r\u2028\u2029]/)
        const out = []
        let part = []
        let size = 0
        const close = () => {
            if (part.length > 0)
                out.push(part.join("\n"))
            part = []
            size = 0
        }
        for (let rest of lines) {
            while (rest.length > most) {
                close()
                const space = rest.lastIndexOf(" ", most - 1)
                let at = space > most / 2 ? space + 1 : most
                // Never through the middle of an emoji.
                const code = rest.charCodeAt(at - 1)
                if (code >= 0xd800 && code <= 0xdbff)
                    at--
                out.push(rest.slice(0, at))
                rest = rest.slice(at)
            }
            if (part.length >= 60 || size + rest.length > most)
                close()
            part.push(rest)
            size += rest.length + 1
        }
        close()
        return out
    }

    function scrollTo(y) {
        const top = list.originY
        list.contentY = Math.max(top, Math.min(top + Math.max(0, list.contentHeight - list.height), y))
    }

    // Moves the text for a key; false when it's no key for that, or all of it shows.
    function scrollKey(key) {
        if (!scrolls)
            return false
        switch (key) {
        case Qt.Key_Up: scrollTo(list.contentY - line * 2); return true
        case Qt.Key_Down: scrollTo(list.contentY + line * 2); return true
        case Qt.Key_PageUp: scrollTo(list.contentY - (list.height - line)); return true
        case Qt.Key_PageDown: scrollTo(list.contentY + (list.height - line)); return true
        case Qt.Key_Home: list.positionViewAtBeginning(); return true
        case Qt.Key_End: list.positionViewAtEnd(); return true
        }
        return false
    }

    Component.onCompleted: {
        if (startAt > 0) {
            list.forceLayout()
            scrollTo(list.originY + startAt)
        }
        ready = true
    }

    // One part's height, known before the list lays anything out.
    Txt {
        id: measure
        visible: false
        width: clipText.width
        role: "bodySmall"
        wrapMode: Text.Wrap
        elide: Text.ElideNone
        text: clipText.parts.length === 1 ? clipText.parts[0] : ""
    }

    ListView {
        id: list
        objectName: "shelfClipLines"
        anchors.fill: parent
        clip: true
        interactive: clipText.scrolls
        boundsBehavior: Flickable.StopAtBounds
        cacheBuffer: 200
        model: clipText.parts
        delegate: Txt {
            required property string modelData
            width: list.width
            role: "bodySmall"
            wrapMode: Text.Wrap
            elide: Text.ElideNone
            text: modelData
        }
        onContentYChanged: if (clipText.ready) clipText.scrolled(contentY - originY)
        ScrollRail { flick: list; parent: list }
    }

    // Over the text, which would take the press for itself, and beside its scrollbar.
    Item {
        anchors.fill: parent
        anchors.rightMargin: clipText.scrolls ? 18 : 0
        TapHandler {
            onTapped: (point) => { if (tapCount === 1) clipText.tapped(point.scenePosition) }
            onDoubleTapped: clipText.doubleTapped()
        }
        DragHandler {
            target: null
            enabled: !clipText.scrolls
            grabPermissions: PointerHandler.CanTakeOverFromItems
            onActiveChanged: if (active) clipText.dragStarted()
        }
        HoverHandler { cursorShape: Theme.controlCursor }
    }
}
