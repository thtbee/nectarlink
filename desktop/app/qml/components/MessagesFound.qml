// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Under the conversations in the Messages list (MessagesPage): the messages
// that have what's searched for, which the phone looks through, and what's on
// its way.
Column {
    id: section
    required property Item page
    // Only texts are looked through: not while the list shows one app's chats.
    readonly property bool searching: page.searchesTexts && Messages.searchState.length > 0
    readonly property var found: { try { return JSON.parse(Messages.found) } catch (e) { return [] } }
    readonly property bool listed: searching && found.length > 0
    // The phone doesn't share its texts, only chats: there are none to look through.
    readonly property bool noTexts: ["locked", "unsupported"].indexOf(page.smsFeature.state) >= 0
    // Why there's nothing from the phone, in words.
    readonly property string problem: !searching || (noTexts && Messages.searchState !== "offline") ? ""
        : Messages.searchState === "offline" ? qsTranslate("MessagesPage", "%1 isn't connected").arg(page.deviceName)
        // An iPhone's app can't, whatever its version.
        : Messages.searchState === "unsupported" && !page.noPictures
            ? qsTranslate("MessagesPage", "Update NectarLink on %1 to search all messages.").arg(page.deviceName)
        : Messages.searchState === "failed" ? qsTranslate("MessagesPage", "Couldn't search all messages.")
        : ""
    readonly property bool waits: (searching && Messages.searchState === "searching") || Messages.loadingThreads

    Txt {
        objectName: "foundTitle"
        visible: section.listed
        width: parent.width
        leftPadding: 20
        rightPadding: 20
        topPadding: 16
        bottomPadding: 4
        text: qsTranslate("MainWindow", "Messages")
        role: "label"
        muted: true
        Accessible.role: Accessible.Heading
    }
    Repeater {
        model: SyncModel { rows: section.listed ? section.found : [] }
        delegate: MessagesFoundRow {
            required property string json
            width: section.width
            page: section.page
            message: JSON.parse(json)
        }
    }
    Item {
        width: parent.width
        height: visible ? 56 : 0
        visible: section.waits
        Spinner { anchors.centerIn: parent; visible: section.waits }
    }
    Txt {
        objectName: "foundProblem"
        visible: section.problem.length > 0
        width: parent.width
        leftPadding: 20
        rightPadding: 20
        topPadding: 16
        bottomPadding: 8
        text: section.problem
        role: "bodySmall"
        muted: true
        wrapMode: Text.WordWrap
        elide: Text.ElideNone
    }
    Button {
        objectName: "searchAgain"
        anchors.left: parent.left
        anchors.leftMargin: 20
        visible: section.problem.length > 0 && Messages.searchState === "failed"
        size: "sm"
        variant: "tonal"
        text: qsTranslate("MessagesPage", "Try again")
        onClicked: section.page.searchTexts()
    }
}
