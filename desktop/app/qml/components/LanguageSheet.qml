// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Settings › General › Language: every language the app speaks, each named in
// its own, with a search box. Built like the Font sheet beside it.
Sheet {
    id: sheet
    // `{ code, name }`, from Preferences.languages().
    property var languages: []
    property string query: ""
    readonly property var shown: {
        const q = query.trim().toLocaleLowerCase()
        return q.length === 0 ? languages
            : languages.filter((l) => l.name.toLocaleLowerCase().indexOf(q) >= 0 || l.code.toLocaleLowerCase().indexOf(q) === 0)
    }
    cardWidth: 400

    function show() {
        search.text = ""
        open()
        const current = shown.findIndex((l) => l.code === Preferences.language)
        list.currentIndex = current
        list.forceLayout()
        if (current >= 0)
            list.positionViewAtIndex(current, ListView.Center)
        search.forceActiveFocus(Qt.OtherFocusReason)
    }
    function pick(language) {
        if (!language)
            return
        Preferences.language = language.code
        close()
    }

    Column {
        width: parent.width
        spacing: 12
        Txt { width: parent.width; text: qsTranslate("SettingsPage", "Language"); role: "headline"; wrapMode: Text.WordWrap }

        Rectangle {
            width: parent.width
            height: 40
            radius: Theme.graphite ? Theme.radiusSm : height / 2
            color: Theme.graphite ? "transparent" : Theme.surfaceContainerHighest
            border.width: search.activeFocus ? 2 : (Theme.graphite ? 1 : 0)
            border.color: search.activeFocus ? Theme.primary : Theme.outlineVariant
            StrokeIcon {
                id: searchIcon
                anchors.left: parent.left
                anchors.leftMargin: 14
                anchors.verticalCenter: parent.verticalCenter
                width: 18; height: 18
                path: StrokeIcons.search
                color: Theme.surfaceContentVariant
            }
            TextInput {
                id: search
                objectName: "languageSearch"
                anchors.left: searchIcon.right
                anchors.leftMargin: 10
                anchors.right: parent.right
                anchors.rightMargin: 14
                anchors.verticalCenter: parent.verticalCenter
                font.family: Theme.fontUi
                font.variableAxes: Theme.fieldAxes
                font.pixelSize: Theme.textPx(14)
                renderType: Theme.textRenderType
                color: Theme.surfaceContent
                selectionColor: Theme.primaryContainer
                selectedTextColor: Theme.primaryContainerContent
                clip: true
                Accessible.name: qsTranslate("SettingsPage", "Search languages")
                onTextChanged: {
                    sheet.query = text
                    list.currentIndex = sheet.shown.length > 0 ? 0 : -1
                    list.positionViewAtBeginning()
                }
                Keys.onDownPressed: list.incrementCurrentIndex()
                Keys.onUpPressed: list.decrementCurrentIndex()
                Keys.onReturnPressed: sheet.pick(sheet.shown[Math.max(0, list.currentIndex)])
                Keys.onEnterPressed: sheet.pick(sheet.shown[Math.max(0, list.currentIndex)])
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    width: parent.width
                    visible: Theme.hintShown(search)
                    role: "body"
                    muted: true
                    text: qsTranslate("SettingsPage", "Search languages")
                }
            }
        }

        Item {
            width: parent.width
            height: list.height
            visible: sheet.shown.length > 0
            ListView {
                id: list
                objectName: "languageList"
                width: parent.width
                height: Math.min(360, Math.max(44, contentHeight))
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                model: sheet.shown
                currentIndex: -1
                keyNavigationEnabled: false
                Accessible.role: Accessible.List
                Accessible.name: qsTranslate("SettingsPage", "Language")
                delegate: Rectangle {
                    id: row
                    required property var modelData
                    required property int index
                    readonly property bool picked: modelData.code === Preferences.language
                    readonly property bool current: ListView.isCurrentItem
                    width: ListView.view.width
                    height: 44
                    radius: Theme.radiusMd
                    color: current || hover.hovered ? Theme.surfaceContainerHigh : "transparent"
                    Accessible.role: Accessible.ListItem
                    Accessible.name: modelData.name
                    Accessible.selected: picked
                    Accessible.onPressAction: sheet.pick(modelData)
                    StrokeIcon {
                        id: check
                        anchors.left: parent.left
                        anchors.leftMargin: 12
                        anchors.verticalCenter: parent.verticalCenter
                        width: 18; height: 18
                        visible: row.picked
                        path: StrokeIcons.check
                        color: Theme.primary
                    }
                    Txt {
                        anchors.left: check.right
                        anchors.leftMargin: 10
                        anchors.right: parent.right
                        anchors.rightMargin: 12
                        anchors.verticalCenter: parent.verticalCenter
                        role: "body"
                        verbatim: true
                        elide: Text.ElideRight
                        text: row.modelData.name
                    }
                    HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: sheet.pick(row.modelData) }
                }
            }
            ScrollRail { flick: list; inset: 2 }
        }
        Txt {
            width: parent.width
            visible: sheet.shown.length === 0
            role: "body"
            muted: true
            wrapMode: Text.WordWrap
            text: qsTranslate("SettingsPage", "No languages match.")
        }
    }
    footer: Button {
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        variant: "text"
        text: qsTranslate("SettingsPage", "Close")
        onClicked: sheet.close()
    }
}
