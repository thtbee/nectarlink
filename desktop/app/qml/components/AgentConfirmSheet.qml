// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// An AI agent asks to do something that needs the user's say-so (send a
// text, call, delete, send a file from outside the folders agents may send
// from...). Shows exactly what will happen. Deny is the safe
// default; Allow only works after a moment, so a stray Enter can't approve.
Sheet {
    id: sheet
    readonly property var request: {
        try { return Agents.confirmation.length > 0 ? JSON.parse(Agents.confirmation) : null } catch (e) { return null }
    }
    property bool armed: false
    // Files that aren't in a folder agents may send from.
    readonly property bool outside: request !== null && request.outside === true
    // From a tool that uses the local automation API, not from an agent.
    readonly property bool api: request !== null && request.api === true
    // A program wants to show its status in Nectar Island: asked once, and the answer is kept.
    readonly property bool island: request !== null && request.action === "island.status"
    // The photos it's about: a picture's address each, "" for one that has none.
    readonly property var photos: request !== null && request.photos ? request.photos : []
    readonly property bool loading: request !== null && request.loading === true
    readonly property int unseen: photos.filter(url => url === "").length

    AgentWords { id: words }

    opened: request !== null
    dismissable: false
    cardWidth: 480
    onRequestChanged: {
        armed = false
        if (request !== null) armTimer.restart()
    }

    Timer { id: armTimer; interval: 1000; onTriggered: sheet.armed = true }
    Shortcut {
        sequence: "Esc"
        enabled: sheet.topmost && sheet.request !== null
        onActivated: Agents.answer(sheet.request.id, "deny")
    }

    Column {
        width: parent.width
        spacing: 14
        visible: sheet.request !== null

        Txt {
            width: parent.width
            role: "headline"
            wrapMode: Text.WordWrap
            text: sheet.request ? qsTr("%1 wants to: %2").arg(sheet.request.client).arg(words.titleFor(sheet.request.action, sheet.request.title)) : ""
        }
        Txt {
            width: parent.width
            muted: true
            wrapMode: Text.WordWrap
            visible: sheet.request !== null && !!sheet.request.device
            text: sheet.request && sheet.request.device ? qsTr("On %1").arg(sheet.request.device) : ""
        }

        // Who or what it reaches, outside the box that scrolls: however long
        // the rest is, this is always in view.
        Column {
            objectName: "agentTarget"
            width: parent.width
            spacing: 8
            visible: targetLines.count > 0
            Repeater {
                id: targetLines
                model: sheet.request && sheet.request.target ? sheet.request.target : []
                AgentRequestLine {
                    required property var modelData
                    width: parent.width
                    label: words.labelFor(modelData.label)
                    value: words.valueFor(modelData.label, modelData.value)
                }
            }
        }

        Txt {
            objectName: "agentPhotosLoading"
            width: parent.width
            muted: true
            wrapMode: Text.WordWrap
            visible: sheet.loading
            text: qsTr("Getting the pictures from the phone…")
        }
        Flickable {
            id: photosFlick
            objectName: "agentPhotos"
            width: parent.width
            height: Math.min(contentHeight, 236)
            contentHeight: photosFlow.height
            visible: sheet.photos.length > 0
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            interactive: contentHeight > height
            Flow {
                id: photosFlow
                width: parent.width
                spacing: 8
                Repeater {
                    model: sheet.photos
                    Rectangle {
                        id: photo
                        required property string modelData
                        width: 74
                        height: 74
                        radius: Theme.radiusSm
                        color: Theme.surfaceContainerHighest
                        StrokeIcon {
                            anchors.centerIn: parent
                            width: 22
                            height: 22
                            visible: picture.status !== Image.Ready
                            path: StrokeIcons.photo
                            color: Theme.surfaceContentVariant
                        }
                        RoundedImage {
                            id: picture
                            anchors.fill: parent
                            radius: photo.radius
                            source: photo.modelData
                            sourceSize: Qt.size(148, 148)
                            fillMode: Image.PreserveAspectCrop
                        }
                    }
                }
            }
            ScrollRail { flick: photosFlick; inset: 2 }
        }
        Txt {
            objectName: "agentPhotosUnseen"
            width: parent.width
            wrapMode: Text.WordWrap
            visible: sheet.unseen > 0
            text: qsTr("No picture to show: %1. Deny it if you aren't sure which they are.").arg(sheet.unseen)
        }

        Rectangle {
            id: detailsBox
            width: parent.width
            height: Math.min(detailsColumn.implicitHeight + 24, 280)
            radius: Theme.radiusMd
            color: Theme.surfaceContainerHigh
            visible: sheet.request !== null && sheet.request.details.length > 0
            Flickable {
                id: detailsFlick
                objectName: "agentDetails"
                anchors.fill: parent
                anchors.margins: 12
                contentHeight: detailsColumn.implicitHeight
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                interactive: contentHeight > height
                Column {
                    id: detailsColumn
                    width: parent.width
                    spacing: 8
                    Repeater {
                        model: sheet.request ? sheet.request.details : []
                        AgentRequestLine {
                            required property var modelData
                            width: detailsColumn.width
                            label: words.labelFor(modelData.label)
                            value: words.valueFor(modelData.label, modelData.value)
                        }
                    }
                }
            }
            // There's more below: the text fades out at the edge.
            Rectangle {
                objectName: "agentMoreBelow"
                anchors { left: parent.left; right: parent.right; bottom: parent.bottom; margins: 1 }
                height: 36
                radius: detailsBox.radius
                visible: detailsFlick.contentHeight - detailsFlick.contentY > detailsFlick.height + 1
                gradient: Gradient {
                    GradientStop { position: 0; color: Qt.alpha(detailsBox.color, 0) }
                    GradientStop { position: 1; color: detailsBox.color }
                }
            }
            ScrollRail { flick: detailsFlick; inset: 2 }
        }
        Txt {
            width: parent.width
            role: "caption"
            wrapMode: Text.WordWrap
            visible: detailsBox.visible && detailsFlick.contentHeight > detailsFlick.height + 1
            text: qsTr("Scroll to read all of it before you allow it.")
        }

        Txt {
            objectName: "agentOutside"
            width: parent.width
            wrapMode: Text.WordWrap
            visible: sheet.outside && (!sheet.api || sheet.request.canRemember)
            text: sheet.api
                  ? qsTr("Tools may not send from this folder. If you always allow it, agents and tools can send what's in it without asking.")
                  : sheet.request && sheet.request.canRemember
                  ? qsTr("Agents may not send from this folder. If you always allow it, every agent that may send files can send what's in it without asking.")
                  : qsTr("Agents may not send from there without asking.")
        }
        Txt {
            objectName: "agentIsland"
            width: parent.width
            wrapMode: Text.WordWrap
            visible: sheet.island
            text: qsTr("Its name and a short text, while there's no call, transfer, music or notification. You can turn it off in Settings › AI agents.")
        }
        Txt {
            objectName: "agentWhose"
            width: parent.width
            role: "caption"
            muted: true
            wrapMode: Text.WordWrap
            text: sheet.api
                  ? qsTr("This request came from a script or tool that uses the local automation API. Only allow it if you expected it.")
                  : qsTr("This request came from an AI agent, not from you. Only allow it if you asked for it.")
        }

        Row {
            anchors.right: parent.right
            spacing: 8
            Button {
                variant: "tonal"
                text: qsTr("Deny")
                onClicked: Agents.answer(sheet.request.id, "deny")
            }
            Button {
                variant: "text"
                visible: sheet.request !== null && sheet.request.canRemember
                enabled: sheet.armed && !sheet.loading
                text: sheet.outside ? qsTr("Always from this folder")
                      : sheet.api ? qsTr("Always allow for tools") : qsTr("Always allow for this agent")
                onClicked: Agents.answer(sheet.request.id, "always")
            }
            Button {
                objectName: "agentAllow"
                enabled: sheet.armed && !sheet.loading
                text: sheet.outside ? qsTr("Send once") : sheet.island ? qsTr("Allow") : qsTr("Allow once")
                onClicked: Agents.answer(sheet.request.id, "allow")
            }
        }
    }
}
