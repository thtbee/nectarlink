// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Your reports: the problem reports this PC sent, with what was answered on
// them, and a field to reply from here, so people without a GitHub account
// can talk it through too. Answers are read from the issue on GitHub;
// replies go through the report service, which posts them there.
Sheet {
    id: sheet
    cardWidth: 620

    // The report a reply is being written to, for its status line.
    property string replyRid: ""
    // Replies being written, by report. A plain map: nothing is bound to it.
    property var drafts: ({})
    // The reply on its way, until Report says what became of it.
    property string sendingRid: ""
    property string sendingText: ""
    signal replySent(string rid)
    readonly property var conversations: {
        let list = []
        try { list = JSON.parse(Report.conversations || "[]") } catch (e) { list = [] }
        // The one a notification was about, first.
        const focus = Report.focusRid
        if (focus.length > 0)
            list.sort((a, b) => (b.rid === focus) - (a.rid === focus))
        return list
    }

    function whoLabel(answer) {
        switch (answer.who) {
        case "team": return qsTr("NectarLink")
        case "you": return qsTr("You")
        default: return answer.login
        }
    }
    function when(iso) {
        const d = new Date(iso)
        return isNaN(d.getTime()) ? "" : d.toLocaleString(Qt.locale(), Locale.ShortFormat)
    }
    function sentOn(secs) {
        return new Date(secs * 1000).toLocaleDateString(Qt.locale(), Locale.ShortFormat)
    }

    onOpenedChanged: if (opened) { replyRid = ""; Report.loadConversations() }

    // One card a report, kept when the answers are read again: a reply being
    // written stays in its field.
    SyncModel { id: cards }
    function syncCards() {
        cards.sync(conversations.map((c) => Object.assign({ id: c.rid }, c)))
    }
    onConversationsChanged: syncCards()
    Component.onCompleted: syncCards()

    Connections {
        target: Report
        function onReplyStateChanged() {
            const state = Report.replyState
            if (sheet.sendingRid === "" || state === "" || state === "sending")
                return
            const rid = sheet.sendingRid
            sheet.sendingRid = ""
            if (state === "sent" && sheet.drafts[rid] === sheet.sendingText) {
                sheet.drafts[rid] = ""
                sheet.replySent(rid)
            }
        }
    }

    Column {
        width: parent.width
        spacing: 14

        Glides {}
        Item {
            width: parent.width
            height: Math.max(heading.height, refresh.height)
            Txt {
                id: heading
                anchors.left: parent.left
                anchors.verticalCenter: parent.verticalCenter
                text: qsTr("Your reports")
                role: "headline"
            }
            Spinner {
                anchors.right: refresh.left
                anchors.rightMargin: 8
                anchors.verticalCenter: parent.verticalCenter
                visible: Report.conversationsBusy
            }
            IconButton {
                id: refresh
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                iconPath: Icons.refresh
                label: qsTr("Check for answers")
                enabled: !Report.conversationsBusy
                onClicked: Report.loadConversations()
            }
        }

        Txt {
            width: parent.width
            wrapMode: Text.WordWrap
            muted: true
            text: qsTr("Your reports and the answers stay here for 30 days. You can reply without a GitHub account. Replies are public on GitHub.")
        }

        Txt {
            visible: sheet.conversations.length === 0
            width: parent.width
            wrapMode: Text.WordWrap
            text: qsTr("No reports sent from this PC yet.")
        }

        Repeater {
            model: cards
            delegate: Rectangle {
                id: conv
                required property string rid
                required property string json
                readonly property var report: JSON.parse(json)
                readonly property bool replying: sheet.replyRid === rid
                width: parent.width
                height: convCol.implicitHeight + 28
                radius: Theme.radiusMd
                color: Theme.surfaceContainerHigh
                border.width: rid === Report.focusRid ? 2 : 0
                border.color: Theme.primary

                Column {
                    id: convCol
                    anchors.left: parent.left
                    anchors.leftMargin: 14
                    y: 14
                    width: parent.width - 28
                    spacing: 10

                    Glides {}
                    Item {
                        width: parent.width
                        height: Math.max(convTitle.height, onGithub.height)
                        Column {
                            id: convTitle
                            anchors.left: parent.left
                            anchors.verticalCenter: parent.verticalCenter
                            width: parent.width - onGithub.width - 8
                            spacing: 2
                            Txt {
                                anchors.left: parent.left
                                role: "title"
                                text: conv.report.issue > 0
                                    ? (conv.report.closed ? qsTr("Report #%1 · closed") : qsTr("Report #%1")).arg(conv.report.issue)
                                    : qsTr("Waiting to be filed")
                            }
                            Txt {
                                anchors.left: parent.left
                                role: "bodySmall"
                                muted: true
                                text: qsTr("Sent %1").arg(sheet.sentOn(conv.report.at))
                            }
                        }
                        Button {
                            id: onGithub
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            visible: conv.report.issue > 0
                            variant: "text"
                            size: "sm"
                            iconPath: Icons.openExternal
                            text: qsTr("On GitHub")
                            onClicked: Links.openIssue(conv.report.issue)
                        }
                    }

                    Txt {
                        visible: conv.report.issue > 0 && conv.report.loaded && conv.report.answers.length === 0
                        width: parent.width
                        wrapMode: Text.WordWrap
                        muted: true
                        text: qsTr("No answers yet. You'll get a notification when there is one.")
                    }
                    Txt {
                        visible: conv.report.issue > 0 && !conv.report.loaded && !Report.conversationsBusy
                        width: parent.width
                        wrapMode: Text.WordWrap
                        muted: true
                        text: qsTr("The answers couldn't be loaded. Check the connection and try again.")
                    }

                    Repeater {
                        model: SyncModel { rows: (conv.report.answers || []).map((a, i) => Object.assign({ id: String(i) }, a)) }
                        delegate: Rectangle {
                            id: bubble
                            required property string json
                            readonly property var modelData: JSON.parse(json)
                            readonly property bool mine: modelData.who === "you"
                            width: parent.width
                            height: bubbleCol.implicitHeight + 20
                            radius: Theme.radiusMd
                            color: mine ? Theme.secondaryContainer : Theme.surfaceContainerHighest
                            Column {
                                id: bubbleCol
                                anchors.left: parent.left
                                anchors.leftMargin: 12
                                y: 10
                                width: parent.width - 24
                                spacing: 4
                                Txt {
                                    width: parent.width
                                    elide: Text.ElideRight
                                    role: "label"
                                    text: sheet.whoLabel(bubble.modelData) + "  ·  " + sheet.when(bubble.modelData.at)
                                }
                                TextEdit {
                                    width: parent.width
                                    readOnly: true
                                    selectByMouse: true
                                    wrapMode: TextEdit.Wrap
                                    textFormat: TextEdit.PlainText
                                    color: bubble.mine ? Theme.secondaryContainerContent : Theme.surfaceContent
                                    font.family: Theme.fontUi
                                    font.variableAxes: Theme.fieldAxes
                                    font.pixelSize: Theme.textPx(14)
                                    renderType: Theme.textRenderType
                                    text: bubble.modelData.text
                                    Accessible.name: sheet.whoLabel(bubble.modelData)
                                }
                            }
                        }
                    }

                    Txt {
                        visible: conv.report.issue > 0 && !conv.report.canReply
                        width: parent.width
                        wrapMode: Text.WordWrap
                        role: "bodySmall"
                        muted: true
                        text: qsTr("You can only answer this report on GitHub.")
                    }

                    // The reply field.
                    Column {
                        visible: conv.report.canReply
                        width: parent.width
                        spacing: 8
                        Rectangle {
                            width: parent.width
                            height: 84
                            radius: Theme.radiusMd
                            color: Theme.surfaceContainerHighest
                            border.width: replyText.activeFocus ? 2 : 1
                            border.color: replyText.activeFocus ? Theme.primary : Theme.outlineVariant
                            Flickable {
                                id: replyScroll
                                anchors.fill: parent
                                anchors.margins: 10
                                contentWidth: width
                                contentHeight: replyText.contentHeight
                                clip: true
                                boundsBehavior: Flickable.StopAtBounds
                                Txt {
                                    width: parent.width
                                    text: qsTr("Reply")
                                    muted: true
                                    visible: Theme.hintShown(replyText)
                                }
                                FieldArea {
                                    id: replyText
                                    objectName: "replyText:" + conv.rid
                                    width: replyScroll.width
                                    color: Theme.surfaceContent
                                    font.family: Theme.fontUi
                                    font.variableAxes: Theme.fieldAxes
                                    font.pixelSize: Theme.textPx(14)
                                    renderType: Theme.textRenderType
                                    wrapMode: TextEdit.Wrap
                                    selectByMouse: true
                                    Accessible.name: qsTr("Reply to report %1").arg(conv.report.issue)
                                    Component.onCompleted: text = sheet.drafts[conv.rid] || ""
                                    onTextChanged: {
                                        if (text.length > 2000)
                                            remove(2000, text.length)
                                        sheet.drafts[conv.rid] = text
                                    }
                                }
                            }
                        }
                        Item {
                            width: parent.width
                            height: sendReply.height
                            Txt {
                                anchors.left: parent.left
                                anchors.right: sendReply.left
                                anchors.rightMargin: 10
                                anchors.verticalCenter: parent.verticalCenter
                                wrapMode: Text.WordWrap
                                role: "bodySmall"
                                muted: Report.replyState !== "limited" && Report.replyState !== "later" && Report.replyState !== "refused"
                                color: muted ? Theme.surfaceContentVariant : Theme.error
                                visible: conv.replying && Report.replyState.length > 0
                                text: {
                                    switch (Report.replyState) {
                                    case "sending": return qsTr("Sending")
                                    case "sent": return qsTr("Sent. It's on the report now.")
                                    case "limited": return qsTr("That's the most replies for today. Try again tomorrow.")
                                    case "later": return qsTr("It couldn't be sent. Check the connection and try again.")
                                    case "refused": return qsTr("This report can't take replies any more.")
                                    }
                                    return ""
                                }
                            }
                            Button {
                                id: sendReply
                                anchors.right: parent.right
                                text: qsTr("Send")
                                objectName: "replySend:" + conv.rid
                                enabled: replyText.text.trim().length > 0 && sheet.sendingRid === ""
                                onClicked: {
                                    sheet.replyRid = conv.rid
                                    sheet.sendingRid = conv.rid
                                    sheet.sendingText = replyText.text
                                    Report.sendReply(conv.rid, replyText.text)
                                }
                            }
                        }
                        Connections {
                            target: sheet
                            function onReplySent(rid) {
                                if (rid === conv.rid)
                                    replyText.text = ""
                            }
                        }
                    }
                }
            }
        }

        Row {
            anchors.right: parent.right
            Button {
                variant: "text"
                text: qsTr("Close")
                onClicked: sheet.close()
            }
        }
    }
}
