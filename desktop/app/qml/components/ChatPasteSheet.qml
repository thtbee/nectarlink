// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Ctrl+V in Chat with files or a picture copied (#1828): shows what they are, and
// sends them only after a yes. Enter sends, Esc lets go of them.
Sheet {
    id: sheet
    objectName: "chatPasteSheet"
    property string deviceName
    // The device isn't connected: what's sent waits for it.
    property bool waits: false
    signal sendRequested
    signal dropped

    // `ChatModel.pasted`, and what it said last while the sheet fades out.
    property string pasted
    property var shown: ({})
    onPastedChanged: {
        if (pasted.length === 0)
            return close()
        try { shown = JSON.parse(pasted) } catch (e) { return }
        if (!opened) {
            open()
            forceActiveFocus()
        }
    }
    readonly property bool ready: opened && shown.ready === true
    readonly property var names: shown.names || []
    // A name keeps its own direction, so it can't move the sentence around it.
    readonly property string to: "\u2068" + deviceName + "\u2069"

    function send() {
        if (ready)
            sendRequested()
    }
    onOpenedChanged: if (!opened) dropped()

    cardWidth: 420
    // Buttons take Enter themselves while they have the focus.
    Keys.onReturnPressed: send()
    Keys.onEnterPressed: send()

    Column {
        width: parent.width
        spacing: 16
        Txt {
            objectName: "pasteTitle"
            width: parent.width
            role: "headline"
            wrapMode: Text.Wrap
            text: qsTr("Send to %1?").arg(sheet.to)
        }
        FittedImage {
            objectName: "pastePreview"
            visible: source.toString().length > 0 && status !== Image.Error
            width: parent.width
            height: 200
            readSize: Qt.size(880, 400)
            source: sheet.shown.preview || ""
        }
        Column {
            width: parent.width
            spacing: 4
            Txt {
                visible: sheet.shown.picture === true
                width: parent.width
                role: "title"
                text: qsTranslate("ChatAttachment", "Picture")
            }
            Repeater {
                model: sheet.names
                delegate: Txt {
                    required property string modelData
                    objectName: "pasteName"
                    width: parent.width
                    role: "title"
                    verbatim: true
                    textFormat: Text.PlainText
                    elide: Text.ElideMiddle
                    text: modelData
                }
            }
            Txt {
                objectName: "pasteMore"
                visible: (sheet.shown.more || 0) > 0
                width: parent.width
                muted: true
                text: qsTranslate("ChatAttachment", "and %1 more").arg(sheet.shown.more || 0)
            }
            Txt {
                objectName: "pasteSummary"
                visible: text.length > 0
                width: parent.width
                muted: true
                text: sheet.shown.summary || ""
            }
            Txt {
                objectName: "pasteProblem"
                visible: text.length > 0
                width: parent.width
                wrapMode: Text.Wrap
                color: Theme.error
                text: sheet.shown.problem || ""
            }
            Txt {
                objectName: "pasteWaits"
                visible: sheet.waits && !sheet.shown.problem
                width: parent.width
                muted: true
                wrapMode: Text.Wrap
                text: qsTr("Goes out when %1 connects.").arg(sheet.to)
            }
        }
        // Counting a large folder, or reading a large picture.
        Spinner {
            anchors.left: parent.left
            visible: sheet.opened && !sheet.ready && !sheet.shown.problem
        }
        Row {
            anchors.right: parent.right
            spacing: 8
            Button {
                objectName: "pasteCancel"
                variant: "text"
                text: qsTranslate("ChatPage", "Cancel")
                onClicked: sheet.close()
            }
            Button {
                objectName: "pasteSend"
                iconPath: Icons.send
                text: qsTranslate("ChatPage", "Send")
                enabled: sheet.ready
                onClicked: sheet.send()
            }
        }
    }
}
