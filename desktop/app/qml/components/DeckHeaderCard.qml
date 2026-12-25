// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The Deck's title card, with its actions and the PC's live state.
Card {
    required property Item page
    required property Sheet resetConfirmSheet

    width: parent.width
    Column {
        width: parent.width
        spacing: 14

        Row {
            width: parent.width
            spacing: 12
            Column {
                width: parent.width - headerActions.width - 12
                spacing: 4
                Txt { width: parent.width; text: qsTranslate("DeckPage", "Control Deck"); role: "title" }
                Txt {
                    width: parent.width
                    wrapMode: Text.WordWrap
                    role: "bodySmall"
                    muted: true
                    text: page.onMac ? page.macNote : qsTranslate("DeckPage", "Click a tile to run it. The pencil edits it, and dragging moves it.")
                }
            }
            Row {
                id: headerActions
                anchors.verticalCenter: parent.verticalCenter
                spacing: 8
                Button {
                    variant: "text"
                    size: "sm"
                    iconPath: Icons.refresh
                    text: qsTranslate("DeckPage", "Reset defaults")
                    onClicked: resetConfirmSheet.open()
                }
                Button {
                    variant: "fill"
                    size: "sm"
                    iconPath: Icons.plus
                    text: qsTranslate("DeckPage", "Add tile")
                    onClicked: page.openAddTile()
                }
            }
        }

        Divider { width: parent.width }

        // Live status summary showing what phones see right now
        Flow {
            width: parent.width
            spacing: 16

            Row {
                spacing: 6
                Icon {
                    anchors.verticalCenter: parent.verticalCenter
                    size: 18
                    name: DeckController.muted ? Icons.soundOff : Icons.speaker
                    color: Theme.surfaceContentVariant
                }
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    role: "bodySmall"
                    muted: true
                    text: DeckController.muted
                        ? qsTranslate("DeckPage", "Speaker muted (%1%)").arg(DeckController.volume)
                        : qsTranslate("DeckPage", "Speaker %1%").arg(DeckController.volume)
                }
            }
            Row {
                spacing: 6
                Icon {
                    anchors.verticalCenter: parent.verticalCenter
                    size: 18
                    name: DeckController.micState === 1 ? Icons.micOff : Icons.mic
                    color: Theme.surfaceContentVariant
                }
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    role: "bodySmall"
                    muted: true
                    text: DeckController.micState === 1 ? qsTranslate("DeckPage", "Mic muted")
                        : DeckController.micState === 0 ? qsTranslate("DeckPage", "Mic live")
                        : qsTranslate("DeckPage", "No mic")
                }
            }
            Row {
                visible: !page.onMac
                spacing: 6
                Icon {
                    anchors.verticalCenter: parent.verticalCenter
                    size: 18
                    name: DeckController.playing ? Icons.play : Icons.pause
                    filled: true
                    color: Theme.surfaceContentVariant
                }
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    role: "bodySmall"
                    muted: true
                    text: DeckController.playing ? qsTranslate("DeckPage", "Media playing") : qsTranslate("DeckPage", "Media paused")
                }
            }
        }
    }
}
