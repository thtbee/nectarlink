// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// An app's voice chat on the phone (a game party, a chat app), to move to this
// PC's speakers and microphone (call.audio.app).
Card {
    id: card

    readonly property var chats: { try { return JSON.parse(PhoneCall.voiceChats) } catch (e) { return [] } }
    SyncModel { id: chatModel }
    readonly property var offered: !here && status === "ready" ? chats : []
    onOfferedChanged: chatModel.sync(offered.map(c => ({ id: c.package, name: c.name })))
    readonly property bool here: PhoneCall.voiceChat.length > 0
    readonly property string status: PhoneCall.voiceChatStatus

    Column {
        width: parent.width
        spacing: 10
        Glides {}

        Txt { text: qsTr("Voice chats"); role: "label"; muted: true }

        Txt {
            width: parent.width
            wrapMode: Text.WordWrap
            role: "bodySmall"
            muted: true
            text: card.here ? (PhoneCall.voiceChatStarting
                    ? qsTr("Moving %1 to this PC…").arg(PhoneCall.voiceChat)
                    : qsTr("%1 sounds on this PC.").arg(PhoneCall.voiceChat))
                : PhoneCall.voiceChatWaiting ? qsTranslate("Calls", "Your headset isn't there. The sound is on the phone.")
                : card.status === "loading" ? qsTr("Asking the phone…")
                : card.status === "failed" ? qsTr("The phone didn't answer.")
                : card.status === "ready" && card.chats.length === 0 ? qsTr("No app is in a voice chat on the phone.")
                : card.status === "ready" ? qsTr("Pick one to hear and talk on this PC.")
                : qsTr("Hear and talk in a game party or app chat from this PC.")
        }

        Button {
            visible: !card.here && PhoneCall.voiceChatWaiting
            size: "sm"
            variant: "tonal"
            text: qsTranslate("Calls", "Play here")
            onClicked: PhoneCall.playVoiceChatHere()
        }

        Repeater {
            model: chatModel
            delegate: Item {
                id: chat
                required property string json
                readonly property var entry: JSON.parse(json)
                width: parent.width
                height: move.height
                Txt {
                    anchors.left: parent.left
                    anchors.right: move.left
                    anchors.rightMargin: 12
                    anchors.verticalCenter: parent.verticalCenter
                    text: chat.entry.name
                    elide: Text.ElideRight
                }
                Button {
                    id: move
                    anchors.right: parent.right
                    size: "sm"
                    variant: "tonal"
                    text: qsTr("On PC")
                    Accessible.name: qsTr("Move %1 to this PC").arg(chat.entry.name)
                    onClicked: PhoneCall.moveVoiceChat(chat.entry.id)
                }
            }
        }

        Button {
            size: "sm"
            variant: "tonal"
            busy: !card.here && card.status === "loading"
            text: card.here ? qsTr("Back to phone")
                : card.status === "idle" ? qsTr("Find voice chats") : qsTr("Check again")
            onClicked: card.here ? PhoneCall.stopVoiceChat() : PhoneCall.findVoiceChats()
        }
    }
}
