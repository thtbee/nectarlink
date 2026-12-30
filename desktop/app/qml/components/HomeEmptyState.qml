// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Shapes
import app.nectarlink

// What a phone's Home shows when every card is hidden: reset, or add cards.
Item {
    required property HomeLayoutController arrange
    required property HomeGrid grid
    required property HomeGallerySheet gallerySheet

    width: parent.width
    height: emptyColumn.implicitHeight + 64
    visible: (arrange.layout.cards || []).every(c => c.hidden === true || !arrange.spec(c.id).hideable
                                                 || arrange.folded(c.id))
    Shape {
        id: emptyOutline
        anchors.fill: parent
        layer.enabled: Theme.shapeLayers
        layer.smooth: true
        ShapePath {
            strokeColor: Theme.outlineVariant
            strokeWidth: 1.5
            strokeStyle: ShapePath.DashLine
            dashPattern: [4, 3]
            fillColor: "transparent"
            PathRectangle {
                x: 0.75
                y: 0.75
                width: emptyOutline.width - 1.5
                height: emptyOutline.height - 1.5
                radius: Theme.radiusXl
            }
        }
    }
    Column {
        id: emptyColumn
        anchors.centerIn: parent
        width: Math.min(parent.width - 48, 420)
        spacing: 8
        Icon {
            anchors.horizontalCenter: parent.horizontalCenter
            size: 32
            name: Icons.dashboard
            color: Theme.surfaceContentVariant
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            role: "headline"
            wrapMode: Text.WordWrap
            text: qsTranslate("HomePage", "Nothing on Home yet")
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            role: "body"
            muted: true
            wrapMode: Text.WordWrap
            text: qsTranslate("HomePage", "Add cards, or reset to the default layout.")
        }
        Row {
            anchors.horizontalCenter: parent.horizontalCenter
            topPadding: 8
            spacing: 8
            Button {
                variant: "tonal"
                text: qsTranslate("HomePage", "Reset")
                onClicked: arrange.reset()
            }
            Button {
                iconPath: Icons.plus
                text: qsTranslate("HomePage", "Add cards")
                onClicked: gallerySheet.openFor(arrange, grid)
            }
        }
    }
}
