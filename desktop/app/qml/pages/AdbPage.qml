// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// adb commands on the selected phone (#1733): one command at a time, as typed
// after `adb`, with what it prints as it comes. NectarLink adds the phone
// itself, once the phone has shown adb that it's this one. There only while
// adb commands are on in Settings › Connection; leaving the page stops what
// it started. The command, the output and the saved commands read left to
// right in every language.
Item {
    id: page
    property bool active: false
    property string deviceId
    property string deviceName
    signal showMeRequested(string targetId)

    visible: active

    // On screen, or minimized: closing the window to the tray leaves the page.
    readonly property bool open: active && Window.window !== null && Window.window.visible
    property bool ready: false
    onOpenChanged: if (ready) follow()
    onDeviceIdChanged: if (ready) follow()
    Component.onCompleted: { ready = true; if (open) follow() }
    Component.onDestruction: AdbCommands.leave()
    function follow() {
        problem = ""
        naming = false
        if (!open) {
            AdbCommands.leave()
            return
        }
        AdbCommands.watch(deviceId)
        output.text = AdbCommands.wholeOutput(deviceId)
        cut = view.cut === true
        toEnd()
        command.forceActiveFocus()
    }

    readonly property var view: {
        try { return JSON.parse(AdbCommands.state || "{}") } catch (e) { return ({}) }
    }
    // Paired, and a phone adb can reach.
    readonly property bool known: deviceId.length > 0 && view.phone === deviceId
    readonly property var status: known && view.status ? view.status : ({ kind: "looking", text: "", action: "" })
    readonly property bool running: known && view.running === true
    readonly property var ended: known && view.ended ? view.ended : ({ kind: "" })
    readonly property var saved: {
        try { return JSON.parse(AdbCommands.saved || "[]") } catch (e) { return [] }
    }
    readonly property var history: {
        try { return JSON.parse(AdbCommands.history || "[]") } catch (e) { return [] }
    }
    // Why the last command typed wasn't run, or saved.
    property string problem: ""
    // The name of a command being saved is asked for.
    property bool naming: false

    // How it stands, in a line under the command.
    readonly property string progress: {
        if (running)
            return view.started ? qsTr("Running…") : qsTr("Asking the phone if it's %1…").arg(deviceName)
        switch (ended.kind) {
        case "exit": return ended.code >= 0 ? qsTr("Ended with exit code %1").arg(Format.digits(ended.code)) : qsTr("Ended without an exit code")
        case "stopped": return qsTr("Stopped")
        case "failed": return ended.text
        default: return ""
        }
    }
    onProgressChanged: {
        if (open && progress.length > 0 && typeof progressText.Accessible.announce === "function")
            progressText.Accessible.announce(progress)
    }
    readonly property bool wentWrong: !running && (ended.kind === "failed" || (ended.kind === "exit" && ended.code !== 0))

    function run(line) {
        if (running)
            return
        naming = false
        problem = AdbCommands.run(deviceId, line)
    }

    // ---- The up and down arrows bring back what was run before ----
    property int recalled: -1
    property string draft: ""
    function recall(step) {
        if (history.length === 0)
            return
        if (recalled < 0) {
            if (step > 0)
                return
            draft = command.text
            recalled = history.length
        }
        recalled = Math.max(0, recalled + step)
        const back = recalled >= history.length
        command.text = back ? draft : history[recalled]
        if (back)
            recalled = -1
        command.cursorPosition = command.length
    }

    // ---- The output, read a few times a second while something runs ----
    // And whenever anything changes: a command can start and end before this hears of it.
    onViewChanged: if (ready && open) readOutput()
    Timer {
        id: reader
        objectName: "adbReader"
        interval: 200
        repeat: true
        running: page.open && page.running
        onTriggered: page.readOutput()
    }
    // The end stays in sight, whatever changes the text's height or the view's, until
    // someone scrolls up; scrolling back down to it takes that up again.
    property bool follows: true
    function toEnd() {
        follows = true
        scroller.contentY = Math.max(0, scroller.contentHeight - scroller.height)
    }
    // The output's beginning is gone.
    property bool cut: false
    function readOutput() {
        const json = AdbCommands.outputUpdate(deviceId)
        if (json.length === 0) {
            reader.interval = 200
            return
        }
        const update = JSON.parse(json)
        cut = update.cut === true
        if (update.drop >= output.length) {
            // Another command, or nothing left of what was being read.
            output.text = update.add
            toEnd()
        } else {
            if (update.drop > 0) {
                // What's being read stays where it is.
                const followed = follows
                const before = scroller.contentHeight
                output.remove(0, update.drop)
                if (!followed)
                    scroller.contentY = Math.max(0, scroller.contentY - (before - scroller.contentHeight))
            }
            output.insert(output.length, update.add)
        }
        // A flood is laid out once a second, so the window keeps up.
        reader.interval = update.add.length > 32768 ? 1000 : 200
    }

    EmptyState {
        objectName: "adbEmpty"
        visible: !page.known
        iconPath: Icons.terminal
        title: qsTr("adb commands")
        body: page.deviceId.length === 0 ? qsTr("Pair your phone to run adb commands on it from here.")
            : qsTr("adb commands are for Android phones. Choose one at the top.")
    }

    Item {
        id: content
        visible: page.known
        anchors.fill: parent
        anchors.margins: Theme.contentPadding
        readonly property bool wide: width >= 820
        readonly property bool narrow: width < 560

        // ---- Whether adb reaches the phone ----
        Item {
            id: statusRow
            anchors.left: parent.left
            anchors.right: parent.right
            height: Math.max(32, statusText.implicitHeight)
            Icon {
                id: statusIcon
                anchors.left: parent.left
                anchors.verticalCenter: parent.verticalCenter
                size: Theme.iconMd
                name: page.status.kind === "todo" ? Icons.info : Icons.phone
                color: Theme.surfaceContentVariant
            }
            Txt {
                id: statusText
                objectName: "adbStatus"
                anchors.left: statusIcon.right
                anchors.leftMargin: 10
                anchors.right: statusAction.visible ? statusAction.left : parent.right
                anchors.rightMargin: statusAction.visible ? 12 : 0
                anchors.verticalCenter: parent.verticalCenter
                role: "bodySmall"
                muted: page.status.kind !== "todo"
                wrapMode: Text.WordWrap
                elide: Text.ElideNone
                text: page.status.text
            }
            Button {
                id: statusAction
                objectName: "adbStatusAction"
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                visible: page.status.action.length > 0
                variant: "tonal"
                size: "sm"
                text: qsTr("Open Settings")
                onClicked: page.showMeRequested(page.status.action === "install" ? "settings:install_phone" : "settings:connection")
            }
        }

        // ---- The command ----
        Card {
            id: commandCard
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: statusRow.bottom
            anchors.topMargin: 12
            Column {
                width: parent.width
                spacing: 10

                Item {
                    width: parent.width
                    height: content.narrow ? box.height + 8 + buttons.height : box.height

                    Rectangle {
                        id: box
                        anchors.left: parent.left
                        width: content.narrow ? parent.width : parent.width - buttons.width - 8
                        height: 40
                        radius: Theme.radiusMd
                        color: Theme.surfaceContainerHighest
                        border.width: command.activeFocus ? 2 : 1
                        border.color: command.activeFocus ? Theme.primary : Theme.outlineVariant

                        // As it's typed, in a mirrored window too.
                        Item {
                            anchors.fill: parent
                            LayoutMirroring.enabled: false
                            LayoutMirroring.childrenInherit: true
                            Txt {
                                id: prefix
                                anchors.left: parent.left
                                anchors.leftMargin: 12
                                anchors.verticalCenter: parent.verticalCenter
                                role: "code"
                                size: 13
                                muted: true
                                text: "adb"
                                Accessible.ignored: true
                            }
                            Field {
                                id: command
                                objectName: "adbCommand"
                                anchors.left: prefix.right
                                anchors.leftMargin: 8
                                anchors.right: parent.right
                                anchors.rightMargin: 12
                                anchors.verticalCenter: parent.verticalCenter
                                horizontalAlignment: TextInput.AlignLeft
                                font.family: Theme.fontMono
                                font.pixelSize: Theme.textPx(13)
                                maximumLength: 8000
                                hint: "shell getprop ro.product.model"
                                Accessible.name: qsTr("Command, as typed after adb")
                                onAccepted: page.run(text)
                                onTextEdited: { page.recalled = -1; page.problem = "" }
                                Keys.onUpPressed: page.recall(-1)
                                Keys.onDownPressed: page.recall(1)
                            }
                        }
                    }
                    Row {
                        id: buttons
                        anchors.right: parent.right
                        y: content.narrow ? box.height + 8 : Math.round((box.height - height) / 2)
                        spacing: 8
                        Button {
                            objectName: "adbSave"
                            anchors.verticalCenter: parent.verticalCenter
                            variant: "text"
                            enabled: command.text.trim().length > 0
                            text: qsTr("Save…")
                            onClicked: {
                                page.naming = true
                                nameField.text = ""
                                nameField.forceActiveFocus()
                            }
                        }
                        // One button in one place, so what stops a command is where it was started.
                        Button {
                            objectName: "adbRun"
                            anchors.verticalCenter: parent.verticalCenter
                            variant: page.running ? "tonal" : "fill"
                            iconPath: page.running ? Icons.stopSquare : Icons.play
                            iconFilled: true
                            enabled: page.running || command.text.trim().length > 0
                            text: page.running ? qsTr("Stop") : qsTr("Run")
                            onClicked: {
                                if (page.running)
                                    AdbCommands.stop(page.deviceId)
                                else
                                    page.run(command.text)
                            }
                        }
                    }
                }

                // The name to save it under.
                Row {
                    objectName: "adbNaming"
                    visible: page.naming
                    width: parent.width
                    spacing: 8
                    Rectangle {
                        width: Math.max(80, Math.min(320, parent.width - nameSave.width - nameCancel.width - 16))
                        height: 36
                        radius: Theme.radiusMd
                        color: Theme.surfaceContainerHighest
                        border.width: nameField.activeFocus ? 2 : 1
                        border.color: nameField.activeFocus ? Theme.primary : Theme.outlineVariant
                        Field {
                            id: nameField
                            objectName: "adbName"
                            anchors.fill: parent
                            anchors.margins: 9
                            maximumLength: 60
                            hint: qsTr("Name")
                            onAccepted: page.keep()
                            Keys.onEscapePressed: page.naming = false
                        }
                    }
                    Button {
                        id: nameSave
                        objectName: "adbNameSave"
                        anchors.verticalCenter: parent.verticalCenter
                        variant: "tonal"
                        size: "sm"
                        text: qsTr("Save")
                        onClicked: page.keep()
                    }
                    Button {
                        id: nameCancel
                        anchors.verticalCenter: parent.verticalCenter
                        variant: "text"
                        size: "sm"
                        text: qsTr("Cancel")
                        onClicked: page.naming = false
                    }
                }

                Txt {
                    objectName: "adbProblem"
                    visible: text.length > 0
                    width: parent.width
                    role: "bodySmall"
                    color: Theme.error
                    wrapMode: Text.WordWrap
                    elide: Text.ElideNone
                    text: page.problem
                }
                Txt {
                    objectName: "adbFolder"
                    visible: page.problem.length === 0 && /^\s*(adb\s+)?(pull|bugreport)\b/.test(command.text)
                    width: parent.width
                    role: "bodySmall"
                    muted: true
                    wrapMode: Text.WordWrap
                    elide: Text.ElideNone
                    text: qsTr("Without a place on this PC, files go to %1.").arg(AdbCommands.folder())
                }
            }
        }

        // ---- What it printed ----
        Item {
            id: body
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: commandCard.bottom
            anchors.topMargin: Theme.gutter
            anchors.bottom: parent.bottom
            readonly property bool hasSaved: page.saved.length > 0

            Card {
                id: outputCard
                anchors.left: parent.left
                anchors.top: parent.top
                width: body.hasSaved && content.wide ? parent.width - savedCard.width - Theme.gutter : parent.width
                height: body.hasSaved && !content.wide ? parent.height - savedCard.height - Theme.gutter : parent.height
                padding: 12

                Txt {
                    id: progressText
                    objectName: "adbProgress"
                    anchors.left: parent.left
                    anchors.leftMargin: 4
                    anchors.right: tools.left
                    anchors.rightMargin: 12
                    y: Math.max(0, Math.round((tools.height - height) / 2))
                    role: "bodySmall"
                    color: page.wentWrong ? Theme.error : Theme.surfaceContentVariant
                    wrapMode: Text.WordWrap
                    elide: Text.ElideNone
                    text: page.progress.length > 0 ? page.progress : qsTr("What a command prints shows here.")
                }
                Row {
                    id: tools
                    anchors.right: parent.right
                    spacing: 4
                    IconButton {
                        objectName: "adbCopy"
                        iconPath: Icons.copy
                        label: qsTr("Copy output")
                        enabled: output.length > 0
                        onClicked: AdbCommands.copyOutput(page.deviceId)
                    }
                    IconButton {
                        objectName: "adbClear"
                        iconPath: Icons.trash
                        label: qsTr("Clear")
                        enabled: output.length > 0 || (!page.running && page.ended.kind !== "" && page.ended.kind !== undefined)
                        onClicked: {
                            AdbCommands.clearOutput(page.deviceId)
                            page.readOutput()
                        }
                    }
                }
                Txt {
                    id: cutNote
                    objectName: "adbCut"
                    visible: page.cut && output.length > 0
                    anchors.left: parent.left
                    anchors.leftMargin: 4
                    anchors.right: parent.right
                    anchors.top: outputTop.bottom
                    role: "caption"
                    muted: true
                    wrapMode: Text.WordWrap
                    elide: Text.ElideNone
                    text: qsTr("Only the end is kept: the last 2,000 lines, 256 KB at most.")
                }
                Item {
                    id: outputTop
                    width: parent.width
                    height: Math.max(tools.height, progressText.height) + 8
                }
                Item {
                    id: outputArea
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.top: cutNote.visible ? cutNote.bottom : outputTop.bottom
                    anchors.topMargin: cutNote.visible ? 8 : 0
                    anchors.bottom: parent.bottom
                    LayoutMirroring.enabled: false
                    LayoutMirroring.childrenInherit: true

                    Flickable {
                        id: scroller
                        objectName: "adbOutputView"
                        anchors.fill: parent
                        clip: true
                        contentWidth: width
                        contentHeight: output.implicitHeight
                        boundsBehavior: Flickable.StopAtBounds
                        onContentYChanged: page.follows = contentY >= contentHeight - height - 8
                        onContentHeightChanged: if (page.follows) page.toEnd()
                        onHeightChanged: if (page.follows) page.toEnd()
                        // The cursor, moved with the keyboard, stays in sight.
                        function show(area) {
                            if (area.y < contentY)
                                contentY = area.y
                            else if (area.y + area.height > contentY + height)
                                contentY = area.y + area.height - height
                        }
                        TextEdit {
                            id: output
                            objectName: "adbOutput"
                            width: scroller.width - 14
                            leftPadding: 4
                            activeFocusOnTab: true
                            readOnly: true
                            selectByMouse: true
                            selectByKeyboard: true
                            textFormat: TextEdit.PlainText
                            wrapMode: TextEdit.Wrap
                            horizontalAlignment: TextEdit.AlignLeft
                            color: Theme.surfaceContent
                            selectionColor: Theme.primaryContainer
                            selectedTextColor: Theme.primaryContainerContent
                            font.family: Theme.fontMono
                            font.pixelSize: Theme.textPx(12)
                            renderType: Theme.textRenderType
                            Accessible.name: qsTr("Output")
                            onCursorRectangleChanged: if (activeFocus) scroller.show(cursorRectangle)
                        }
                    }
                    ScrollRail { flick: scroller }
                    FocusRing { target: output }
                }
            }

            // ---- Saved commands ----
            Card {
                id: savedCard
                objectName: "adbSavedCard"
                visible: body.hasSaved
                anchors.right: parent.right
                // Not by anchors: with one swapped for the other it has both for a moment,
                // which stretches it and leaves it that way.
                y: content.wide ? 0 : parent.height - height
                width: content.wide ? 280 : parent.width
                height: Math.min(savedList.implicitHeight + savedTitle.height + 8 + padding * 2,
                    content.wide ? parent.height : Math.round(parent.height * 0.42))
                padding: 12

                Txt {
                    id: savedTitle
                    anchors.left: parent.left
                    anchors.leftMargin: 4
                    role: "label"
                    muted: true
                    text: qsTr("Saved commands")
                    Accessible.role: Accessible.Heading
                }
                Flickable {
                    id: savedScroller
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.top: savedTitle.bottom
                    anchors.topMargin: 8
                    anchors.bottom: parent.bottom
                    clip: true
                    contentWidth: width
                    contentHeight: savedList.implicitHeight
                    boundsBehavior: Flickable.StopAtBounds
                    Column {
                        id: savedList
                        width: parent.width
                        spacing: 4
                        Repeater {
                            model: page.saved
                            delegate: Item {
                                id: savedRow
                                required property var modelData
                                width: savedList.width
                                height: Math.max(44, texts.height + 8)
                                Column {
                                    id: texts
                                    anchors.left: parent.left
                                    anchors.leftMargin: 4
                                    anchors.right: savedButtons.left
                                    anchors.rightMargin: 8
                                    anchors.verticalCenter: parent.verticalCenter
                                    spacing: 1
                                    Txt {
                                        width: parent.width
                                        role: "body"
                                        size: 13
                                        verbatim: true
                                        text: savedRow.modelData.name
                                    }
                                    Txt {
                                        width: parent.width
                                        visible: savedRow.modelData.command !== savedRow.modelData.name
                                        role: "code"
                                        size: 11
                                        muted: true
                                        text: savedRow.modelData.command
                                    }
                                }
                                Row {
                                    id: savedButtons
                                    anchors.right: parent.right
                                    anchors.verticalCenter: parent.verticalCenter
                                    IconButton {
                                        objectName: "adbSavedRun:" + savedRow.modelData.id
                                        iconPath: Icons.play
                                        iconFilled: true
                                        enabled: !page.running
                                        label: qsTr("Run %1").arg(savedRow.modelData.name)
                                        onClicked: page.run(savedRow.modelData.command)
                                    }
                                    IconButton {
                                        objectName: "adbSavedRemove:" + savedRow.modelData.id
                                        iconPath: Icons.close
                                        label: qsTr("Remove %1").arg(savedRow.modelData.name)
                                        onClicked: AdbCommands.remove(savedRow.modelData.id)
                                    }
                                }
                            }
                        }
                    }
                }
                ScrollRail { flick: savedScroller }
            }
        }
    }

    // Saves the command typed, under the name typed.
    function keep() {
        problem = AdbCommands.save(nameField.text, command.text)
        if (problem.length > 0)
            return
        naming = false
        command.forceActiveFocus()
    }
}
