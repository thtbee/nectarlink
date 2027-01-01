// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Per-app notification options and full selectable text for copying.
Sheet {
    id: appSheet
    property string app: ""
    property string appName: ""
    property string rule: "show"
    // The app has a version for this PC, so "Not when open on PC" is offered.
    property bool onPc: false
    // Its pop-ups are NectarLink's own (OwnPopups).
    readonly property bool ownPopups: {
        try { return JSON.parse(NotificationList.apps).some(a => a.app === appSheet.app && a.ownPopups === true) } catch (e) { return false }
    }
    property string noteTitle: ""
    property string noteText: ""
    cardWidth: 420

    function openFor(app, name, title, text) {
        appSheet.app = app
        appSheet.appName = name
        appSheet.noteTitle = title || ""
        appSheet.noteText = text || ""
        appSheet.rule = NotificationList.appRule(app)
        appSheet.onPc = NotificationList.runsOnPc(app)
        open()
    }

    Column {
        width: parent.width
        spacing: 16
        Txt {
            width: parent.width
            text: qsTr("%1 notifications").arg(appSheet.appName)
            role: "headline"
            wrapMode: Text.WordWrap
        }
        // The notification in full and selectable, to copy part of it.
        Rectangle {
            width: parent.width
            height: Math.min(noteTextView.contentHeight + 20, 220)
            visible: appSheet.noteText.length > 0
            radius: Theme.radiusSm
            color: Theme.surfaceContainerHigh
            Flickable {
                anchors.fill: parent
                anchors.margins: 10
                contentHeight: noteTextView.contentHeight
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                TextEdit {
                    id: noteTextView
                    width: parent.width
                    text: appSheet.noteText
                    readOnly: true
                    selectByMouse: true
                    wrapMode: TextEdit.Wrap
                    textFormat: TextEdit.PlainText
                    font.family: Theme.fontUi
                    font.variableAxes: Theme.fieldAxes
                    font.pixelSize: Theme.textPx(13)
                    renderType: Theme.textRenderType
                    color: Theme.surfaceContent
                    selectionColor: Theme.primary
                    selectedTextColor: Theme.primaryContent
                    Accessible.role: Accessible.StaticText
                    Accessible.name: text
                    HoverHandler { cursorShape: Qt.IBeamCursor }
                }
            }
        }
        Flow {
            width: parent.width
            spacing: 8
            visible: appSheet.noteText.length > 0 || appSheet.noteTitle.length > 0
            Button {
                visible: appSheet.noteText.length > 0
                variant: "tonal"
                size: "sm"
                iconPath: Icons.copy
                text: qsTr("Copy text")
                onClicked: { NotificationList.copyText("", appSheet.noteText); appSheet.close() }
            }
            Button {
                visible: appSheet.noteTitle.length > 0 && appSheet.noteText.length > 0
                variant: "tonal"
                size: "sm"
                iconPath: Icons.copy
                text: qsTr("Copy title and text")
                onClicked: { NotificationList.copyText(appSheet.noteTitle, appSheet.noteText); appSheet.close() }
            }
        }
        Segmented {
            objectName: "appRule"
            // Four options are wider than the window in most languages.
            maxWidth: parent.width
            options: [
                { value: "show", label: qsTr("Show") },
                { value: "quiet", label: qsTr("No pop-ups") }
            ].concat(appSheet.onPc || appSheet.rule === "notWhenOpen"
                     ? [{ value: "notWhenOpen", label: qsTr("Not when open on PC") }] : [],
                     [{ value: "hidden", label: qsTr("Hide") }])
            value: appSheet.rule
            onPicked: (value) => {
                appSheet.rule = value
                NotificationList.setAppRule(appSheet.app, value)
            }
        }
        Txt {
            width: parent.width
            wrapMode: Text.WordWrap
            role: "body"
            muted: true
            text: appSheet.rule === "hidden"
                  ? qsTr("Hidden on this PC.")
                  : appSheet.rule === "quiet"
                    ? qsTr("Shown in feed without pop-ups.")
                  : appSheet.rule === "notWhenOpen"
                    ? qsTr("No pop-ups while %1 is open on this PC.").arg(appSheet.appName)
                    : appSheet.ownPopups && OwnPopups.whyNot.length === 0
                      ? qsTr("Shown in feed and as NectarLink's own pop-ups.")
                    : Qt.platform.os === "windows"
                      ? qsTr("Shown in feed and as Windows pop-ups.")
                      : qsTr("Shown in feed and as desktop pop-ups.")
        }
        ListRow {
            width: parent.width
            visible: OwnPopups.whyNot.length === 0 && appSheet.rule !== "hidden" && appSheet.rule !== "quiet"
            title: qsTranslate("SettingsPage", "Pop-ups that stay")
            Toggle {
                objectName: "ownPopupsToggle"
                label: qsTranslate("SettingsPage", "Pop-ups that stay")
                checked: appSheet.ownPopups
                onToggled: (on) => NotificationList.setOwnPopups(appSheet.app, on)
            }
        }
        Row {
            anchors.right: parent.right
            Button { text: qsTr("Done"); onClicked: appSheet.close() }
        }
    }
}
