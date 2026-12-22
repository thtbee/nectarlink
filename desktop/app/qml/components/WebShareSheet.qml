// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Dialogs
import app.nectarlink

// Share by QR code (#1229): a phone or computer on the same network, with
// no NectarLink on it, scans the code and opens a page this PC serves. It
// can download the files picked here and send files back. A folder goes as
// one ZIP file, and text shows on the page to copy (#1351). Nothing leaves
// the local network. Sharing runs while this sheet is open; Stop sharing
// (or closing the sheet once the link has ended) ends it.
Sheet {
    id: sheet
    objectName: "webShareSheet"
    cardWidth: 560

    readonly property var share: {
        try { return JSON.parse(WebShare.state) } catch (e) { return ({ state: "idle" }) }
    }
    readonly property string phase: share.state || "idle"
    readonly property bool live: phase === "live"
    readonly property bool shown: phase === "live" || phase === "ended"
    readonly property var files: share.files || []
    readonly property var activity: share.activity || []
    readonly property var urls: share.urls || []
    // What the last files and folders picked left out, and why.
    readonly property var rejected: share.rejected || []
    // As much text as one share takes, in UTF-8 bytes (the page's limit).
    readonly property int maxTextBytes: 64 * 1024
    // The text box is full: what's typed or pasted past it doesn't go in.
    property bool textFull: false
    // Whether a browser may send files back; asked before the link is made,
    // and off until someone turns it on (each time the sheet opens).
    property bool receive: false
    property real now: Date.now()
    // Text being written to share: before a link (it starts one) or while
    // one runs (it's added).
    property bool writing: false

    // The transfers as rows that stay while their progress moves, so a click
    // on one isn't lost.
    SyncModel { id: transfers }
    onActivityChanged: transfers.sync(activity)
    Component.onCompleted: transfers.sync(activity)

    // While the link works, only Stop sharing ends it: a stray click
    // outside shouldn't cut off someone's download.
    dismissable: !live && phase !== "starting"
    onOpenedChanged: {
        if (opened) {
            receive = false
            writing = false
            textBox.text = ""
            textFull = false
        } else {
            WebShare.stop()
        }
    }

    function bytesText(bytes) {
        if (bytes < 1024) return qsTr("%1 B").arg(Math.round(bytes))
        if (bytes < 1024 * 1024) return qsTr("%1 KB").arg(Math.max(1, Math.round(bytes / 1024)))
        if (bytes < 1024 * 1024 * 1024) return qsTr("%1 MB").arg((bytes / (1024 * 1024)).toFixed(1))
        return qsTr("%1 GB").arg((bytes / (1024 * 1024 * 1024)).toFixed(1))
    }
    function timeLeftText() {
        const left = (share.expiresAt || 0) - now
        if (left < 60000)
            return qsTr("Ends in less than a minute")
        return qsTr("Ends in %n min", "", Math.ceil(left / 60000))
    }
    function activityText(item) {
        if (item.state === "running")
            return qsTr("%1 of %2").arg(bytesText(item.done)).arg(bytesText(item.total))
        if (item.state === "failed")
            return qsTr("Didn't finish")
        return item.way === "in" ? qsTr("Received") : qsTr("Downloaded")
    }
    function urlsOf(dialog) {
        return dialog.selectedFiles.map(url => url.toString())
    }
    // What a shared item's row says under its name.
    function itemText(item) {
        if (item.kind === "text")
            return qsTr("Text")
        if (item.kind === "folder")
            return qsTr("%1 · %2").arg(qsTr("%n files", "", item.count || 0)).arg(bytesText(item.size))
        return bytesText(item.size)
    }
    function rejectedText(item) {
        return item.why === "tooMany"
            ? qsTr("%1 isn't shared: it holds more than %2 files and folders.").arg(item.name).arg(Qt.locale().toString(100000, "f", 0))
            : qsTr("%1 isn't shared: it can't be read.").arg(item.name)
    }
    // How many bytes `text` takes in UTF-8, as the page counts it.
    function utf8Bytes(text) {
        let bytes = 0
        for (let i = 0; i < text.length; i++) {
            const c = text.charCodeAt(i)
            if (c < 0x80) bytes += 1
            else if (c < 0x800) bytes += 2
            else if (c >= 0xD800 && c <= 0xDBFF && i + 1 < text.length) { bytes += 4; i++ }
            else bytes += 3
        }
        return bytes
    }
    // Where `text` passes `max` UTF-8 bytes, between characters.
    function utf8Cut(text, max) {
        let bytes = 0
        for (let i = 0; i < text.length; i++) {
            const c = text.charCodeAt(i)
            const pair = c >= 0xD800 && c <= 0xDBFF && i + 1 < text.length
            const size = c < 0x80 ? 1 : c < 0x800 ? 2 : pair ? 4 : 3
            if (bytes + size > max) return i
            bytes += size
            if (pair) i++
        }
        return text.length
    }
    function itemIcon(kind) {
        return kind === "folder" ? Icons.folder : kind === "text" ? Icons.text : Icons.file
    }
    function startWriting() {
        writing = true
        Qt.callLater(() => textBox.forceActiveFocus())
    }
    function shareText() {
        const text = textBox.text
        if (text.trim().length === 0)
            return
        if (live)
            WebShare.addText(text)
        else
            WebShare.start([], [text], receive)
        textBox.text = ""
        writing = false
    }

    Timer {
        interval: 1000
        repeat: true
        running: sheet.opened && sheet.live
        triggeredOnStart: true
        onTriggered: sheet.now = Date.now()
    }

    FileDialog {
        id: startPicker
        title: qsTr("Choose files to share")
        fileMode: FileDialog.OpenFiles
        onAccepted: WebShare.start(sheet.urlsOf(startPicker), [], sheet.receive)
    }
    FileDialog {
        id: addPicker
        title: qsTr("Add files to share")
        fileMode: FileDialog.OpenFiles
        onAccepted: WebShare.addFiles(sheet.urlsOf(addPicker))
    }
    FolderDialog {
        id: startFolderPicker
        title: qsTr("Choose a folder to share")
        onAccepted: WebShare.start([selectedFolder.toString()], [], sheet.receive)
    }
    FolderDialog {
        id: addFolderPicker
        title: qsTr("Add a folder to share")
        onAccepted: WebShare.addFiles([selectedFolder.toString()])
    }

    Column {
        width: parent.width
        spacing: 16

        Txt {
            width: parent.width
            role: "headline"
            wrapMode: Text.Wrap
            text: qsTr("Share by QR code")
        }

        // ---- Before a link: what it does, and the files to share ----
        Column {
            objectName: "webShareIntro"
            width: parent.width
            spacing: 16
            visible: !sheet.shown

            Txt {
                width: parent.width
                role: "body"
                muted: true
                wrapMode: Text.Wrap
                text: qsTr("A phone or computer on the same network scans the code and opens a page in its browser, with no app needed. It can download the files and folders you pick, copy text you write, and send files back to this PC.")
            }
            Item {
                width: parent.width
                height: Math.max(receiveWords.height, receiveToggle.height)
                Txt {
                    id: receiveWords
                    anchors.left: parent.left
                    anchors.right: receiveToggle.left
                    anchors.rightMargin: 12
                    anchors.verticalCenter: parent.verticalCenter
                    wrapMode: Text.Wrap
                    text: qsTr("Let them send files to this PC")
                }
                Toggle {
                    id: receiveToggle
                    objectName: "webShareReceive"
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    label: receiveWords.text
                    checked: sheet.receive
                    onToggled: (on) => sheet.receive = on
                }
            }
            Txt {
                objectName: "webShareProblem"
                width: parent.width
                role: "bodySmall"
                wrapMode: Text.Wrap
                color: Theme.error
                visible: sheet.phase === "failed"
                text: sheet.share.problem === "noNetwork"
                      ? qsTr("This PC isn't on a network another device could reach. Connect it to Wi-Fi or a network cable, then try again.")
                      : qsTr("Couldn't start sharing. Try again.")
            }
            // From the right: what to share first, then the rest; it
            // folds onto a second line when the words are long.
            Flow {
                width: parent.width
                spacing: 8
                layoutDirection: Qt.RightToLeft
                visible: !sheet.writing
                Button {
                    objectName: "webShareChoose"
                    enabled: sheet.phase !== "starting"
                    text: qsTr("Choose files")
                    onClicked: startPicker.open()
                }
                Button {
                    objectName: "webShareChooseFolder"
                    variant: "tonal"
                    enabled: sheet.phase !== "starting"
                    iconPath: Icons.folder
                    text: qsTr("Folder")
                    onClicked: startFolderPicker.open()
                }
                Button {
                    objectName: "webShareWriteText"
                    variant: "tonal"
                    enabled: sheet.phase !== "starting"
                    iconPath: Icons.text
                    text: qsTr("Text")
                    onClicked: sheet.startWriting()
                }
                Button {
                    objectName: "webShareReceiveOnly"
                    variant: "tonal"
                    visible: sheet.receive
                    enabled: sheet.phase !== "starting"
                    text: qsTr("Only receive")
                    onClicked: WebShare.start([], [], true)
                }
                Button {
                    variant: "text"
                    text: qsTr("Cancel")
                    onClicked: sheet.close()
                }
                Spinner {
                    visible: sheet.phase === "starting"
                }
            }
        }

        // ---- Text to share: the page shows it with a Copy button ----
        Column {
            objectName: "webShareComposer"
            width: parent.width
            spacing: 10
            visible: sheet.writing && (sheet.live || !sheet.shown)

            Rectangle {
                width: parent.width
                height: 120
                radius: Theme.radiusMd
                color: Theme.surfaceContainerHighest
                border.width: textBox.activeFocus ? 2 : 1
                border.color: textBox.activeFocus ? Theme.primary : Theme.outlineVariant
                Flickable {
                    id: textScroll
                    anchors.fill: parent
                    anchors.margins: 10
                    contentWidth: width
                    contentHeight: textBox.contentHeight
                    clip: true
                    boundsBehavior: Flickable.StopAtBounds
                    Txt {
                        width: parent.width
                        text: qsTr("Type or paste the text to share")
                        muted: true
                        wrapMode: Text.WordWrap
                        visible: Theme.hintShown(textBox)
                    }
                    TextEdit {
                        id: textBox
                        objectName: "webShareTextBox"
                        width: textScroll.width
                        color: Theme.surfaceContent
                        font.family: Theme.fontUi
                        font.variableAxes: Theme.fieldAxes
                        font.pixelSize: Theme.textPx(14)
                        renderType: Theme.textRenderType
                        wrapMode: TextEdit.Wrap
                        selectByMouse: true
                        Accessible.name: qsTr("Text to share")
                        // As much as the page takes, in UTF-8 bytes; it says so when full.
                        onTextChanged: {
                            const bytes = sheet.utf8Bytes(text)
                            if (bytes > sheet.maxTextBytes) {
                                remove(sheet.utf8Cut(text, sheet.maxTextBytes), text.length)
                                sheet.textFull = true
                                return
                            }
                            sheet.textFull = bytes > sheet.maxTextBytes - 4
                        }
                        onCursorRectangleChanged: {
                            if (cursorRectangle.y < textScroll.contentY)
                                textScroll.contentY = cursorRectangle.y
                            else if (cursorRectangle.y + cursorRectangle.height > textScroll.contentY + textScroll.height)
                                textScroll.contentY = cursorRectangle.y + cursorRectangle.height - textScroll.height
                        }
                    }
                }
            }
            Txt {
                objectName: "webShareTextFull"
                width: parent.width
                visible: sheet.textFull
                role: "bodySmall"
                muted: true
                wrapMode: Text.Wrap
                text: qsTr("That's as much text as one share takes.")
            }
            Row {
                anchors.right: parent.right
                spacing: 8
                Button {
                    variant: "text"
                    text: qsTr("Back")
                    onClicked: {
                        sheet.writing = false
                        textBox.text = ""
                    }
                }
                Button {
                    objectName: "webShareShareText"
                    enabled: textBox.text.trim().length > 0 && sheet.phase !== "starting"
                    text: sheet.live ? qsTr("Add text") : qsTr("Share text")
                    onClicked: sheet.shareText()
                }
            }
        }

        // ---- The link ----
        Item {
            objectName: "webShareLink"
            width: parent.width
            height: Math.max(code.height, linkColumn.height)
            visible: sheet.shown

            QrCode {
                id: code
                anchors.left: parent.left
                width: 184
                height: 184
                path: sheet.share.qrPath || ""
                modules: sheet.share.qrSize || 21
                opacity: sheet.live ? 1 : 0.25
                Behavior on opacity { NumberAnimation { duration: Theme.fadeNormal } }
                Accessible.role: Accessible.Graphic
                Accessible.name: qsTr("QR code for the link")
            }
            Column {
                id: linkColumn
                anchors.left: code.right
                anchors.leftMargin: 20
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                spacing: 10

                Txt {
                    width: parent.width
                    role: "body"
                    wrapMode: Text.Wrap
                    text: sheet.live
                          ? qsTr("Scan it with a phone's camera, or open this link in a browser on the same network:")
                          : qsTr("This link has ended.")
                }
                Txt {
                    objectName: "webShareUrl"
                    width: parent.width
                    visible: sheet.live
                    role: "code"
                    wrapMode: Text.WrapAnywhere
                    text: sheet.share.url || ""
                }
                Flow {
                    width: parent.width
                    spacing: 8
                    visible: sheet.live
                    Button {
                        objectName: "webShareCopy"
                        variant: "tonal"
                        size: "sm"
                        iconPath: Icons.copy
                        text: qsTr("Copy link")
                        onClicked: AppController.copyText(sheet.share.url)
                    }
                    Button {
                        objectName: "webShareOtherAddress"
                        variant: "text"
                        size: "sm"
                        visible: sheet.urls.length > 1
                        text: qsTr("Try another address")
                        onClicked: WebShare.useAddress(((sheet.share.address || 0) + 1) % sheet.urls.length)
                    }
                }
                Row {
                    spacing: 8
                    visible: sheet.live
                    Txt {
                        objectName: "webShareTimeLeft"
                        anchors.verticalCenter: parent.verticalCenter
                        role: "bodySmall"
                        muted: true
                        text: sheet.timeLeftText()
                    }
                    Button {
                        objectName: "webShareMoreTime"
                        anchors.verticalCenter: parent.verticalCenter
                        variant: "text"
                        size: "sm"
                        text: qsTr("More time")
                        onClicked: WebShare.extend()
                    }
                }
            }
        }
        Txt {
            width: parent.width
            visible: sheet.live
            role: "bodySmall"
            muted: true
            wrapMode: Text.Wrap
            text: sheet.share.accepts
                  ? qsTr("Anyone on this network with the link can use it until it ends, so share it on networks you trust. Files sent here go to %1.").arg(sheet.share.receiveDir || "")
                  : qsTr("Anyone on this network with the link can use it until it ends, so share it on networks you trust.")
        }
        // Windows: a Public network, or a firewall that doesn't let
        // NectarLink in, keeps other devices from opening the link.
        Item {
            objectName: "webShareKeptOut"
            width: parent.width
            height: Math.max(keptOutWords.height, doctorButton.height)
            visible: sheet.live && sheet.share.keptOut === true
            Txt {
                id: keptOutWords
                anchors.left: parent.left
                anchors.right: doctorButton.left
                anchors.rightMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                role: "bodySmall"
                color: Theme.error
                wrapMode: Text.Wrap
                text: qsTr("Other devices may not be able to open the link: Windows treats this network as public, or its firewall doesn't let NectarLink in.")
            }
            Button {
                id: doctorButton
                objectName: "webShareDoctor"
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                variant: "tonal"
                size: "sm"
                text: qsTr("Connection Doctor")
                onClicked: Diagnostics.runDoctor()
            }
        }

        // A folder too big to walk, or something that can't be read, isn't shared.
        Txt {
            objectName: "webShareRejected"
            width: parent.width
            visible: sheet.shown && sheet.rejected.length > 0
            role: "bodySmall"
            color: Theme.error
            wrapMode: Text.Wrap
            text: sheet.rejected.map(item => sheet.rejectedText(item)).join("\n")
        }

        // ---- Files and transfers ----
        Flickable {
            width: parent.width
            height: Math.min(lists.height, 260)
            visible: sheet.shown
            contentWidth: width
            contentHeight: lists.height
            clip: true
            boundsBehavior: Flickable.StopAtBounds

            Column {
                id: lists
                width: parent.width
                spacing: 4

                Item {
                    width: parent.width
                    height: Math.max(filesTitle.height, addButtons.height)
                    Txt {
                        id: filesTitle
                        anchors.left: parent.left
                        anchors.right: addButtons.left
                        anchors.rightMargin: 8
                        anchors.verticalCenter: parent.verticalCenter
                        role: "title"
                        size: 14
                        elide: Text.ElideRight
                        text: qsTr("Shared")
                    }
                    Row {
                        id: addButtons
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        spacing: 2
                        visible: sheet.live
                        Button {
                            objectName: "webShareAdd"
                            variant: "text"
                            size: "sm"
                            iconPath: Icons.plus
                            text: qsTr("Add files")
                            onClicked: addPicker.open()
                        }
                        Button {
                            objectName: "webShareAddFolder"
                            variant: "text"
                            size: "sm"
                            iconPath: Icons.folder
                            text: qsTr("Folder")
                            onClicked: addFolderPicker.open()
                        }
                        Button {
                            objectName: "webShareAddText"
                            variant: "text"
                            size: "sm"
                            iconPath: Icons.text
                            text: qsTr("Text")
                            enabled: !sheet.writing
                            onClicked: sheet.startWriting()
                        }
                    }
                }
                Txt {
                    objectName: "webShareNoFiles"
                    width: parent.width
                    visible: sheet.live && sheet.files.length === 0
                    role: "bodySmall"
                    muted: true
                    wrapMode: Text.Wrap
                    text: sheet.share.accepts
                          ? qsTr("None. The other device can still send files here.")
                          : qsTr("Nothing is shared now. Add something for the other device to download.")
                }
                Repeater {
                    model: sheet.files
                    delegate: Item {
                        id: fileRow
                        required property var modelData
                        width: lists.width
                        height: 40
                        Icon {
                            id: fileIcon
                            anchors.left: parent.left
                            anchors.leftMargin: 4
                            anchors.verticalCenter: parent.verticalCenter
                            name: sheet.itemIcon(fileRow.modelData.kind)
                            color: Theme.surfaceContentVariant
                        }
                        Txt {
                            anchors.left: fileIcon.right
                            anchors.leftMargin: 10
                            anchors.right: fileSize.left
                            anchors.rightMargin: 10
                            anchors.verticalCenter: parent.verticalCenter
                            elide: Text.ElideMiddle
                            text: fileRow.modelData.name
                        }
                        Txt {
                            id: fileSize
                            anchors.right: removeFile.left
                            anchors.rightMargin: 6
                            anchors.verticalCenter: parent.verticalCenter
                            role: "bodySmall"
                            muted: true
                            text: sheet.itemText(fileRow.modelData)
                        }
                        IconButton {
                            id: removeFile
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            visible: sheet.live
                            compact: true
                            iconPath: Icons.close
                            label: qsTr("Stop sharing %1").arg(fileRow.modelData.name)
                            onClicked: WebShare.removeFile(fileRow.modelData.id)
                        }
                    }
                }

                Txt {
                    topPadding: 12
                    visible: sheet.activity.length > 0
                    role: "title"
                    size: 14
                    text: qsTr("Transfers")
                }
                Repeater {
                    model: transfers
                    delegate: Item {
                        id: activityRow
                        required property string rid
                        required property string json
                        readonly property var transfer: JSON.parse(json)
                        readonly property bool received: transfer.way === "in" && transfer.state === "done" && transfer.saved
                        objectName: "webShareTransfer:" + rid
                        width: lists.width
                        height: 48
                        Icon {
                            id: wayIcon
                            anchors.left: parent.left
                            anchors.leftMargin: 4
                            anchors.verticalCenter: parent.verticalCenter
                            name: activityRow.transfer.way === "in" ? Icons.download : Icons.send
                            color: activityRow.transfer.state === "failed" ? Theme.error : Theme.surfaceContentVariant
                        }
                        Column {
                            anchors.left: wayIcon.right
                            anchors.leftMargin: 10
                            anchors.right: actions.left
                            anchors.rightMargin: 10
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 3
                            Txt {
                                width: parent.width
                                elide: Text.ElideMiddle
                                text: activityRow.transfer.name
                            }
                            Txt {
                                width: parent.width
                                role: "bodySmall"
                                color: activityRow.transfer.state === "failed" ? Theme.error : Theme.surfaceContentVariant
                                elide: Text.ElideRight
                                text: sheet.activityText(activityRow.transfer)
                            }
                            Rectangle {
                                width: parent.width
                                height: 3
                                radius: 1.5
                                visible: activityRow.transfer.state === "running"
                                color: Theme.surfaceContainerHigh
                                Rectangle {
                                    width: activityRow.transfer.total > 0
                                           ? parent.width * Math.min(1, activityRow.transfer.done / activityRow.transfer.total) : 0
                                    height: parent.height
                                    radius: parent.radius
                                    color: Theme.primary
                                    Behavior on width { NumberAnimation { duration: 200; easing.type: Easing.OutCubic } }
                                }
                            }
                        }
                        Row {
                            id: actions
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 4
                            visible: activityRow.received
                            Button {
                                variant: "text"
                                size: "sm"
                                text: qsTr("Open")
                                onClicked: WebShare.openReceived(activityRow.transfer.id)
                            }
                            Button {
                                variant: "text"
                                size: "sm"
                                text: qsTr("Show in folder")
                                onClicked: WebShare.showReceived(activityRow.transfer.id)
                            }
                        }
                    }
                }
            }
        }

        Row {
            anchors.right: parent.right
            spacing: 8
            visible: sheet.shown
            Button {
                objectName: "webShareShareAgain"
                variant: "tonal"
                visible: sheet.phase === "ended"
                text: qsTr("Share again")
                onClicked: WebShare.restart()
            }
            Button {
                objectName: "webShareStop"
                text: sheet.live ? qsTr("Stop sharing") : qsTr("Done")
                onClicked: sheet.close()
            }
        }
    }
}
